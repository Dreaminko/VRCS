//! Synchronous GPU-rendered VR overlay surfaces backed by `gpu_ui`.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager};

use super::backend::{Backend, OverlayKind};
use super::gpu_ui::{GpuUiEngine, SurfaceRuntimeState};
use super::surface_frame as frame;
use super::surface_protocol::{SurfaceId, SurfaceKey, SurfaceLayout, SurfaceState, SurfaceView};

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
pub(super) fn release_gpu(app: &AppHandle) {
    D3D11_PAINTER.with(|cell| {
        *cell.borrow_mut() = None;
    });
    crate::vr_overlay::sync::lock_unpoisoned(&app.state::<SurfaceHub>().0).engine = None;
}

#[cfg(all(linux_vr, target_arch = "x86_64"))]
pub(super) fn release_gpu(app: &AppHandle) {
    VULKAN_PAINTER.with(|cell| {
        *cell.borrow_mut() = None;
    });
    crate::vr_overlay::sync::lock_unpoisoned(&app.state::<SurfaceHub>().0).engine = None;
}

#[cfg(not(any(windows, all(linux_vr, target_arch = "x86_64"))))]
pub(super) fn release_gpu(app: &AppHandle) {
    crate::vr_overlay::sync::lock_unpoisoned(&app.state::<SurfaceHub>().0).engine = None;
}

struct Entry {
    active: bool,
    generation: u32,
    ruby_revision: u64,
    state: Option<SurfaceState>,
    layout: Option<Arc<SurfaceLayout>>,
    runtime: SurfaceRuntimeState,
    dirty: bool,
    #[cfg(windows)]
    last_anim_paint: Option<Instant>,
}

impl Default for Entry {
    fn default() -> Self {
        Self {
            active: false,
            generation: 1,
            ruby_revision: 0,
            state: None,
            layout: None,
            runtime: SurfaceRuntimeState::default(),
            dirty: false,
            #[cfg(windows)]
            last_anim_paint: None,
        }
    }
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
        let content_changed = ruby_changed
            || self
                .state
                .as_ref()
                .is_none_or(|state| !state.view.same_layout(&view));
        let feedback_changed = self.state.as_ref().is_some_and(|state| {
            state.hovered != hovered
                || state.pressed != pressed
                || menu_progress_changed(&state.view, &view)
        });

        if content_changed {
            let revision = self
                .state
                .as_ref()
                .map_or(1, |state| state.key.revision.wrapping_add(1).max(1));
            let key = SurfaceKey {
                generation: self.generation,
                revision,
            };
            let scroll_key = self
                .state
                .as_ref()
                .filter(|state| state.view.same_scroll_view(&view))
                .map_or(key, |state| state.scroll_key);
            self.state = Some(SurfaceState {
                key,
                scroll_key,
                view,
                hovered,
                pressed,
                pointer: self.state.as_ref().and_then(|s| s.pointer),
            });
            self.dirty = true;
            key
        } else {
            let state = self.state.as_mut().expect("state exists");
            state.view = view;
            state.hovered = hovered;
            state.pressed = pressed;
            if feedback_changed {
                self.dirty = true;
            }
            state.key
        }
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

fn menu_progress_changed(a: &SurfaceView, b: &SurfaceView) -> bool {
    match (a, b) {
        (
            SurfaceView::Menu {
                hold_progress: pa, ..
            },
            SurfaceView::Menu {
                hold_progress: pb, ..
            },
        ) => pa != pb,
        _ => false,
    }
}

struct HubInner {
    entries: [Entry; 12],
    engine: Option<GpuUiEngine>,
    locale: String,
    custom_font: Option<String>,
    ruby_service: Option<Arc<vrcs_core::ruby::RubyService>>,
    ruby_revision: u64,
}

impl Default for HubInner {
    fn default() -> Self {
        Self {
            entries: std::array::from_fn(|_| Entry::default()),
            engine: None,
            locale: String::new(),
            custom_font: None,
            ruby_service: None,
            ruby_revision: 0,
        }
    }
}

#[cfg(any(windows, linux_vr))]
fn init_engine(
    locale: &str,
    custom_font: Option<&str>,
    ruby_service: Option<Arc<vrcs_core::ruby::RubyService>>,
) -> GpuUiEngine {
    let mut engine = GpuUiEngine::new();
    if !locale.is_empty() {
        let _ = engine.text.set_locale(locale);
    }
    if let Some(font) = custom_font {
        let _ = engine.text.set_custom_font(Some(font));
    }
    engine.set_ruby_service(ruby_service);
    engine
}

#[cfg(windows)]
impl HubInner {
    fn engine_mut(&mut self) -> &mut GpuUiEngine {
        let locale = &self.locale;
        let custom_font = self.custom_font.as_deref();
        let ruby_service = self.ruby_service.clone();
        self.engine
            .get_or_insert_with(|| init_engine(locale, custom_font, ruby_service))
    }
}

#[derive(Default)]
pub struct SurfaceHub(Mutex<HubInner>);

impl SurfaceHub {
    pub(super) fn needs_fast_tick(&self) -> bool {
        let now = Instant::now();
        let inner = crate::vr_overlay::sync::lock_unpoisoned(&self.0);
        inner
            .entries
            .iter()
            .any(|entry| entry.active && (entry.dirty || entry.needs_animation_tick(now)))
    }

    pub fn generation(&self, surface: SurfaceId) -> u32 {
        crate::vr_overlay::sync::lock_unpoisoned(&self.0).entries[surface.index()].generation
    }

    pub fn layout(&self, surface: SurfaceId) -> Option<Arc<SurfaceLayout>> {
        let inner = crate::vr_overlay::sync::lock_unpoisoned(&self.0);
        let entry = &inner.entries[surface.index()];
        entry.active.then(|| entry.layout.clone()).flatten()
    }

    pub fn pointer_layout(&self, surface: SurfaceId) -> Option<Arc<SurfaceLayout>> {
        self.layout(surface)
    }

    pub fn point(
        &self,
        _app: &AppHandle,
        surface: SurfaceId,
        point: Option<[f32; 2]>,
    ) -> Result<(), String> {
        let mut inner = crate::vr_overlay::sync::lock_unpoisoned(&self.0);
        let entry = &mut inner.entries[surface.index()];
        let point = point.filter(|p| {
            entry.layout.is_some() && p.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v))
        });
        if let Some(state) = &mut entry.state {
            state.pointer = point;
        }
        Ok(())
    }

    pub fn scroll_reader(&self, app: &AppHandle, delta: f32) -> Result<(), String> {
        self.scroll(app, SurfaceId::Reader, delta)
    }

    pub fn scroll(&self, _app: &AppHandle, surface: SurfaceId, delta: f32) -> Result<(), String> {
        if !delta.is_finite() || delta == 0.0 {
            return Ok(());
        }
        let mut inner = crate::vr_overlay::sync::lock_unpoisoned(&self.0);
        let entry = &mut inner.entries[surface.index()];
        if GpuUiEngine::apply_scroll(
            surface,
            delta,
            entry.state.as_ref().map(|s| &s.view),
            &mut entry.runtime,
        ) {
            entry.dirty = true;
        }
        Ok(())
    }

    pub(super) fn set_locale(&self, locale: &str) {
        let trimmed = locale.trim();
        if trimmed.is_empty() {
            return;
        }
        let mut inner = crate::vr_overlay::sync::lock_unpoisoned(&self.0);
        if inner.locale == trimmed {
            return;
        }
        inner.locale = trimmed.to_owned();
        if let Some(engine) = inner.engine.as_mut()
            && engine.text.set_locale(trimmed)
        {
            for entry in &mut inner.entries {
                if entry.active {
                    entry.dirty = true;
                }
            }
        }
    }

    pub(crate) fn set_custom_font(&self, custom_font: Option<String>) {
        let mut inner = crate::vr_overlay::sync::lock_unpoisoned(&self.0);
        if inner.custom_font == custom_font {
            return;
        }
        inner.custom_font = custom_font;
        let next_font = inner.custom_font.clone();
        if let Some(engine) = inner.engine.as_mut()
            && engine.text.set_custom_font(next_font.as_deref())
        {
            for entry in &mut inner.entries {
                if entry.active {
                    entry.dirty = true;
                }
            }
        }
    }

    pub(crate) fn set_ruby_service(&self, ruby_service: Option<Arc<vrcs_core::ruby::RubyService>>) {
        let mut inner = crate::vr_overlay::sync::lock_unpoisoned(&self.0);
        inner.ruby_revision = ruby_service.as_ref().map_or(0, |svc| svc.revision());
        inner.ruby_service = ruby_service.clone();
        if let Some(engine) = inner.engine.as_mut() {
            engine.set_ruby_service(ruby_service);
        }
        for id in [SurfaceId::Headset, SurfaceId::Dialogue, SurfaceId::Reader] {
            let entry = &mut inner.entries[id.index()];
            if entry.active {
                entry.dirty = true;
            }
        }
    }

    pub(crate) fn notify_ruby_revision(&self, revision: u64) {
        let mut inner = crate::vr_overlay::sync::lock_unpoisoned(&self.0);
        if inner.ruby_revision == revision {
            return;
        }
        inner.ruby_revision = revision;
        for id in [SurfaceId::Headset, SurfaceId::Dialogue, SurfaceId::Reader] {
            let entry = &mut inner.entries[id.index()];
            if entry.active {
                entry.dirty = true;
            }
        }
    }

    pub(super) fn publish(
        &self,
        _app: &AppHandle,
        surface: SurfaceId,
        view: SurfaceView,
        hovered: Option<u8>,
        pressed: Option<u8>,
    ) -> Result<Option<SurfaceKey>, String> {
        let mut inner = crate::vr_overlay::sync::lock_unpoisoned(&self.0);
        let ruby_rev = inner.ruby_revision;
        let entry = &mut inner.entries[surface.index()];
        let key = entry.set_state(view, hovered, pressed, ruby_rev);
        Ok(Some(key))
    }

    fn set_active(&self, surface: SurfaceId, active: bool) {
        let mut inner = crate::vr_overlay::sync::lock_unpoisoned(&self.0);
        let entry = &mut inner.entries[surface.index()];
        if entry.active != active {
            entry.active = active;
            if active {
                entry.dirty = true;
            }
        }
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
        app: &AppHandle,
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
            app.state::<SurfaceHub>().set_active(self.surface, false);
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

    pub fn stop(&mut self, app: &AppHandle, backend: Option<&mut Backend>, kind: OverlayKind) {
        self.requested = false;
        self.finish_tick(app, backend, kind);
    }

    pub(super) fn request(&mut self, app: &AppHandle) -> Result<(), String> {
        self.requested = true;
        if !self.active {
            app.state::<SurfaceHub>().set_active(self.surface, true);
            self.active = true;
        }
        Ok(())
    }

    pub fn present(
        &mut self,
        app: &AppHandle,
        backend: &mut Backend,
        kind: OverlayKind,
        view: SurfaceView,
        hovered: Option<u8>,
        pressed: Option<u8>,
    ) -> Result<bool, String> {
        self.requested = true;
        let hub = app.state::<SurfaceHub>();
        if !self.active {
            hub.set_active(self.surface, true);
            self.active = true;
        }
        self.published_key = hub.publish(app, self.surface, view, hovered, pressed)?;
        self.service(app, backend, kind)
    }

    pub fn refresh(
        &mut self,
        app: &AppHandle,
        backend: &mut Backend,
        kind: OverlayKind,
        feedback: Option<(Option<u8>, Option<u8>, Option<f32>)>,
    ) -> Result<bool, String> {
        let hub = app.state::<SurfaceHub>();
        {
            let mut inner = crate::vr_overlay::sync::lock_unpoisoned(&hub.0);
            let entry = &mut inner.entries[self.surface.index()];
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
        }
        self.service(app, backend, kind)
    }

    fn service(
        &mut self,
        app: &AppHandle,
        backend: &mut Backend,
        kind: OverlayKind,
    ) -> Result<bool, String> {
        let now = Instant::now();
        let hub = app.state::<SurfaceHub>();
        let needs_render = {
            let inner = crate::vr_overlay::sync::lock_unpoisoned(&hub.0);
            let entry = &inner.entries[self.surface.index()];
            entry.active
                && entry.state.is_some()
                && (entry.dirty || !self.visible_frame || entry.needs_animation_tick(now))
        };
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

        #[cfg(windows)]
        let (key, draw) = {
            let mut inner = crate::vr_overlay::sync::lock_unpoisoned(&hub.0);
            let inner = &mut *inner;
            let locale = &inner.locale;
            let custom_font = inner.custom_font.as_deref();
            let ruby_service = inner.ruby_service.clone();
            let engine = inner
                .engine
                .get_or_insert_with(|| init_engine(locale, custom_font, ruby_service));
            let entry = &mut inner.entries[self.surface.index()];
            let Some(state) = entry.state.as_ref() else {
                return Ok(false);
            };
            let key = state.key;
            let (layout, draw) = engine.render_surface(state, &mut entry.runtime, now);
            let geometry_unchanged = entry.layout.as_ref().is_some_and(|prev| {
                prev.key == layout.key
                    && prev.regions == layout.regions
                    && prev.panels == layout.panels
                    && prev.menu_bounds == layout.menu_bounds
                    && prev.unplaced == layout.unplaced
                    && prev.page_count == layout.page_count
                    && prev.capture_bounds == layout.capture_bounds
            });
            if !geometry_unchanged {
                layout.validate(self.surface)?;
            }
            entry.layout = Some(Arc::new(layout));
            entry.dirty = false;
            entry.last_anim_paint = Some(now);
            D3D11_PAINTER.with(|cell| {
                let mut slot = cell.borrow_mut();
                let need_new = slot.as_ref().is_none_or(|(idx, _)| *idx != adapter_index);
                if need_new {
                    let painter =
                        crate::vr_overlay::gpu_ui::painter_d3d11::D3d11Painter::new(adapter_index)?;
                    *slot = Some((adapter_index, painter));
                }
                let (_, painter) = slot.as_mut().expect("painter initialized");
                painter.sync_atlases(&engine.text.atlas);
                Ok::<_, String>(())
            })?;
            (key, draw)
        };

        #[cfg(windows)]
        let captured = {
            let mut cap = capture.borrow_mut();
            D3D11_PAINTER.with(|cell| {
                let mut slot = cell.borrow_mut();
                let (_, painter) = slot.as_mut().expect("painter initialized");
                let (shared_handle, _) = painter.render_synced(&mut cap.target, &draw)?;
                Ok::<_, String>(frame::Captured { shared_handle })
            })?
        };

        #[cfg(all(linux_vr, target_arch = "x86_64"))]
        let (key, draw) = {
            let mut inner = crate::vr_overlay::sync::lock_unpoisoned(&hub.0);
            let inner = &mut *inner;
            let locale = &inner.locale;
            let custom_font = inner.custom_font.as_deref();
            let ruby_service = inner.ruby_service.clone();
            let engine = inner
                .engine
                .get_or_insert_with(|| init_engine(locale, custom_font, ruby_service));
            let entry = &mut inner.entries[self.surface.index()];
            let Some(state) = entry.state.as_ref() else {
                return Ok(false);
            };
            let key = state.key;
            let (layout, draw) = engine.render_surface(state, &mut entry.runtime, now);
            let geometry_unchanged = entry.layout.as_ref().is_some_and(|prev| {
                prev.key == layout.key
                    && prev.regions == layout.regions
                    && prev.panels == layout.panels
                    && prev.menu_bounds == layout.menu_bounds
                    && prev.unplaced == layout.unplaced
                    && prev.page_count == layout.page_count
                    && prev.capture_bounds == layout.capture_bounds
            });
            if !geometry_unchanged {
                layout.validate(self.surface)?;
            }
            entry.layout = Some(Arc::new(layout));
            entry.dirty = false;

            if backend.uses_shared_vulkan_painter() {
                backend.sync_vulkan_atlases(&engine.text.atlas);
            } else {
                VULKAN_PAINTER.with(|cell| {
                    let mut slot = cell.borrow_mut();
                    if slot.is_none() {
                        *slot =
                            Some(crate::vr_overlay::gpu_ui::painter_vulkan::VulkanPainter::new()?);
                    }
                    let painter = slot.as_mut().expect("vulkan painter");
                    painter.sync_atlases(&engine.text.atlas);
                    Ok::<_, String>(())
                })?;
            }

            (key, draw)
        };

        #[cfg(all(linux_vr, target_arch = "x86_64"))]
        let captured = if backend.uses_shared_vulkan_painter() {
            frame::Captured::Gpu(RefCell::new(Some(draw)))
        } else {
            VULKAN_PAINTER.with(|cell| {
                let mut slot = cell.borrow_mut();
                let painter = slot.as_mut().expect("vulkan painter");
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

    pub fn current_frame(&self, app: &AppHandle) -> bool {
        let hub = app.state::<SurfaceHub>();
        let inner = crate::vr_overlay::sync::lock_unpoisoned(&hub.0);
        let entry = &inner.entries[self.surface.index()];
        entry.active
            && self.visible_frame
            && self.published_key.is_some()
            && self.published_key == self.retained_key
    }

    pub fn has_published_key(&self) -> bool {
        self.published_key.is_some()
    }

    pub fn hold_for_fade(
        &mut self,
        _app: &AppHandle,
        backend: &Backend,
        kind: OverlayKind,
    ) -> bool {
        let ready =
            self.visible_frame && self.retained_key.is_some() && backend.has_surface_texture(kind);
        if ready {
            self.requested = true;
        }
        ready
    }

    pub fn confirm_frame(&mut self, _app: &AppHandle, accepted: bool) {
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
    app: &AppHandle,
    adapter_index: u32,
    target: &mut frame::Capture,
    key: SurfaceKey,
    dark: bool,
    scene: &crate::vr_overlay::ocr_plane::OcrScene,
) -> Result<(SurfaceLayout, frame::Captured), String> {
    let (layout, draw) = {
        let hub = app.state::<SurfaceHub>();
        let mut inner = crate::vr_overlay::sync::lock_unpoisoned(&hub.0);
        let engine = inner.engine_mut();
        let (layout, draw) = crate::vr_overlay::gpu_ui::views::passive::render_ocr_result(
            &mut engine.text,
            key,
            dark,
            scene,
        );
        layout.validate(SurfaceId::OcrResult)?;
        D3D11_PAINTER.with(|cell| {
            let mut slot = cell.borrow_mut();
            if slot.as_ref().is_none_or(|(idx, _)| *idx != adapter_index) {
                let painter =
                    crate::vr_overlay::gpu_ui::painter_d3d11::D3d11Painter::new(adapter_index)?;
                *slot = Some((adapter_index, painter));
            }
            let (_, painter) = slot.as_mut().expect("painter initialized");
            painter.sync_atlases(&engine.text.atlas);
            Ok::<_, String>(())
        })?;
        (layout, draw)
    };
    let shared_handle = D3D11_PAINTER.with(|cell| {
        let mut slot = cell.borrow_mut();
        let (_, painter) = slot.as_mut().expect("painter initialized");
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

    let mut engine = GpuUiEngine::new();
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
        let (layout, draw) = engine.render_surface(&state, &mut rt, Instant::now());
        if let Err(err) = layout.validate(surface) {
            tracing::error!(surface = surface.name(), "Smoke layout invalid: {err}");
            app.exit(1);
            return;
        }
        let mut target = D3d11SurfaceTarget::new(w, h);
        let (handle, bounds) = match painter.render(&mut target, &engine.text.atlas, &draw) {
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
}
