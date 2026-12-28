//! Synchronous GPU-rendered VR overlay surfaces backed by `gpu_ui`.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[cfg(all(windows, debug_assertions, feature = "vr-preview"))]
use tauri::AppHandle;

use super::backend::{Backend, OverlayKind};
use super::gpu_ui::SurfaceRuntimeState;
use super::surface_frame as frame;
use super::surface_protocol::{SurfaceId, SurfaceKey, SurfaceLayout, SurfaceState, SurfaceView};
use super::ui_driver;

#[cfg(windows)]
thread_local! {
    static D3D11_PAINTER: RefCell<Option<(u32, crate::vr_overlay::gpu_ui::painter_d3d11::D3d11Painter)>> =
        const { RefCell::new(None) };
}

#[cfg(all(linux_vr, target_arch = "x86_64"))]
thread_local! {
    static VULKAN_PAINTER: RefCell<Option<crate::vr_overlay::gpu_ui::painter_vulkan::VulkanPainter>> =
        const { RefCell::new(None) };
}

#[cfg(windows)]
pub(super) fn release_gpu(surfaces: &mut SurfaceStore) {
    D3D11_PAINTER.with(|cell| {
        *cell.borrow_mut() = None;
    });
    surfaces.driver = None;
}

#[cfg(all(linux_vr, target_arch = "x86_64"))]
pub(super) fn release_gpu(surfaces: &mut SurfaceStore) {
    VULKAN_PAINTER.with(|cell| {
        *cell.borrow_mut() = None;
    });
    surfaces.driver = None;
}

#[cfg(not(any(windows, all(linux_vr, target_arch = "x86_64"))))]
pub(super) fn release_gpu(surfaces: &mut SurfaceStore) {
    surfaces.driver = None;
}

#[derive(Default)]
struct Entry {
    active: bool,
    ruby_revision: u64,
    state: Option<SurfaceState>,
    layout: Option<Arc<SurfaceLayout>>,
    runtime: SurfaceRuntimeState,
    dirty: bool,
    #[cfg(windows)]
    last_anim_paint: Option<Instant>,
}

#[cfg(any(windows, test))]
fn has_indeterminate_stage(progress: &super::ocr_progress::ProgressView) -> bool {
    progress.stages.iter().enumerate().any(|(index, stage)| {
        if *stage != super::ocr_progress::Stage::Active {
            return false;
        }
        if index == 2 {
            progress
                .translation_fraction
                .filter(|&(_, total)| total > 0)
                .is_none()
        } else {
            true
        }
    })
}

impl Entry {
    fn set_state(
        &mut self,
        view: SurfaceView,
        hovered: Option<u8>,
        pressed: Option<u8>,
        ruby_revision: u64,
    ) -> SurfaceKey {
        let ruby_changed = self.ruby_revision != ruby_revision
            && matches!(
                view,
                SurfaceView::Headset { .. } | SurfaceView::Dialogue { .. }
            );
        #[cfg(windows)]
        let ruby_changed = ruby_changed
            || (self.ruby_revision != ruby_revision && matches!(view, SurfaceView::Reader { .. }));
        self.ruby_revision = ruby_revision;
        let prev_key = self.state.as_ref().map(|state| state.key);
        let (mut key, mut dirty) =
            ui_driver::update_surface_state(&mut self.state, 1, view, hovered, pressed);
        if ruby_changed {
            if let Some(state) = self.state.as_mut()
                && prev_key == Some(state.key)
            {
                state.key.revision = state.key.revision.wrapping_add(1).max(1);
                key = state.key;
            }
            dirty = true;
        }
        if dirty {
            self.dirty = true;
        }
        key
    }

    #[cfg(windows)]
    fn needs_animation_tick(&self, now: Instant) -> bool {
        if !self.active {
            return false;
        }
        let animated = matches!(
            self.state.as_ref().map(|s| &s.view),
            Some(SurfaceView::OcrProgress {
                progress: Some(progress),
                ..
            }) if has_indeterminate_stage(progress)
        );
        animated
            && self
                .last_anim_paint
                .is_none_or(|at| now.saturating_duration_since(at) >= Duration::from_millis(33))
    }

    #[cfg(not(windows))]
    fn needs_animation_tick(&self, _now: Instant) -> bool {
        false
    }
}

pub(crate) struct SurfaceStore {
    entries: [Entry; 12],
    driver: Option<ui_driver::VrUiDriver>,
    locale: String,
    custom_font: Option<String>,
    ruby_service: Option<Arc<vrcs_core::ruby::RubyService>>,
    ruby_revision: u64,
}

impl Default for SurfaceStore {
    fn default() -> Self {
        Self {
            entries: std::array::from_fn(|_| Entry::default()),
            driver: None,
            locale: String::new(),
            custom_font: None,
            ruby_service: None,
            ruby_revision: 0,
        }
    }
}

#[cfg(any(windows, linux_vr))]
fn init_driver(
    locale: &str,
    custom_font: Option<&str>,
    ruby_service: Option<Arc<vrcs_core::ruby::RubyService>>,
) -> ui_driver::VrUiDriver {
    let mut driver = ui_driver::VrUiDriver::new();
    if !locale.is_empty() {
        let _ = driver.set_locale(locale);
    }
    if let Some(font) = custom_font {
        let _ = driver.set_custom_font(Some(font));
    }
    driver.set_ruby_service(ruby_service);
    driver
}

impl SurfaceStore {
    #[cfg(windows)]
    fn driver_mut(&mut self) -> &mut ui_driver::VrUiDriver {
        let locale = &self.locale;
        let custom_font = self.custom_font.as_deref();
        let ruby_service = self.ruby_service.clone();
        self.driver
            .get_or_insert_with(|| init_driver(locale, custom_font, ruby_service))
    }

    pub(super) fn needs_fast_tick(&self) -> bool {
        let now = Instant::now();
        self.entries
            .iter()
            .any(|entry| entry.active && (entry.dirty || entry.needs_animation_tick(now)))
    }

    pub fn layout(&self, surface: SurfaceId) -> Option<Arc<SurfaceLayout>> {
        let entry = &self.entries[surface.index()];
        entry.active.then(|| entry.layout.clone()).flatten()
    }

    pub fn point(&mut self, surface: SurfaceId, point: Option<[f32; 2]>) {
        let entry = &mut self.entries[surface.index()];
        let point =
            point.filter(|p| entry.layout.is_some() && ui_driver::is_valid_pointer_point(*p, true));
        if let Some(state) = &mut entry.state {
            state.pointer = point;
        }
    }

    pub fn scroll_reader(&mut self, delta: f32) {
        self.scroll(SurfaceId::Reader, delta);
    }

    pub fn scroll(&mut self, surface: SurfaceId, delta: f32) {
        if !delta.is_finite() || delta == 0.0 {
            return;
        }
        let entry = &mut self.entries[surface.index()];
        if ui_driver::apply_scroll(
            surface,
            delta,
            entry.state.as_ref().map(|s| &s.view),
            &mut entry.runtime,
        ) {
            entry.dirty = true;
        }
    }

    pub(super) fn set_locale(&mut self, locale: &str) {
        let trimmed = locale.trim();
        if trimmed.is_empty() || self.locale == trimmed {
            return;
        }
        self.locale = trimmed.to_owned();
        if let Some(driver) = self.driver.as_mut()
            && driver.set_locale(trimmed)
        {
            for entry in &mut self.entries {
                if entry.active {
                    entry.dirty = true;
                }
            }
        }
    }

    pub(crate) fn set_custom_font(&mut self, custom_font: Option<String>) {
        if self.custom_font == custom_font {
            return;
        }
        self.custom_font = custom_font;
        if let Some(driver) = self.driver.as_mut()
            && driver.set_custom_font(self.custom_font.as_deref())
        {
            for entry in &mut self.entries {
                if entry.active {
                    entry.dirty = true;
                }
            }
        }
    }

    pub(crate) fn set_ruby_service(
        &mut self,
        ruby_service: Option<Arc<vrcs_core::ruby::RubyService>>,
    ) {
        self.ruby_revision = ruby_service.as_ref().map_or(0, |svc| svc.revision());
        self.ruby_service = ruby_service.clone();
        if let Some(driver) = self.driver.as_mut() {
            driver.set_ruby_service(ruby_service);
        }
        for id in [SurfaceId::Headset, SurfaceId::Dialogue, SurfaceId::Reader] {
            let entry = &mut self.entries[id.index()];
            if entry.active {
                entry.dirty = true;
            }
        }
    }

    pub(crate) fn notify_ruby_revision(&mut self, revision: u64) {
        if self.ruby_revision == revision {
            return;
        }
        self.ruby_revision = revision;
        for id in [SurfaceId::Headset, SurfaceId::Dialogue, SurfaceId::Reader] {
            let entry = &mut self.entries[id.index()];
            if entry.active {
                entry.dirty = true;
            }
        }
    }

    pub(super) fn publish(
        &mut self,
        surface: SurfaceId,
        view: SurfaceView,
        hovered: Option<u8>,
        pressed: Option<u8>,
    ) -> SurfaceKey {
        let ruby_rev = self.ruby_revision;
        self.entries[surface.index()].set_state(view, hovered, pressed, ruby_rev)
    }

    fn set_active(&mut self, surface: SurfaceId, active: bool) {
        let entry = &mut self.entries[surface.index()];
        if entry.active != active {
            entry.active = active;
            if active {
                entry.dirty = true;
            }
        }
    }

    #[cfg(any(windows, all(linux_vr, target_arch = "x86_64")))]
    fn render_entry(
        &mut self,
        surface: SurfaceId,
        now: Instant,
    ) -> Result<Option<(SurfaceKey, super::gpu_ui::draw::DrawList)>, String> {
        let locale = &self.locale;
        let custom_font = self.custom_font.as_deref();
        let ruby_service = self.ruby_service.clone();
        let driver = self
            .driver
            .get_or_insert_with(|| init_driver(locale, custom_font, ruby_service));
        let entry = &mut self.entries[surface.index()];
        let Some(state) = entry.state.as_ref() else {
            return Ok(None);
        };
        let key = state.key;
        let (layout, draw) = driver.render_surface(
            surface,
            state,
            &mut entry.runtime,
            entry.layout.as_deref(),
            now,
        )?;
        entry.layout = Some(Arc::new(layout));
        entry.dirty = false;
        #[cfg(windows)]
        {
            entry.last_anim_paint = Some(now);
        }
        Ok(Some((key, draw)))
    }
}

pub(super) struct PendingFrame {
    key: SurfaceKey,
    capture: Rc<RefCell<frame::Capture>>,
    frame: frame::Captured,
}

pub struct SurfaceRenderer {
    surface: SurfaceId,
    active: bool,
    requested: bool,
    visible_frame: bool,
    hidden_since: Option<Instant>,
    capture: Option<Rc<RefCell<frame::Capture>>>,
    pending_frame: Option<PendingFrame>,
    published_key: Option<SurfaceKey>,
    retained_key: Option<SurfaceKey>,
}

impl SurfaceRenderer {
    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn new(surface: SurfaceId) -> Self {
        Self {
            surface,
            active: false,
            requested: false,
            visible_frame: false,
            hidden_since: None,
            capture: None,
            pending_frame: None,
            published_key: None,
            retained_key: None,
        }
    }

    pub fn reset(&mut self) {
        self.active = false;
        self.capture = None;
        self.pending_frame = None;
        self.visible_frame = false;
        self.hidden_since = None;
        self.published_key = None;
        self.retained_key = None;
    }

    pub fn finish_tick(
        &mut self,
        surfaces: &mut SurfaceStore,
        mut backend: Option<&mut Backend>,
        kind: OverlayKind,
    ) {
        let requested = std::mem::take(&mut self.requested) && backend.is_some();
        if requested {
            self.hidden_since = None;
            return;
        }
        if !self.active
            && !self.visible_frame
            && self.capture.is_none()
            && self.pending_frame.is_none()
        {
            return;
        }
        if let Some(backend) = backend.as_deref_mut() {
            backend.hide(kind);
        }
        if self.active {
            surfaces.set_active(self.surface, false);
            self.active = false;
        }
        self.visible_frame = false;
        self.pending_frame = None;
        let now = Instant::now();
        let hidden_at = *self.hidden_since.get_or_insert(now);
        let expired =
            backend.is_none() || now.saturating_duration_since(hidden_at) >= Duration::from_secs(5);
        if expired
            && self.capture.is_some()
            && backend.is_none_or(|b| b.clear_surface_texture(kind).is_ok())
        {
            self.reset();
        }
    }

    pub fn stop(
        &mut self,
        surfaces: &mut SurfaceStore,
        backend: Option<&mut Backend>,
        kind: OverlayKind,
    ) {
        self.requested = false;
        self.finish_tick(surfaces, backend, kind);
    }

    pub(super) fn request(&mut self, surfaces: &mut SurfaceStore) {
        self.requested = true;
        if !self.active {
            surfaces.set_active(self.surface, true);
            self.active = true;
        }
    }

    pub fn present(
        &mut self,
        surfaces: &mut SurfaceStore,
        backend: &mut Backend,
        kind: OverlayKind,
        view: SurfaceView,
        hovered: Option<u8>,
        pressed: Option<u8>,
    ) -> Result<bool, String> {
        self.requested = true;
        if !self.active {
            surfaces.set_active(self.surface, true);
            self.active = true;
        }
        self.published_key = Some(surfaces.publish(self.surface, view, hovered, pressed));
        self.service(surfaces, backend, kind)
    }

    pub fn refresh(
        &mut self,
        surfaces: &mut SurfaceStore,
        backend: &mut Backend,
        kind: OverlayKind,
        feedback: Option<(Option<u8>, Option<u8>, Option<f32>)>,
    ) -> Result<bool, String> {
        let entry = &mut surfaces.entries[self.surface.index()];
        if !entry.active {
            return Ok(false);
        }
        self.requested = true;
        if let Some((hovered, pressed, progress)) = feedback
            && let Some(state) = entry.state.as_mut()
        {
            let mut changed = state.hovered != hovered || state.pressed != pressed;
            state.hovered = hovered;
            state.pressed = pressed;
            if let SurfaceView::Menu { hold_progress, .. } = &mut state.view {
                changed |= *hold_progress != progress;
                *hold_progress = progress;
            }
            if changed {
                entry.dirty = true;
            }
        }
        self.service(surfaces, backend, kind)
    }

    fn service(
        &mut self,
        surfaces: &mut SurfaceStore,
        backend: &mut Backend,
        kind: OverlayKind,
    ) -> Result<bool, String> {
        let now = Instant::now();
        let entry = &surfaces.entries[self.surface.index()];
        let needs_render = entry.active
            && entry.state.is_some()
            && (entry.dirty || !self.visible_frame || entry.needs_animation_tick(now));
        if !needs_render {
            return Ok(self.visible_frame);
        }

        let (w, h) = self.surface.size();
        let capture = self
            .capture
            .get_or_insert_with(|| Rc::new(RefCell::new(frame::Capture::new(w, h))))
            .clone();

        #[cfg(windows)]
        let adapter_index = backend.surface_adapter_index()?;

        let Some((key, draw)) = surfaces.render_entry(self.surface, now)? else {
            return Ok(false);
        };
        let atlas = &surfaces
            .driver
            .as_ref()
            .expect("driver initialized")
            .engine()
            .text
            .atlas;

        #[cfg(windows)]
        let captured = {
            D3D11_PAINTER.with(|cell| {
                let mut slot = cell.borrow_mut();
                let need_new = slot.as_ref().is_none_or(|(idx, _)| *idx != adapter_index);
                if need_new {
                    let painter =
                        crate::vr_overlay::gpu_ui::painter_d3d11::D3d11Painter::new(adapter_index)?;
                    *slot = Some((adapter_index, painter));
                }
                let (_, painter) = slot.as_mut().expect("painter initialized");
                painter.sync_atlases(atlas);
                let mut cap = capture.borrow_mut();
                let (shared_handle, _) = painter.render_synced(&mut cap.target, &draw)?;
                Ok::<_, String>(frame::Captured { shared_handle })
            })?
        };

        #[cfg(all(linux_vr, target_arch = "x86_64"))]
        let captured = if backend.uses_shared_vulkan_painter() {
            backend.sync_vulkan_atlases(atlas);
            frame::Captured::Gpu(RefCell::new(Some(draw)))
        } else {
            VULKAN_PAINTER.with(|cell| {
                let mut slot = cell.borrow_mut();
                if slot.is_none() {
                    *slot = Some(crate::vr_overlay::gpu_ui::painter_vulkan::VulkanPainter::new()?);
                }
                let painter = slot.as_mut().expect("vulkan painter");
                painter.sync_atlases(atlas);
                let texture = painter.render_rgba_synced(&draw)?;
                Ok::<_, String>(frame::Captured::Cpu(texture))
            })?
        };

        backend.upload_surface(kind, &captured, Rc::clone(&capture))?;
        if backend.defers_submission() {
            self.pending_frame = Some(PendingFrame {
                key,
                capture,
                frame: captured,
            });
            return Ok(self.visible_frame);
        }
        capture.borrow_mut().submitted(&captured)?;
        self.visible_frame = true;
        self.retained_key = Some(key);
        Ok(true)
    }

    pub fn current_frame(&self, surfaces: &SurfaceStore) -> bool {
        let entry = &surfaces.entries[self.surface.index()];
        entry.active
            && self.visible_frame
            && self.published_key.is_some()
            && self.published_key == self.retained_key
    }

    pub fn has_published_key(&self) -> bool {
        self.published_key.is_some()
    }

    pub fn hold_for_fade(&mut self, backend: &Backend, kind: OverlayKind) -> bool {
        let ready =
            self.visible_frame && self.retained_key.is_some() && backend.has_surface_texture(kind);
        if ready {
            self.requested = true;
        }
        ready
    }

    pub fn confirm_frame(&mut self, accepted: bool) {
        let Some(pending) = self.pending_frame.take() else {
            return;
        };
        if !accepted {
            self.visible_frame = false;
            return;
        }
        if pending
            .capture
            .borrow_mut()
            .submitted(&pending.frame)
            .is_ok()
        {
            self.visible_frame = true;
            self.retained_key = Some(pending.key);
        } else {
            self.visible_frame = false;
        }
    }
}

#[cfg(windows)]
pub(crate) fn render_ocr_result_direct(
    surfaces: &mut SurfaceStore,
    adapter_index: u32,
    target: &mut frame::Capture,
    key: SurfaceKey,
    dark: bool,
    scene: &crate::vr_overlay::ocr_plane::OcrScene,
) -> Result<(SurfaceLayout, frame::Captured), String> {
    let engine = surfaces.driver_mut().engine_mut();
    let (layout, draw) = crate::vr_overlay::gpu_ui::views::passive::render_ocr_result(
        &mut engine.text,
        key,
        dark,
        scene,
    );
    #[cfg(any(debug_assertions, test))]
    layout.validate(SurfaceId::OcrResult)?;
    let shared_handle = D3D11_PAINTER.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.as_ref().is_none_or(|(idx, _)| *idx != adapter_index) {
            let painter =
                crate::vr_overlay::gpu_ui::painter_d3d11::D3d11Painter::new(adapter_index)?;
            *slot = Some((adapter_index, painter));
        }
        let (_, painter) = slot.as_mut().expect("painter initialized");
        painter.sync_atlases(&engine.text.atlas);
        let (shared_handle, _) = painter.render_synced(&mut target.target, &draw)?;
        Ok::<_, String>(shared_handle)
    })?;
    Ok((layout, frame::Captured { shared_handle }))
}

#[cfg(all(windows, debug_assertions, feature = "vr-preview"))]
pub(crate) fn smoke(app: AppHandle, views: Vec<(SurfaceId, SurfaceView)>) {
    use crate::vr_overlay::gpu_ui::painter_d3d11::{D3d11Painter, D3d11SurfaceTarget};

    let dump_dir = std::env::var_os("VRCS_SURFACE_SMOKE_DIR").map(std::path::PathBuf::from);
    if let Some(dir) = &dump_dir {
        let _ = std::fs::create_dir_all(dir);
    }

    let mut driver = ui_driver::VrUiDriver::new();
    let mut painter = match D3d11Painter::new(0) {
        Ok(p) => p,
        Err(err) => {
            tracing::error!("GPU surface smoke failed to init D3D11 painter: {err}");
            app.exit(1);
            return;
        }
    };

    for (surface, view) in views {
        let (w, h) = surface.size();
        let state = SurfaceState {
            key: SurfaceKey {
                generation: 1,
                revision: 1,
            },
            scroll_key: SurfaceKey {
                generation: 1,
                revision: 1,
            },
            view,
            hovered: None,
            pressed: None,
            pointer: None,
        };
        let mut rt = SurfaceRuntimeState::default();
        let (_layout, draw) =
            match driver.render_surface(surface, &state, &mut rt, None, Instant::now()) {
                Ok(res) => res,
                Err(err) => {
                    tracing::error!(surface = surface.name(), "Smoke layout invalid: {err}");
                    app.exit(1);
                    return;
                }
            };
        let mut target = D3d11SurfaceTarget::new(w, h);
        let (handle, bounds) = match painter.render(&mut target, &driver.engine().text.atlas, &draw)
        {
            Ok(res) => res,
            Err(err) => {
                tracing::error!(surface = surface.name(), "Smoke D3D11 render failed: {err}");
                app.exit(1);
                return;
            }
        };
        let rgba = match painter.readback_rgba(&target, handle, bounds) {
            Ok(px) => px,
            Err(err) => {
                tracing::error!(surface = surface.name(), "Smoke readback failed: {err}");
                app.exit(1);
                return;
            }
        };
        if !rgba.as_chunks::<4>().0.iter().any(|px| px[3] > 0) {
            tracing::error!(
                surface = surface.name(),
                "Smoke frame had no visible pixels"
            );
            app.exit(1);
            return;
        }
        if let Some(dir) = &dump_dir {
            let rw = bounds[2] - bounds[0];
            let rh = bounds[3] - bounds[1];
            let path = dir.join(format!("{}.png", surface.name()));
            if let Ok(file) = std::fs::File::create(&path) {
                let mut enc = png::Encoder::new(file, rw, rh);
                enc.set_color(png::ColorType::Rgba);
                enc.set_depth(png::BitDepth::Eight);
                if let Ok(mut writer) = enc.write_header() {
                    let _ = writer.write_image_data(&rgba);
                }
            }
        }
    }
    app.exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vr_overlay::ocr_progress::{ProgressLabels, ProgressTask, ProgressView, Stage};

    fn sample_progress(
        stages: [Stage; 4],
        translation_fraction: Option<(usize, usize)>,
    ) -> ProgressView {
        ProgressView {
            task: ProgressTask::Ocr,
            scan_id: 1,
            status: String::new(),
            detail: String::new(),
            elapsed_seconds: 0,
            stages,
            stage_labels: std::array::from_fn(|_| String::new()),
            translation_fraction,
        }
    }

    #[test]
    fn indeterminate_stage_detection_ignores_completed_and_determinate_progress() {
        let _ = ProgressLabels::default();
        assert!(has_indeterminate_stage(&sample_progress(
            [
                Stage::Active,
                Stage::Pending,
                Stage::Pending,
                Stage::Pending
            ],
            None,
        )));
        assert!(has_indeterminate_stage(&sample_progress(
            [
                Stage::Complete,
                Stage::Complete,
                Stage::Active,
                Stage::Pending
            ],
            None,
        )));
        assert!(has_indeterminate_stage(&sample_progress(
            [
                Stage::Complete,
                Stage::Complete,
                Stage::Active,
                Stage::Pending
            ],
            Some((0, 0)),
        )));
        assert!(!has_indeterminate_stage(&sample_progress(
            [
                Stage::Complete,
                Stage::Complete,
                Stage::Active,
                Stage::Pending
            ],
            Some((2, 5)),
        )));
        assert!(!has_indeterminate_stage(&sample_progress(
            [
                Stage::Complete,
                Stage::Complete,
                Stage::Complete,
                Stage::Complete
            ],
            None,
        )));
        assert!(!has_indeterminate_stage(&sample_progress(
            [
                Stage::Complete,
                Stage::Failed,
                Stage::Skipped,
                Stage::Pending
            ],
            None,
        )));
    }

    fn sample_headset_view(dark: bool) -> SurfaceView {
        SurfaceView::Headset {
            visibility: Default::default(),
            max_visible_players: None,
            dark,
            messages: Vec::new(),
            notice: None,
            notice_error: false,
            labels: Default::default(),
            lines_per_language: 2,
            font_size: 28,
            opacity: 0.85,
            edit_mode: None,
        }
    }

    #[test]
    fn surface_store_publish_render_entry_and_layout_lifecycle() {
        let mut store = SurfaceStore::default();
        let surface = SurfaceId::Headset;
        assert!(store.layout(surface).is_none());

        let key = store.publish(surface, sample_headset_view(true), None, None);
        assert_eq!(key.generation, 1);
        assert_eq!(key.revision, 1);
        store.set_active(surface, true);
        assert!(store.needs_fast_tick());

        let rendered = store
            .render_entry(surface, Instant::now())
            .expect("valid layout")
            .expect("rendered draw list");
        assert_eq!(rendered.0, key);
        assert!(store.layout(surface).is_some());
        assert!(!store.needs_fast_tick());

        store.set_active(surface, false);
        assert!(store.layout(surface).is_none());

        store.set_active(surface, true);
        assert!(store.needs_fast_tick());
        assert!(store.layout(surface).is_some());
    }

    #[test]
    fn surface_store_point_and_scroll_validate_inputs() {
        let mut store = SurfaceStore::default();
        let surface = SurfaceId::Headset;
        store.publish(surface, sample_headset_view(false), None, None);
        store.set_active(surface, true);

        // Before layout exists, pointer coordinates are cleared.
        store.point(surface, Some([0.5, 0.5]));
        assert_eq!(
            store.entries[surface.index()]
                .state
                .as_ref()
                .unwrap()
                .pointer,
            None
        );

        store
            .render_entry(surface, Instant::now())
            .expect("valid layout")
            .expect("rendered draw list");

        store.point(surface, Some([0.25, 0.75]));
        assert_eq!(
            store.entries[surface.index()]
                .state
                .as_ref()
                .unwrap()
                .pointer,
            Some([0.25, 0.75])
        );

        // Out-of-range or non-finite coordinates are rejected.
        store.point(surface, Some([1.5, 0.5]));
        assert_eq!(
            store.entries[surface.index()]
                .state
                .as_ref()
                .unwrap()
                .pointer,
            None
        );
        store.point(surface, Some([f32::NAN, 0.5]));
        assert_eq!(
            store.entries[surface.index()]
                .state
                .as_ref()
                .unwrap()
                .pointer,
            None
        );

        // Zero and non-finite scroll deltas are no-ops.
        store.scroll(surface, 0.0);
        store.scroll(surface, f32::NAN);
        assert!(!store.needs_fast_tick());
    }

    #[test]
    fn surface_store_locale_change_dirties_only_active_entries() {
        let mut store = SurfaceStore::default();
        let active_surface = SurfaceId::Headset;
        let inactive_surface = SurfaceId::Menu;

        store.publish(active_surface, sample_headset_view(true), None, None);
        store.set_active(active_surface, true);
        store
            .render_entry(active_surface, Instant::now())
            .expect("valid layout")
            .expect("rendered draw list");
        store.entries[inactive_surface.index()].dirty = false;
        assert!(!store.needs_fast_tick());

        store.set_locale("ja");
        assert!(store.entries[active_surface.index()].dirty);
        assert!(!store.entries[inactive_surface.index()].dirty);
        assert!(store.needs_fast_tick());
    }
}
