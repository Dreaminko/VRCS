//! Rust-native GPU UI layout and rasterization for all VR Overlay surfaces.

pub mod caption;
pub mod draw;
pub mod icons;
pub mod layout;
#[cfg(any(windows, test))]
pub mod markdown;
pub mod ocr_scene;
#[cfg(windows)]
pub mod painter_d3d11;
#[cfg(all(linux_vr, target_arch = "x86_64"))]
pub mod painter_vulkan;
pub mod ruby_layout;
pub mod text;
pub mod theme;
pub mod views;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use self::draw::DrawList;
use self::text::TextEngine;
use crate::vr_overlay::surface_protocol::{
    ReaderIdentity, SurfaceId, SurfaceKey, SurfaceLayout, SurfaceState, SurfaceView,
    reader_identity,
};

#[derive(Debug, Default, Clone)]
pub struct SurfaceRuntimeState {
    pub scroll_y: f32,
    pub scroll_height: f32,
    pub client_height: f32,
    pub dialogue_following: bool,
    pub reader_needs_page_sync: bool,
    pub last_scroll_key: Option<SurfaceKey>,
    pub saved_reader_scroll: HashMap<u64, f32>,
    #[cfg(windows)]
    pub cached_markdown: Option<(u64, usize, Vec<markdown::MdBlock>)>,
    #[cfg(windows)]
    pub anim_start: Option<Instant>,
}

pub struct GpuUiEngine {
    pub text: TextEngine,
    pub ruby: Option<Arc<vrcs_core::ruby::RubyService>>,
}

impl Default for GpuUiEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl GpuUiEngine {
    pub fn new() -> Self {
        Self {
            text: TextEngine::new(),
            ruby: None,
        }
    }

    pub fn set_ruby_service(&mut self, ruby: Option<Arc<vrcs_core::ruby::RubyService>>) {
        self.ruby = ruby;
    }

    pub fn render_surface(
        &mut self,
        state: &SurfaceState,
        runtime: &mut SurfaceRuntimeState,
        now: Instant,
    ) -> (SurfaceLayout, DrawList) {
        if let SurfaceView::Dashboard { dashboard, .. } = &state.view {
            let _ = self.text.set_locale(&dashboard.locale);
        }
        if runtime.last_scroll_key != Some(state.scroll_key) {
            runtime.last_scroll_key = Some(state.scroll_key);
            runtime.dialogue_following = true;
            if let Some(id) = reader_identity(&state.view) {
                let hash = hash_reader_identity(&id);
                if let Some(&saved) = runtime.saved_reader_scroll.get(&hash) {
                    runtime.scroll_y = saved;
                    runtime.reader_needs_page_sync = false;
                } else {
                    runtime.scroll_y = 0.0;
                    runtime.reader_needs_page_sync = true;
                }
            } else {
                runtime.scroll_y = 0.0;
                runtime.reader_needs_page_sync = false;
            }
        }
        views::render_surface(&mut self.text, self.ruby.as_ref(), state, runtime, now)
    }

    pub fn apply_scroll(
        surface: SurfaceId,
        delta: f32,
        view: Option<&SurfaceView>,
        runtime: &mut SurfaceRuntimeState,
    ) -> bool {
        if !delta.is_finite() || delta == 0.0 {
            return false;
        }
        let client_h = runtime.client_height;
        let max_scroll = (runtime.scroll_height - client_h).max(0.0);
        if client_h <= 0.0 || max_scroll <= 0.0 {
            return false;
        }
        let next = (runtime.scroll_y + delta * client_h).clamp(0.0, max_scroll);
        if (next - runtime.scroll_y).abs() > 0.01 {
            runtime.scroll_y = next;
            if surface == SurfaceId::Dialogue {
                runtime.dialogue_following = delta >= 0.0 && next >= max_scroll - 2.0;
            } else if surface == SurfaceId::Reader {
                runtime.reader_needs_page_sync = false;
                if let Some(view) = view {
                    Self::save_reader_scroll(view, runtime);
                }
            }
            return true;
        }
        false
    }

    pub fn save_reader_scroll(view: &SurfaceView, runtime: &mut SurfaceRuntimeState) {
        if let Some(id) = reader_identity(view) {
            if runtime.saved_reader_scroll.len() >= 64 {
                runtime.saved_reader_scroll.clear();
            }
            let hash = hash_reader_identity(&id);
            runtime.saved_reader_scroll.insert(hash, runtime.scroll_y);
        }
    }
}

fn hash_reader_identity(id: &ReaderIdentity) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    id.hash(&mut h);
    h.finish()
}

#[cfg(all(test, any(windows, linux_vr)))]
mod tests {
    use std::sync::Arc;
    use std::time::Instant;

    use super::*;
    use crate::vr_overlay::caption_status::CaptionLabels;
    use crate::vr_overlay::control_protocol::ControlSnapshot;
    use crate::vr_overlay::dashboard::{CaptionVisibility, DashboardUi, DashboardViewModel};
    use crate::vr_overlay::placement::Mode;
    use crate::vr_overlay::player_audio_ui::{Prompt, Section};
    use crate::vr_overlay::presentation::{CaptionOriginal, MessageSide, WristMessage};
    use crate::vr_overlay::surface_protocol::{SurfaceId, SurfaceKey, SurfaceState};

    fn sample_state(view: SurfaceView) -> SurfaceState {
        let key = SurfaceKey {
            generation: 1,
            revision: 1,
        };
        SurfaceState {
            key,
            scroll_key: key,
            view,
            hovered: None,
            pressed: None,
            pointer: None,
        }
    }

    fn sample_messages() -> Vec<WristMessage> {
        vec![
            WristMessage {
                speaker: Some("Alice".into()),
                text: "Hello VRCS!".into(),
                side: MessageSide::Left,
                original: Some(CaptionOriginal {
                    source: "whisper".into(),
                    track_id: Some("p1".into()),
                    text: "こんにちは".into(),
                    language: Some("ja".into()),
                    detected_language: Some("ja".into()),
                    translation_sources: vec![],
                    live: false,
                }),
                lines: Vec::new(),
            },
            WristMessage {
                speaker: Some("Me".into()),
                text: "Testing Rust GPU overlay rendering.\nRust GPU 渲染测试。".into(),
                side: MessageSide::Right,
                original: Some(CaptionOriginal {
                    source: "self".into(),
                    track_id: Some("self".into()),
                    text: "Testing Rust GPU overlay rendering.".into(),
                    language: Some("en".into()),
                    detected_language: Some("en".into()),
                    translation_sources: vec![],
                    live: true,
                }),
                lines: Vec::new(),
            },
        ]
    }

    fn sample_views() -> Vec<(SurfaceId, SurfaceView)> {
        let dashboard: DashboardViewModel =
            serde_json::from_str(include_str!("../preview-fixture.json")).expect("valid fixture");
        let dark = false;
        #[cfg_attr(not(windows), allow(unused_mut))]
        let mut views = vec![
            (
                SurfaceId::Menu,
                SurfaceView::Menu {
                    players_open: false,
                    players_title: String::new(),
                    items: vrcs_core::DEFAULT_WRIST_MENU_ITEMS.to_vec(),
                    controls: ControlSnapshot {
                        dark,
                        ..Default::default()
                    },
                    hold_progress: Some(0.65),
                    edit_mode: None,
                },
            ),
            (
                SurfaceId::Dialogue,
                SurfaceView::Dialogue {
                    visibility: CaptionVisibility::default(),
                    max_visible_players: None,
                    max_entries: 12,
                    controls: ControlSnapshot {
                        dark,
                        ..Default::default()
                    },
                    messages: sample_messages(),
                    notice: Some("Synced".into()),
                    notice_error: false,
                    labels: CaptionLabels::default(),
                    mode: Mode::Wrist,
                    follow_view: true,
                    busy: false,
                    error: None,
                    font_size: 26,
                    opacity: 0.94,
                    edit_mode: None,
                },
            ),
            (
                SurfaceId::Headset,
                SurfaceView::Headset {
                    visibility: CaptionVisibility::default(),
                    max_visible_players: None,
                    dark,
                    messages: sample_messages(),
                    notice: None,
                    notice_error: false,
                    labels: CaptionLabels::default(),
                    lines_per_language: 2,
                    font_size: 28,
                    opacity: 0.92,
                    edit_mode: None,
                },
            ),
            (
                SurfaceId::Dashboard,
                SurfaceView::Dashboard {
                    dark,
                    dashboard: Arc::new(dashboard),
                    ui: DashboardUi::default(),
                },
            ),
            (
                SurfaceId::PlayerAudio,
                SurfaceView::PlayerAudio {
                    dark,
                    notice: Prompt {
                        request_id: 1,
                        title: "Player audio consent".into(),
                        intro: "Review audio consent terms.".into(),
                        sections: vec![Section {
                            title: "Scope".into(),
                            paragraphs: vec!["Only selected players are processed.".into()],
                        }],
                        remaining_seconds: 0,
                        reading_status: "Ready".into(),
                        confirm: "Confirm".into(),
                        cancel: "Cancel".into(),
                        previous: "Prev".into(),
                        next: "Next".into(),
                        scroll_hint: "Scroll".into(),
                    },
                },
            ),
        ];
        #[cfg(windows)]
        {
            use crate::vr_overlay::ocr_plane::{OcrScene, OcrSceneBlock};
            use crate::vr_overlay::ocr_progress::{ProgressTask, ProgressView, Stage};
            use crate::vr_overlay::ocr_wrist::{View as ReaderView, ViewMode};
            use crate::vr_overlay::wrist_labels::WristLabels;

            views.push((
                SurfaceId::Reader,
                SurfaceView::Reader {
                    dark,
                    labels: WristLabels::default(),
                    reader: ReaderView {
                        mode: ViewMode::Vision,
                        source: "What does this menu say?".into(),
                        translation: "### Settings\n\n- **Audio**: `Enabled`\n\n| Key | Value |\n| --- | --- |\n| Mode | Live |".into(),
                        translation_label: "Answer".into(),
                        target_language: None,
                        title: "Vision".into(),
                        status: "complete".into(),
                        detail: String::new(),
                        block_index: 0,
                        block_count: 2,
                        page: 0,
                        pinned: false,
                        world_anchored: false,
                        follow_view: false,
                        source_only: false,
                        language_count: 1,
                        hovered: None,
                    },
                    font_size: 26,
                    opacity: 0.94,
                },
            ));
            views.push((
                SurfaceId::OcrProgress,
                SurfaceView::OcrProgress {
                    dark,
                    progress: Some(ProgressView {
                        task: ProgressTask::Ocr,
                        scan_id: 1,
                        status: "Translating".into(),
                        detail: "2 / 4 blocks".into(),
                        elapsed_seconds: 1,
                        stages: [
                            Stage::Complete,
                            Stage::Complete,
                            Stage::Active,
                            Stage::Pending,
                        ],
                        stage_labels: [
                            "Capture".into(),
                            "Recognize".into(),
                            "Translate".into(),
                            "Display".into(),
                        ],
                        translation_fraction: Some((2, 4)),
                    }),
                },
            ));
            views.push((SurfaceId::OcrSelection, SurfaceView::OcrSelection { dark }));
            views.push((
                SurfaceId::OcrResult,
                SurfaceView::OcrResult {
                    dark,
                    scene: Arc::new(OcrScene {
                        aspect: 1.6,
                        opacity: 0.94,
                        blocks: vec![OcrSceneBlock {
                            id: 0,
                            text: "Open Settings · 打开设置".into(),
                            quad: [[0.12, 0.18], [0.52, 0.20], [0.50, 0.34], [0.11, 0.32]],
                            masks: vec![[[0.12, 0.18], [0.52, 0.20], [0.50, 0.34], [0.11, 0.32]]],
                        }],
                        excluded: vec![],
                    }),
                },
            ));
        }
        views
    }

    #[test]
    fn caption_filters_and_slices_headset_and_dialogue() {
        let msgs = sample_messages();
        let vis = CaptionVisibility {
            hidden_tracks: vec!["p1".into()],
            hidden_source_languages: vec![],
        };
        let out = caption::visible_caption_messages(true, &msgs, &vis, None, 10);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].speaker.as_deref(), Some("Me"));
    }

    #[test]
    fn markdown_parses_blocks_and_inline_styles() {
        let blocks = markdown::parse_markdown(
            "# Title\n\n- [x] Done with **bold** and `code`\n\n| A | B |\n| - | - |\n| 1 | 2 |",
        );
        assert!(blocks.len() >= 3);
    }

    #[cfg(windows)]
    #[test]
    fn ocr_scene_places_cards_and_valid_homographies() {
        use crate::vr_overlay::ocr_plane::{OcrScene, OcrSceneBlock};

        let mut engine = TextEngine::new();
        let scene = OcrScene {
            aspect: 1.6,
            opacity: 0.94,
            blocks: vec![
                OcrSceneBlock {
                    id: 0,
                    text: "Open Settings".into(),
                    quad: [[0.10, 0.15], [0.45, 0.16], [0.44, 0.28], [0.10, 0.27]],
                    masks: vec![[[0.10, 0.15], [0.45, 0.16], [0.44, 0.28], [0.10, 0.27]]],
                },
                OcrSceneBlock {
                    id: 1,
                    text: "Short label".into(),
                    quad: [[0.55, 0.55], [0.72, 0.55], [0.72, 0.62], [0.55, 0.62]],
                    masks: vec![[[0.55, 0.55], [0.72, 0.55], [0.72, 0.62], [0.55, 0.62]]],
                },
            ],
            excluded: vec![],
        };
        let laid =
            ocr_scene::layout_ocr_scene(&scene, &mut |s, sz| engine.measure_line_width(s, sz, 600));
        assert_eq!(laid.cards.len(), 2);
        for card in &laid.cards {
            assert!(ocr_scene::quad_homography(&card.quad, card.width, card.height).is_some());
        }
    }

    #[cfg(windows)]
    #[test]
    fn ocr_scene_places_compact_card_in_place() {
        use crate::vr_overlay::ocr_plane::{OcrScene, OcrSceneBlock};

        let mut engine = TextEngine::new();
        let scene = OcrScene {
            aspect: 1.6,
            opacity: 0.94,
            blocks: vec![OcrSceneBlock {
                id: 0,
                text: "Compact label".into(),
                quad: [[0.10, 0.20], [0.30, 0.20], [0.30, 0.225], [0.10, 0.225]],
                masks: vec![[[0.10, 0.20], [0.30, 0.20], [0.30, 0.225], [0.10, 0.225]]],
            }],
            excluded: vec![],
        };
        let laid =
            ocr_scene::layout_ocr_scene(&scene, &mut |s, sz| engine.measure_line_width(s, sz, 600));
        assert_eq!(laid.cards.len(), 1);
        assert!(laid.cards[0].font_size <= 28.0);
    }

    #[cfg(windows)]
    #[test]
    fn ocr_scene_keeps_dense_lines_and_vertical_strips_in_place() {
        use crate::vr_overlay::ocr_plane::{OcrScene, OcrSceneBlock};

        let mut engine = TextEngine::new();
        let blocks: Vec<_> = (0..12)
            .map(|id| {
                let y = 0.08 + id as f32 * 0.05;
                OcrSceneBlock {
                    id,
                    text: format!("Translated line number {id}"),
                    quad: [[0.10, y], [0.50, y], [0.50, y + 0.025], [0.10, y + 0.025]],
                    masks: vec![],
                }
            })
            .chain(std::iter::once(OcrSceneBlock {
                id: 99,
                text: "Vertical sign translation".into(),
                quad: [[0.75, 0.15], [0.78, 0.15], [0.78, 0.65], [0.75, 0.65]],
                masks: vec![],
            }))
            .collect();
        let scene = OcrScene {
            aspect: 1.5,
            opacity: 0.94,
            blocks,
            excluded: vec![],
        };
        let laid =
            ocr_scene::layout_ocr_scene(&scene, &mut |s, sz| engine.measure_line_width(s, sz, 600));
        assert!(laid.unplaced.is_empty(), "unplaced: {:?}", laid.unplaced);
        assert_eq!(laid.cards.len(), 13);
    }

    #[test]
    fn all_surfaces_render_valid_layouts() {
        let mut engine = GpuUiEngine::new();
        let now = Instant::now();
        for (surface, view) in sample_views() {
            let mut rt = SurfaceRuntimeState::default();
            let (layout, draw) = engine.render_surface(&sample_state(view), &mut rt, now);
            layout
                .validate(surface)
                .unwrap_or_else(|e| panic!("{} failed validation: {e}", surface.name()));
            let has_geometry = !draw.instances.is_empty()
                || !draw.mask_vertices.is_empty()
                || !draw.ocr_cards.is_empty();
            assert!(has_geometry, "{} emitted no geometry", surface.name());
        }
    }

    #[cfg(windows)]
    #[test]
    fn d3d11_renders_visible_pixels_for_surfaces() {
        use super::painter_d3d11::{D3d11Painter, D3d11SurfaceTarget};

        let Ok(mut painter) = D3d11Painter::new_for_test() else {
            return;
        };
        let mut engine = GpuUiEngine::new();
        let now = Instant::now();
        let dump_dir = std::env::var_os("VRCS_GPU_UI_DUMP_DIR").map(std::path::PathBuf::from);
        if let Some(dir) = &dump_dir {
            let _ = std::fs::create_dir_all(dir);
        }

        for (surface, view) in sample_views() {
            let mut rt = SurfaceRuntimeState::default();
            let (_layout, draw) = engine.render_surface(&sample_state(view), &mut rt, now);
            let mut target = D3d11SurfaceTarget::new(draw.width, draw.height);
            let (handle, bounds) = painter
                .render(&mut target, &engine.text.atlas, &draw)
                .unwrap_or_else(|e| panic!("D3D11 render {} failed: {e}", surface.name()));
            let rgba = painter
                .readback_rgba(&target, handle, bounds)
                .unwrap_or_else(|e| panic!("D3D11 readback {} failed: {e}", surface.name()));
            assert!(
                rgba.as_chunks::<4>().0.iter().any(|px| px[3] > 0),
                "{} produced completely transparent output",
                surface.name()
            );
            if let Some(dir) = &dump_dir {
                let rw = bounds[2] - bounds[0];
                let rh = bounds[3] - bounds[1];
                let file = std::fs::File::create(dir.join(format!("{}.png", surface.name())))
                    .expect("create png");
                let mut enc = png::Encoder::new(file, rw, rh);
                enc.set_color(png::ColorType::Rgba);
                enc.set_depth(png::BitDepth::Eight);
                let mut writer = enc.write_header().expect("png header");
                writer.write_image_data(&rgba).expect("png write");
            }
        }
    }

    #[test]
    fn hover_change_hits_shaping_cache_without_new_atlas_writes() {
        let mut engine = GpuUiEngine::new();
        let dashboard: DashboardViewModel =
            serde_json::from_str(include_str!("../preview-fixture.json")).expect("valid fixture");
        let mut state = sample_state(SurfaceView::Dashboard {
            dark: false,
            dashboard: Arc::new(dashboard),
            ui: DashboardUi::default(),
        });
        let mut rt = SurfaceRuntimeState::default();
        let now = Instant::now();
        let _ = engine.render_surface(&state, &mut rt, now);
        let r8_dirty_after_warmup = engine.text.atlas.r8_dirty.len();
        let rgba_dirty_after_warmup = engine.text.atlas.rgba_dirty.len();

        state.hovered = Some(2);
        let (layout, draw) = engine.render_surface(&state, &mut rt, now);
        layout.validate(SurfaceId::Dashboard).unwrap();
        assert!(!draw.instances.is_empty());
        assert_eq!(engine.text.atlas.r8_dirty.len(), r8_dirty_after_warmup);
        assert_eq!(engine.text.atlas.rgba_dirty.len(), rgba_dirty_after_warmup);
    }

    #[test]
    fn menu_hover_tooltip_glyphs_stay_centered_inside_tooltip_box() {
        use super::draw::InstanceKind;

        let mut engine = GpuUiEngine::new();
        let now = Instant::now();
        let mut rt = SurfaceRuntimeState::default();

        for (hovered_id, tip_label) in [
            (0u8, "字幕"),
            (3u8, "Capture speech and translate it immediately"),
        ] {
            let mut controls = ControlSnapshot::default();
            controls.items[0].available = true;
            controls.items[0].label = tip_label.into();
            controls.items[3].available = true;
            controls.items[3].label = tip_label.into();
            let mut state = sample_state(SurfaceView::Menu {
                players_open: false,
                players_title: String::new(),
                items: vrcs_core::DEFAULT_WRIST_MENU_ITEMS.to_vec(),
                controls,
                hold_progress: None,
                edit_mode: None,
            });
            state.hovered = Some(hovered_id);

            let (layout, draw) = engine.render_surface(&state, &mut rt, now);
            layout.validate(SurfaceId::Menu).unwrap();

            // Tooltips are emitted last: the final Rect is the tooltip background, followed by its glyphs.
            let tip_idx = draw
                .instances
                .iter()
                .rposition(|inst| inst.kind == InstanceKind::Rect as u32)
                .expect("tooltip background rect");
            let tip_rect = draw.instances[tip_idx].rect;
            assert!(
                tip_rect[2] <= 230.5,
                "menu tooltip exceeds max_width: {:?}",
                tip_rect
            );

            let glyphs = &draw.instances[tip_idx + 1..];
            assert!(!glyphs.is_empty(), "tooltip emitted no glyph instances");

            let mut min_x = f32::INFINITY;
            let mut max_x = f32::NEG_INFINITY;
            for g in glyphs {
                assert_eq!(g.kind, InstanceKind::MaskR8 as u32);
                assert!(
                    g.rect[0] >= tip_rect[0] + 10.0
                        && g.rect[0] + g.rect[2] <= tip_rect[0] + tip_rect[2] - 10.0,
                    "tooltip glyph {:?} overflowed rect {:?}",
                    g.rect,
                    tip_rect
                );
                assert!(
                    g.rect[1] >= tip_rect[1] && g.rect[1] + g.rect[3] <= tip_rect[1] + tip_rect[3],
                    "tooltip glyph {:?} vertically outside rect {:?}",
                    g.rect,
                    tip_rect
                );
                min_x = min_x.min(g.rect[0]);
                max_x = max_x.max(g.rect[0] + g.rect[2]);
            }
            let rect_cx = tip_rect[0] + tip_rect[2] * 0.5;
            let text_cx = (min_x + max_x) * 0.5;
            assert!(
                (text_cx - rect_cx).abs() <= 4.0,
                "tooltip text center {text_cx} shifted vs rect center {rect_cx} (rect={tip_rect:?})"
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn reader_right_aligned_header_stays_within_surface_bounds() {
        use super::draw::InstanceKind;
        use crate::vr_overlay::ocr_wrist::{View as ReaderView, ViewMode};
        use crate::vr_overlay::wrist_labels::WristLabels;

        let mut engine = GpuUiEngine::new();
        let mut rt = SurfaceRuntimeState::default();
        let now = Instant::now();
        let state = sample_state(SurfaceView::Reader {
            dark: false,
            labels: WristLabels::default(),
            reader: ReaderView {
                mode: ViewMode::Ocr,
                source: "Source".into(),
                translation: "Translated".into(),
                translation_label: "Translation".into(),
                target_language: None,
                title: "Reader".into(),
                status: "complete".into(),
                detail: "Done".into(),
                block_index: 0,
                block_count: 3,
                page: 0,
                pinned: false,
                world_anchored: false,
                follow_view: false,
                source_only: false,
                language_count: 1,
                hovered: None,
            },
            font_size: 26,
            opacity: 0.94,
        });
        let (layout, draw) = engine.render_surface(&state, &mut rt, now);
        layout.validate(SurfaceId::Reader).unwrap();
        let mask_r8 = InstanceKind::MaskR8 as u32;
        for inst in &draw.instances {
            if inst.kind == mask_r8 {
                assert!(
                    inst.rect[0] >= 0.0 && inst.rect[0] + inst.rect[2] <= draw.width as f32,
                    "glyph out of reader surface bounds: {:?} (w={})",
                    inst.rect,
                    draw.width
                );
            }
        }
    }

    #[test]
    fn thumbstick_scroll_scales_by_viewport_and_does_not_snap_back() {
        let mut engine = GpuUiEngine::new();
        let now = Instant::now();

        // 1. Dialogue: auto-follows bottom initially, then gentle upward scroll unlocks following.
        let mut rt = SurfaceRuntimeState::default();
        let long_messages: Vec<WristMessage> = (0..10)
            .map(|i| WristMessage {
                speaker: Some(format!("Speaker {i}")),
                text: "Overflowing VRCS dialogue subtitle line to make the viewport scrollable.\n第二行测试文本。".into(),
                side: if i % 2 == 0 {
                    MessageSide::Left
                } else {
                    MessageSide::Right
                },
                original: None,
                lines: Vec::new(),
            })
            .collect();
        let view = SurfaceView::Dialogue {
            visibility: CaptionVisibility::default(),
            max_visible_players: None,
            max_entries: 12,
            controls: ControlSnapshot::default(),
            messages: long_messages,
            notice: None,
            notice_error: false,
            labels: CaptionLabels::default(),
            mode: Mode::Wrist,
            follow_view: true,
            busy: false,
            error: None,
            font_size: 26,
            opacity: 0.94,
            edit_mode: None,
        };
        let state = sample_state(view.clone());
        let (_, draw_bottom) = engine.render_surface(&state, &mut rt, now);
        assert!(
            rt.scroll_height > rt.client_height,
            "dialogue did not overflow"
        );
        let max_scroll = rt.scroll_height - rt.client_height;
        assert!((rt.scroll_y - max_scroll).abs() < 0.5);
        assert!(rt.dialogue_following);

        // Even a gentle <2px upward delta must scroll and disengage auto-follow.
        assert!(GpuUiEngine::apply_scroll(
            SurfaceId::Dialogue,
            -0.001,
            Some(&view),
            &mut rt
        ));
        assert!(!rt.dialogue_following);
        let expected_after_gentle = (max_scroll - 0.001 * rt.client_height).max(0.0);
        assert!((rt.scroll_y - expected_after_gentle).abs() < 0.1);

        // Typical 90Hz thumbstick upward tick (~1.5 viewport heights/sec * 1/90s ≈ -0.016).
        assert!(GpuUiEngine::apply_scroll(
            SurfaceId::Dialogue,
            -0.016,
            Some(&view),
            &mut rt
        ));
        let scrolled_y = rt.scroll_y;
        assert!(scrolled_y < max_scroll - 5.0);
        let (_, draw_scrolled) = engine.render_surface(&state, &mut rt, now);
        assert!(
            (rt.scroll_y - scrolled_y).abs() < 0.1,
            "dialogue snapped back on re-render: {} vs {}",
            rt.scroll_y,
            scrolled_y
        );
        assert_ne!(
            draw_bottom
                .instances
                .iter()
                .map(|i| i.rect[1].to_bits())
                .collect::<Vec<_>>(),
            draw_scrolled
                .instances
                .iter()
                .map(|i| i.rect[1].to_bits())
                .collect::<Vec<_>>()
        );

        // Scrolling down to bottom re-engages auto-follow.
        assert!(GpuUiEngine::apply_scroll(
            SurfaceId::Dialogue,
            1.0,
            Some(&view),
            &mut rt
        ));
        assert!((rt.scroll_y - max_scroll).abs() < 0.5);
        assert!(rt.dialogue_following);

        // 2. PlayerAudio: Prev/Next & thumbstick scale by client_height.
        let mut pa_rt = SurfaceRuntimeState::default();
        let pa_state = sample_state(SurfaceView::PlayerAudio {
            dark: false,
            notice: Prompt {
                request_id: 1,
                title: "Audio consent".into(),
                intro: "Intro paragraph.".into(),
                sections: (0..8)
                    .map(|i| Section {
                        title: format!("Section {i}"),
                        paragraphs: vec![
                            "Long explanation paragraph that fills the consent viewport vertically so scrolling is required.".into(),
                            "Second paragraph in section.".into(),
                        ],
                    })
                    .collect(),
                remaining_seconds: 0,
                reading_status: "Ready".into(),
                confirm: "Confirm".into(),
                cancel: "Cancel".into(),
                previous: "Prev".into(),
                next: "Next".into(),
                scroll_hint: "Scroll".into(),
            },
        });
        let _ = engine.render_surface(&pa_state, &mut pa_rt, now);
        assert!(
            pa_rt.scroll_height > pa_rt.client_height,
            "player audio did not overflow"
        );
        assert!(GpuUiEngine::apply_scroll(
            SurfaceId::PlayerAudio,
            0.25,
            Some(&pa_state.view),
            &mut pa_rt,
        ));
        let expected_pa =
            (0.25 * pa_rt.client_height).min(pa_rt.scroll_height - pa_rt.client_height);
        assert!((pa_rt.scroll_y - expected_pa).abs() < 0.5);

        // 3. Reader on page 1: initial page sync applies geom.offset, scrolling back to 0 stays at 0.
        #[cfg(windows)]
        {
            use crate::vr_overlay::ocr_wrist::{View as ReaderView, ViewMode};
            use crate::vr_overlay::wrist_labels::WristLabels;

            let mut r_rt = SurfaceRuntimeState::default();
            let long_translation = (0..30)
                .map(|i| format!("Line {i}: Translated OCR text block for scrolling check."))
                .collect::<Vec<_>>()
                .join("\n");
            let r_state = sample_state(SurfaceView::Reader {
                dark: false,
                labels: WristLabels::default(),
                reader: ReaderView {
                    mode: ViewMode::Ocr,
                    source: "Source text".into(),
                    translation: long_translation,
                    translation_label: "Translation".into(),
                    target_language: None,
                    title: "Reader".into(),
                    status: "complete".into(),
                    detail: String::new(),
                    block_index: 0,
                    block_count: 1,
                    page: 1,
                    pinned: false,
                    world_anchored: false,
                    follow_view: false,
                    source_only: false,
                    language_count: 1,
                    hovered: None,
                },
                font_size: 28,
                opacity: 0.94,
            });
            let _ = engine.render_surface(&r_state, &mut r_rt, now);
            assert!(
                r_rt.scroll_height > r_rt.client_height,
                "reader did not overflow"
            );
            assert!(
                r_rt.scroll_y > 10.0,
                "expected initial page 1 offset > 10px, got {}",
                r_rt.scroll_y
            );

            // Scroll all the way back to top via thumbstick and re-render.
            assert!(GpuUiEngine::apply_scroll(
                SurfaceId::Reader,
                -2.0,
                Some(&r_state.view),
                &mut r_rt,
            ));
            assert!((r_rt.scroll_y - 0.0).abs() < 0.01);
            let _ = engine.render_surface(&r_state, &mut r_rt, now);
            assert!(
                r_rt.scroll_y <= 0.5,
                "reader snapped back to page offset after manual scroll to top: {}",
                r_rt.scroll_y
            );
        }
    }

    #[test]
    fn language_preset_buttons_have_gaps() {
        use crate::vr_overlay::dashboard::{
            DashboardAction, DashboardCommand, DashboardPage, DashboardPicker,
        };

        let mut engine = GpuUiEngine::new();
        let mut rt = SurfaceRuntimeState::default();
        let dashboard: DashboardViewModel =
            serde_json::from_str(include_str!("../preview-fixture.json")).expect("valid fixture");
        let state = sample_state(SurfaceView::Dashboard {
            dark: false,
            dashboard: Arc::new(dashboard),
            ui: DashboardUi {
                page: DashboardPage::Language,
                ..Default::default()
            },
        });
        let (layout, _) = engine.render_surface(&state, &mut rt, Instant::now());
        layout.validate(SurfaceId::Dashboard).unwrap();

        let w = SurfaceId::Dashboard.size().0 as f32;
        let find_x = |pred: &dyn Fn(&DashboardCommand) -> bool| -> [f32; 2] {
            let r = layout
                .regions
                .iter()
                .find(|r| r.dashboard.as_ref().is_some_and(pred))
                .expect("preset button region missing");
            [r.bounds[0] * w, r.bounds[2] * w]
        };
        let apply =
            find_x(&|c| matches!(c, DashboardCommand::Picker(DashboardPicker::ApplyPreset)));
        let save = find_x(&|c| {
            matches!(
                c,
                DashboardCommand::Action(DashboardAction::SaveLanguagePreset(_))
            )
        });
        let delete =
            find_x(&|c| matches!(c, DashboardCommand::Picker(DashboardPicker::DeletePreset)));

        let gap_ab = save[0] - apply[1];
        let gap_bc = delete[0] - save[1];
        assert!(
            (gap_ab - 12.0).abs() <= 1.5,
            "expected ~12px gap between apply and save, got {gap_ab} ({apply:?} -> {save:?})"
        );
        assert!(
            (gap_bc - 12.0).abs() <= 1.5,
            "expected ~12px gap between save and delete, got {gap_bc} ({save:?} -> {delete:?})"
        );
    }

    #[test]
    fn dashboard_display_includes_wrist_menu_toggle_within_bounds() {
        use crate::vr_overlay::dashboard::{DashboardAction, DashboardCommand, DashboardPage};

        let mut engine = GpuUiEngine::new();
        let mut rt = SurfaceRuntimeState::default();
        let base: DashboardViewModel =
            serde_json::from_str(include_str!("../preview-fixture.json")).expect("valid fixture");

        for master_enabled in [true, false] {
            let mut dashboard = base.clone();
            dashboard.enabled = master_enabled;
            let state = sample_state(SurfaceView::Dashboard {
                dark: false,
                dashboard: Arc::new(dashboard),
                ui: DashboardUi {
                    page: DashboardPage::Display,
                    ..Default::default()
                },
            });
            let (layout, _) = engine.render_surface(&state, &mut rt, Instant::now());
            layout.validate(SurfaceId::Dashboard).unwrap();

            assert!(
                layout.regions.iter().any(|r| matches!(
                    r.dashboard,
                    Some(DashboardCommand::Action(DashboardAction::ToggleWristMenu))
                )),
                "missing ToggleWristMenu region when master_enabled={master_enabled}"
            );
            assert!(
                layout.regions.iter().any(|r| matches!(
                    r.dashboard,
                    Some(DashboardCommand::Action(
                        DashboardAction::AdjustWristMenuOpacity { direction: -1, .. }
                    ))
                )),
                "missing AdjustWristMenuOpacity(-1) region when master_enabled={master_enabled}"
            );
            assert!(
                !layout.regions.iter().any(|r| matches!(
                    r.dashboard,
                    Some(DashboardCommand::Action(
                        DashboardAction::AdjustWristMenuOpacity { direction: 1, .. }
                    ))
                )),
                "unexpected enabled AdjustWristMenuOpacity(+1) region at 100% when master_enabled={master_enabled}"
            );
            let bindings = layout
                .regions
                .iter()
                .find(|r| {
                    matches!(
                        r.dashboard,
                        Some(DashboardCommand::Action(DashboardAction::OpenOcrBindings))
                    )
                })
                .expect("missing OpenOcrBindings region");
            let bindings_w = (bindings.bounds[2] - bindings.bounds[0]) * 1440.0;
            let bindings_right = bindings.bounds[2] * 1440.0;
            assert!(
                bindings_w < 360.0 && bindings_right > 1360.0,
                "expected compact right-aligned OpenOcrBindings button, got width={bindings_w}, right={bindings_right}"
            );
            for region in &layout.regions {
                assert!(
                    region.bounds[1] >= 0.0 && region.bounds[3] <= 1.0,
                    "region vertically out of bounds when master_enabled={master_enabled}: {:?}",
                    region.bounds
                );
            }
        }

        let mut mid = base;
        mid.wrist_menu.opacity = "50%".into();
        mid.wrist_menu.can_decrease_opacity = true;
        mid.wrist_menu.can_increase_opacity = true;
        let mid_state = sample_state(SurfaceView::Dashboard {
            dark: false,
            dashboard: Arc::new(mid),
            ui: DashboardUi {
                page: DashboardPage::Display,
                ..Default::default()
            },
        });
        let (mid_layout, _) = engine.render_surface(&mid_state, &mut rt, Instant::now());
        mid_layout.validate(SurfaceId::Dashboard).unwrap();
        for dir in [-1, 1] {
            assert!(
                mid_layout.regions.iter().any(|r| matches!(
                    r.dashboard,
                    Some(DashboardCommand::Action(
                        DashboardAction::AdjustWristMenuOpacity { direction, .. }
                    )) if direction == dir
                )),
                "missing AdjustWristMenuOpacity({dir}) region at 50%"
            );
        }
    }

    #[test]
    fn dashboard_language_recognition_editor_and_merged_osc_unitext_validate() {
        use crate::vr_overlay::dashboard::{
            DashboardAction, DashboardCommand, DashboardPage, DashboardRecognitionOption,
            TargetGroup,
        };

        let mut engine = GpuUiEngine::new();
        let mut rt = SurfaceRuntimeState::default();
        let mut base: DashboardViewModel =
            serde_json::from_str(include_str!("../preview-fixture.json")).expect("valid fixture");

        // 1. Language page shows both Microphone and Speaker recognition buttons.
        let lang_state = sample_state(SurfaceView::Dashboard {
            dark: false,
            dashboard: Arc::new(base.clone()),
            ui: DashboardUi {
                page: DashboardPage::Language,
                ..Default::default()
            },
        });
        let (lang_layout, _) = engine.render_surface(&lang_state, &mut rt, Instant::now());
        lang_layout.validate(SurfaceId::Dashboard).unwrap();
        assert!(lang_layout.regions.iter().any(|r| {
            matches!(
                r.dashboard,
                Some(DashboardCommand::Recognition(TargetGroup::Microphone))
            )
        }));
        assert!(lang_layout.regions.iter().any(|r| {
            matches!(
                r.dashboard,
                Some(DashboardCommand::Recognition(TargetGroup::Speaker))
            )
        }));

        // 2. Recognition editor with 4 selected languages and warning note validates cleanly.
        let mut with_selected = base.clone();
        with_selected.language.microphone_recognition.selected = vec![
            DashboardRecognitionOption {
                value: "zh".into(),
                label: "中文".into(),
                can_prioritize: false,
            },
            DashboardRecognitionOption {
                value: "en".into(),
                label: "English".into(),
                can_prioritize: true,
            },
            DashboardRecognitionOption {
                value: "ja".into(),
                label: "日本語".into(),
                can_prioritize: true,
            },
            DashboardRecognitionOption {
                value: "ko".into(),
                label: "한국어".into(),
                can_prioritize: true,
            },
        ];
        with_selected.language.microphone_recognition.note =
            Some("This service only accepts a single language and will use 中文 first.".into());
        with_selected
            .language
            .microphone_recognition
            .note_is_warning = true;
        let rec_state = sample_state(SurfaceView::Dashboard {
            dark: false,
            dashboard: Arc::new(with_selected),
            ui: DashboardUi {
                page: DashboardPage::Language,
                recognition_editor: Some(TargetGroup::Microphone),
                ..Default::default()
            },
        });
        let (rec_layout, _) = engine.render_surface(&rec_state, &mut rt, Instant::now());
        rec_layout.validate(SurfaceId::Dashboard).unwrap();

        // 3. Merged OSC / UniText page validates cleanly in normal state and with error + conflict banners.
        let osc_normal_state = sample_state(SurfaceView::Dashboard {
            dark: false,
            dashboard: Arc::new(base.clone()),
            ui: DashboardUi {
                page: DashboardPage::Osc,
                ..Default::default()
            },
        });
        let (osc_normal_layout, _) =
            engine.render_surface(&osc_normal_state, &mut rt, Instant::now());
        osc_normal_layout.validate(SurfaceId::Dashboard).unwrap();
        for expected in [
            DashboardAction::ToggleUnitext,
            DashboardAction::ToggleUnitextIncludeMicrophone,
            DashboardAction::ToggleUnitextMuteSync,
            DashboardAction::ToggleUnitextIncludeSpeaker,
            DashboardAction::ToggleUnitextPreserveOriginal,
        ] {
            assert!(
                osc_normal_layout.regions.iter().any(|r| {
                    r.dashboard.as_ref() == Some(&DashboardCommand::Action(expected.clone()))
                }),
                "missing UniText region {expected:?}"
            );
        }

        base.error = Some("Save failed".into());
        base.unitext.port_conflict = true;
        let osc_conflict_state = sample_state(SurfaceView::Dashboard {
            dark: false,
            dashboard: Arc::new(base),
            ui: DashboardUi {
                page: DashboardPage::Osc,
                ..Default::default()
            },
        });
        let (osc_conflict_layout, _) =
            engine.render_surface(&osc_conflict_state, &mut rt, Instant::now());
        osc_conflict_layout.validate(SurfaceId::Dashboard).unwrap();
        assert!(
            !osc_conflict_layout.regions.iter().any(|r| {
                r.dashboard.as_ref()
                    == Some(&DashboardCommand::Action(DashboardAction::ToggleUnitext))
            }),
            "ToggleUnitext should be disabled on port conflict when turned off"
        );
    }

    #[test]
    fn layout_edit_surfaces_validate_cleanly() {
        let mut engine = GpuUiEngine::new();
        let mut rt = SurfaceRuntimeState::default();
        let now = Instant::now();
        let overlay = crate::vr_overlay::surface_protocol::EditSurfaceOverlay {
            title: "Edit".into(),
            scale_label: "1.0x".into(),
            selected: true,
            active_grab: false,
            active_resize: false,
            shared_hint: None,
        };
        let toolbar_state = sample_state(SurfaceView::EditToolbar {
            dark: false,
            toolbar: crate::vr_overlay::surface_protocol::EditToolbarView {
                title: "Layout Edit".into(),
                target_label: "Headset".into(),
                status_label: "Unsaved".into(),
                auto_level: false,
                face_head: false,
                show_headset: true,
                show_wrist: true,
                show_wrist_menu: true,
                dirty: true,
                saving: false,
                error: None,
                label_auto_level: "Level".into(),
                label_face_head: "Face HMD".into(),
                label_headset: "Headset".into(),
                label_wrist: "Wrist".into(),
                label_wrist_menu: "Menu".into(),
                label_reset_selected: "Reset Selected".into(),
                label_reset_all: "Reset All".into(),
                label_cancel: "Cancel".into(),
                label_save: "Save".into(),
            },
        });
        let (toolbar_layout, _) = engine.render_surface(&toolbar_state, &mut rt, now);
        toolbar_layout.validate(SurfaceId::EditToolbar).unwrap();
        for id in 0..=9 {
            assert!(
                toolbar_layout.regions.iter().any(|r| r.id == id),
                "missing EditToolbar region {id}"
            );
        }
        let bounds = |id: u8| {
            toolbar_layout
                .regions
                .iter()
                .find(|r| r.id == id)
                .unwrap()
                .bounds
        };
        assert!((bounds(1)[1] - bounds(2)[1]).abs() < 1e-4);
        assert!(bounds(1)[1] > bounds(0)[3]);
        assert!((bounds(3)[1] - bounds(4)[1]).abs() < 1e-4);
        assert!((bounds(3)[1] - bounds(5)[1]).abs() < 1e-4);
        assert!(bounds(3)[1] > bounds(1)[3]);
        assert!((bounds(6)[1] - bounds(7)[1]).abs() < 1e-4);
        assert!((bounds(6)[1] - bounds(8)[1]).abs() < 1e-4);
        assert!((bounds(6)[1] - bounds(9)[1]).abs() < 1e-4);
        assert!(bounds(6)[1] > bounds(3)[3]);

        let headset_state = sample_state(SurfaceView::Headset {
            visibility: CaptionVisibility::default(),
            max_visible_players: None,
            dark: false,
            messages: Vec::new(),
            notice: None,
            notice_error: false,
            labels: CaptionLabels::default(),
            lines_per_language: 2,
            font_size: 28,
            opacity: 0.9,
            edit_mode: Some(overlay.clone()),
        });
        let (headset_layout, _) = engine.render_surface(&headset_state, &mut rt, now);
        headset_layout.validate(SurfaceId::Headset).unwrap();
        assert_eq!(headset_layout.regions.len(), 1);
        assert_eq!(headset_layout.regions[0].id, 1);
        let [hl, ht, hr, hb] = headset_layout.regions[0].bounds;
        assert!(headset_layout.pointer_contains([(hl + hr) * 0.5, (ht + hb) * 0.5]));

        let dialogue_state = sample_state(SurfaceView::Dialogue {
            visibility: CaptionVisibility::default(),
            max_visible_players: None,
            max_entries: 12,
            controls: ControlSnapshot::default(),
            messages: Vec::new(),
            notice: None,
            notice_error: false,
            labels: CaptionLabels::default(),
            mode: Mode::Wrist,
            follow_view: true,
            busy: false,
            error: None,
            font_size: 26,
            opacity: 0.94,
            edit_mode: Some(overlay.clone()),
        });
        let (dialogue_layout, _) = engine.render_surface(&dialogue_state, &mut rt, now);
        dialogue_layout.validate(SurfaceId::Dialogue).unwrap();
        assert_eq!(dialogue_layout.regions.len(), 1);
        assert_eq!(dialogue_layout.regions[0].id, 1);
        let [dl, dt, dr, db] = dialogue_layout.regions[0].bounds;
        assert!(dialogue_layout.pointer_contains([(dl + dr) * 0.5, (dt + db) * 0.5]));

        let menu_state = sample_state(SurfaceView::Menu {
            players_open: false,
            players_title: String::new(),
            items: vrcs_core::DEFAULT_WRIST_MENU_ITEMS.to_vec(),
            controls: ControlSnapshot::default(),
            hold_progress: None,
            edit_mode: Some(overlay),
        });
        let (menu_layout, _) = engine.render_surface(&menu_state, &mut rt, now);
        menu_layout.validate(SurfaceId::Menu).unwrap();
        assert_eq!(menu_layout.regions.len(), 1);
        assert_eq!(menu_layout.regions[0].id, 60);
        let [ml, mt, mr, mb] = menu_layout.regions[0].bounds;
        assert!(menu_layout.pointer_contains([(ml + mr) * 0.5, (mt + mb) * 0.5]));
    }

    #[test]
    fn custom_wrist_menu_items_validate_for_single_and_full_eight_items() {
        let mut engine = GpuUiEngine::new();
        let mut rt = SurfaceRuntimeState::default();
        let now = Instant::now();

        let mut controls = ControlSnapshot::default();
        for item in &mut controls.items {
            item.available = true;
        }
        controls
            .labels
            .insert("settings_available".into(), "1".into());

        let single_state = sample_state(SurfaceView::Menu {
            players_open: false,
            players_title: String::new(),
            items: vec![vrcs_core::WristMenuItemId::Capture],
            controls: controls.clone(),
            hold_progress: None,
            edit_mode: None,
        });
        let (menu_w, _) = SurfaceId::Menu.size();
        let menu_w = menu_w as f32;
        let (single_layout, _) = engine.render_surface(&single_state, &mut rt, now);
        single_layout.validate(SurfaceId::Menu).unwrap();
        assert_eq!(single_layout.regions.len(), 1);
        assert_eq!(single_layout.regions[0].id, 3);
        let [s_l, _, s_r, _] = single_layout.menu_bounds.unwrap();
        let single_w = (s_r - s_l) * menu_w;
        let single_btn_w =
            (single_layout.regions[0].bounds[2] - single_layout.regions[0].bounds[0]) * menu_w;
        assert!((single_btn_w - 160.0).abs() < 0.5);

        let eight_state = sample_state(SurfaceView::Menu {
            players_open: false,
            players_title: String::new(),
            items: vrcs_core::DEFAULT_WRIST_MENU_ITEMS.to_vec(),
            controls: controls.clone(),
            hold_progress: None,
            edit_mode: None,
        });
        let (eight_layout, _) = engine.render_surface(&eight_state, &mut rt, now);
        eight_layout.validate(SurfaceId::Menu).unwrap();
        assert_eq!(eight_layout.regions.len(), 8);
        let [e_l, _, e_r, _] = eight_layout.menu_bounds.unwrap();
        let eight_w = (e_r - e_l) * menu_w;
        let eight_btn_w =
            (eight_layout.regions[0].bounds[2] - eight_layout.regions[0].bounds[0]) * menu_w;
        assert!(eight_w > single_w);
        assert!((eight_btn_w - 160.0).abs() < 0.5);

        let ten_state = sample_state(SurfaceView::Menu {
            players_open: false,
            players_title: String::new(),
            items: vec![
                vrcs_core::WristMenuItemId::Wrist,
                vrcs_core::WristMenuItemId::Headset,
                vrcs_core::WristMenuItemId::Osc,
                vrcs_core::WristMenuItemId::Capture,
                vrcs_core::WristMenuItemId::Unitext,
                vrcs_core::WristMenuItemId::OscMuteSync,
                vrcs_core::WristMenuItemId::Translation,
                vrcs_core::WristMenuItemId::Ocr,
                vrcs_core::WristMenuItemId::Vision,
                vrcs_core::WristMenuItemId::LayoutEdit,
            ],
            controls,
            hold_progress: None,
            edit_mode: None,
        });
        let (ten_layout, _) = engine.render_surface(&ten_state, &mut rt, now);
        ten_layout.validate(SurfaceId::Menu).unwrap();
        assert_eq!(ten_layout.regions.len(), 10);
        let [t_l, _, t_r, _] = ten_layout.menu_bounds.unwrap();
        let ten_w = (t_r - t_l) * menu_w;
        let ten_btn_w =
            (ten_layout.regions[0].bounds[2] - ten_layout.regions[0].bounds[0]) * menu_w;
        assert!(ten_w > eight_w);
        assert!((ten_btn_w - 160.0).abs() < 0.5);
    }

    #[cfg(windows)]
    #[test]
    fn vision_draft_renders_pure_text_single_line_capsule() {
        use super::draw::InstanceKind;
        use super::theme::Theme;

        let mut engine = GpuUiEngine::new();
        let mut rt = SurfaceRuntimeState::default();
        let now = Instant::now();
        let theme = Theme::of(false);

        let placeholder_state = sample_state(SurfaceView::VisionDraft {
            dark: false,
            text: "   \n  ".into(),
            placeholder: "Listening · release to send".into(),
            font_size: 28,
            opacity: 0.92,
        });
        let (ph_layout, ph_draw) = engine.render_surface(&placeholder_state, &mut rt, now);
        ph_layout.validate(SurfaceId::Headset).unwrap();
        assert!(ph_layout.regions.is_empty());
        assert!(ph_layout.panels.is_empty());
        let ph_rects: Vec<_> = ph_draw
            .instances
            .iter()
            .filter(|i| i.kind == InstanceKind::Rect as u32)
            .collect();
        assert_eq!(ph_rects.len(), 1);
        assert_eq!(ph_rects[0].radii, [999.0; 4]);
        assert_eq!(ph_rects[0].border_color, theme.border.premultiplied());
        let ph_glyphs: Vec<_> = ph_draw
            .instances
            .iter()
            .filter(|i| i.kind == InstanceKind::MaskR8 as u32)
            .collect();
        assert!(!ph_glyphs.is_empty());
        assert!(
            ph_glyphs
                .iter()
                .all(|g| g.color == theme.text_secondary.premultiplied())
        );

        let short_state = sample_state(SurfaceView::VisionDraft {
            dark: false,
            text: "What is this?".into(),
            placeholder: "Listening · release to send".into(),
            font_size: 28,
            opacity: 0.92,
        });
        let (short_layout, short_draw) = engine.render_surface(&short_state, &mut rt, now);
        short_layout.validate(SurfaceId::Headset).unwrap();
        let short_rect = short_draw
            .instances
            .iter()
            .find(|i| i.kind == InstanceKind::Rect as u32)
            .expect("capsule rect");
        assert_eq!(short_rect.radii, [999.0; 4]);
        let short_glyphs: Vec<_> = short_draw
            .instances
            .iter()
            .filter(|i| i.kind == InstanceKind::MaskR8 as u32)
            .collect();
        assert!(!short_glyphs.is_empty());
        assert!(
            short_glyphs
                .iter()
                .all(|g| g.color == theme.text.premultiplied())
        );

        let headset_state = sample_state(SurfaceView::Headset {
            visibility: CaptionVisibility::default(),
            max_visible_players: None,
            dark: false,
            messages: vec![WristMessage {
                speaker: None,
                text: "What is this?".into(),
                side: MessageSide::Left,
                original: None,
                lines: Vec::new(),
            }],
            notice: None,
            notice_error: false,
            labels: CaptionLabels::default(),
            lines_per_language: 2,
            font_size: 28,
            opacity: 0.92,
            edit_mode: None,
        });
        let (_, headset_draw) = engine.render_surface(&headset_state, &mut rt, now);
        let headset_rect = headset_draw
            .instances
            .iter()
            .find(|i| i.kind == InstanceKind::Rect as u32)
            .expect("headset rect");
        assert!(short_rect.rect[3] < headset_rect.rect[3]);

        let long_state = sample_state(SurfaceView::VisionDraft {
            dark: false,
            text: "line1\nline2 ".repeat(40),
            placeholder: "Listening · release to send".into(),
            font_size: 28,
            opacity: 0.92,
        });
        let (long_layout, long_draw) = engine.render_surface(&long_state, &mut rt, now);
        long_layout.validate(SurfaceId::Headset).unwrap();
        let long_rect = long_draw
            .instances
            .iter()
            .find(|i| i.kind == InstanceKind::Rect as u32)
            .expect("long capsule rect");
        assert_eq!(long_rect.radii, [999.0; 4]);
        assert!((long_rect.rect[3] - short_rect.rect[3]).abs() < 0.5);
        assert!(long_rect.rect[2] > short_rect.rect[2]);
        assert!(long_rect.rect[2] <= SurfaceId::Headset.size().0 as f32 - 32.0 + 0.5);
    }

    #[cfg(windows)]
    #[test]
    fn vision_reader_toolbar_omits_question_button() {
        use crate::vr_overlay::ocr_wrist::{View as ReaderView, ViewMode};
        use crate::vr_overlay::wrist_labels::WristLabels;

        let mut engine = GpuUiEngine::new();
        let mut rt = SurfaceRuntimeState::default();
        let now = Instant::now();
        let state = sample_state(SurfaceView::Reader {
            dark: false,
            labels: WristLabels::default(),
            reader: ReaderView {
                mode: ViewMode::Vision,
                source: "What does this menu say?".into(),
                translation: "It opens the audio settings.".into(),
                translation_label: "answer".into(),
                target_language: None,
                title: "visionTitle".into(),
                status: "complete".into(),
                detail: String::new(),
                block_index: 0,
                block_count: 0,
                page: 0,
                pinned: false,
                world_anchored: false,
                follow_view: false,
                source_only: false,
                language_count: 0,
                hovered: None,
            },
            font_size: 26,
            opacity: 0.94,
        });
        let (layout, _) = engine.render_surface(&state, &mut rt, now);
        layout.validate(SurfaceId::Reader).unwrap();
        let ids: Vec<u8> = layout.regions.iter().map(|r| r.id).collect();
        assert_eq!(ids, vec![8, 9, 6, 7]);

        let mut world_state = state;
        if let SurfaceView::Reader { reader, .. } = &mut world_state.view {
            reader.world_anchored = true;
        }
        let (world_layout, _) = engine.render_surface(&world_state, &mut rt, now);
        world_layout.validate(SurfaceId::Reader).unwrap();
        let world_ids: Vec<u8> = world_layout.regions.iter().map(|r| r.id).collect();
        assert_eq!(world_ids, vec![8, 9, 10, 6, 7]);
    }

    #[cfg(windows)]
    #[test]
    fn reader_bottom_capsule_floats_over_viewport_for_vision_and_ocr() {
        use super::draw::InstanceKind;
        use crate::vr_overlay::ocr_wrist::{View as ReaderView, ViewMode};
        use crate::vr_overlay::wrist_labels::WristLabels;

        let mut engine = GpuUiEngine::new();
        let now = Instant::now();
        let long_text = (0..30)
            .map(|i| format!("Line {i}: Detailed answer paragraph for floating capsule test."))
            .collect::<Vec<_>>()
            .join("\n\n");

        let make_state = |mode: ViewMode, status: &str, world_anchored: bool| {
            sample_state(SurfaceView::Reader {
                dark: false,
                labels: WristLabels::default(),
                reader: ReaderView {
                    mode,
                    source: "What does this say?".into(),
                    translation: long_text.clone(),
                    translation_label: "answer".into(),
                    target_language: None,
                    title: if mode == ViewMode::Vision {
                        "visionTitle"
                    } else {
                        "ocrTitle"
                    }
                    .into(),
                    status: status.into(),
                    detail: String::new(),
                    block_index: 0,
                    block_count: 2,
                    page: 0,
                    pinned: false,
                    world_anchored,
                    follow_view: false,
                    source_only: false,
                    language_count: 2,
                    hovered: None,
                },
                font_size: 26,
                opacity: 0.94,
            })
        };

        for (mode, status) in [(ViewMode::Vision, "complete"), (ViewMode::Ocr, "complete")] {
            let mut rt = SurfaceRuntimeState::default();
            let (layout, draw) =
                engine.render_surface(&make_state(mode, status, false), &mut rt, now);
            layout.validate(SurfaceId::Reader).unwrap();
            assert!(
                rt.client_height > 750.0,
                "expected {:?} viewport ({}) to extend behind floating capsule",
                mode,
                rt.client_height
            );

            let (card_idx, card) = draw
                .instances
                .iter()
                .enumerate()
                .rfind(|(_, i)| i.kind == InstanceKind::Rect as u32 && i.radii == [24.0; 4])
                .expect("content card rect");
            let (capsule_idx, capsule) = draw
                .instances
                .iter()
                .enumerate()
                .find(|(_, i)| i.kind == InstanceKind::Rect as u32 && i.radii == [999.0; 4])
                .expect("bottom capsule rect");

            assert!(capsule_idx > card_idx);
            assert!(((capsule.rect[0] + capsule.rect[2] * 0.5) - 512.0).abs() < 1.0);
            assert!(capsule.rect[1] < card.clip_rect[3]);
            assert!(capsule.rect[1] + capsule.rect[3] < card.clip_rect[3]);
        }

        let mut ocr_rt = SurfaceRuntimeState::default();
        let (ocr_wrist_layout, _) = engine.render_surface(
            &make_state(ViewMode::Ocr, "complete", false),
            &mut ocr_rt,
            now,
        );
        let ocr_ids: Vec<u8> = ocr_wrist_layout.regions.iter().map(|r| r.id).collect();
        assert_eq!(ocr_ids, vec![8, 1, 4, 9, 6, 7]);

        let (ocr_world_layout, _) = engine.render_surface(
            &make_state(ViewMode::Ocr, "complete", true),
            &mut ocr_rt,
            now,
        );
        let ocr_world_ids: Vec<u8> = ocr_world_layout.regions.iter().map(|r| r.id).collect();
        assert_eq!(ocr_world_ids, vec![8, 1, 4, 9, 10, 6, 7]);
    }

    #[test]
    fn player_audio_footer_uses_top_divider_without_outer_border() {
        use super::draw::InstanceKind;
        use super::theme::Theme;

        let mut engine = GpuUiEngine::new();
        let mut rt = SurfaceRuntimeState::default();
        let now = Instant::now();
        let theme = Theme::of(false);
        let state = sample_state(SurfaceView::PlayerAudio {
            dark: false,
            notice: Prompt {
                request_id: 1,
                title: "Audio consent".into(),
                intro: "Intro paragraph.".into(),
                sections: vec![Section {
                    title: "Section 1".into(),
                    paragraphs: vec!["Paragraph 1.".into()],
                }],
                remaining_seconds: 0,
                reading_status: "Ready".into(),
                confirm: "Confirm".into(),
                cancel: "Cancel".into(),
                previous: "Prev".into(),
                next: "Next".into(),
                scroll_hint: "Scroll".into(),
            },
        });
        let (layout, draw) = engine.render_surface(&state, &mut rt, now);
        layout.validate(SurfaceId::PlayerAudio).unwrap();

        let rects: Vec<_> = draw
            .instances
            .iter()
            .filter(|i| i.kind == InstanceKind::Rect as u32)
            .collect();
        assert!(
            rects.iter().any(|i| {
                (i.rect[3] - 2.0).abs() < 0.5
                    && i.border_width == 0.0
                    && i.color == theme.border.premultiplied()
                    && i.rect[2] > 500.0
            }),
            "expected a full-width 2px top divider above footer"
        );
        for rect in rects.iter().filter(|i| i.border_width > 0.0) {
            assert!(
                rect.radii == [28.0; 4] || rect.radii == [16.0; 4],
                "unexpected bordered rect radii {:?} at {:?}",
                rect.radii,
                rect.rect
            );
        }
    }

    #[test]
    fn headset_and_dialogue_render_ruby_captions_within_surface_bounds() {
        use super::draw::InstanceKind;
        use crate::vr_overlay::presentation::{CaptionLine, CaptionLineKind};
        use vrcs_core::RubyRun;

        let mut engine = GpuUiEngine::new();
        let mut rt = SurfaceRuntimeState::default();
        let now = Instant::now();
        let ruby_line = CaptionLine {
            kind: CaptionLineKind::Original,
            text: "東京で食べ物を申し込む。".into(),
            language: Some("ja".into()),
            preset_ruby: vec![
                RubyRun::Ruby {
                    b: "東京".into(),
                    r: "とうきょう".into(),
                },
                RubyRun::Plain { t: "で".into() },
                RubyRun::Ruby {
                    b: "食".into(),
                    r: "た".into(),
                },
                RubyRun::Plain { t: "べ".into() },
                RubyRun::Ruby {
                    b: "物".into(),
                    r: "もの".into(),
                },
                RubyRun::Plain { t: "を".into() },
                RubyRun::Ruby {
                    b: "申".into(),
                    r: "もう".into(),
                },
                RubyRun::Plain { t: "し".into() },
                RubyRun::Ruby {
                    b: "込".into(),
                    r: "こ".into(),
                },
                RubyRun::Plain { t: "む。".into() },
            ],
        };
        let tr_line = CaptionLine {
            kind: CaptionLineKind::Translation,
            text: "在东京预订食物。".into(),
            language: Some("zh-CN".into()),
            preset_ruby: Vec::new(),
        };
        let msg = WristMessage {
            speaker: Some("Alice".into()),
            text: "東京で食べ物を申し込む。\n在东京预订食物。".into(),
            side: MessageSide::Left,
            original: None,
            lines: vec![ruby_line, tr_line],
        };

        let headset_state = sample_state(SurfaceView::Headset {
            visibility: CaptionVisibility::default(),
            max_visible_players: None,
            dark: true,
            messages: vec![msg.clone()],
            notice: None,
            notice_error: false,
            labels: CaptionLabels::default(),
            lines_per_language: 2,
            font_size: 32,
            opacity: 0.92,
            edit_mode: None,
        });
        let (h_layout, h_draw) = engine.render_surface(&headset_state, &mut rt, now);
        h_layout.validate(SurfaceId::Headset).unwrap();
        let mask_r8 = InstanceKind::MaskR8 as u32;
        let h_glyphs: Vec<_> = h_draw
            .instances
            .iter()
            .filter(|i| i.kind == mask_r8)
            .collect();
        assert!(h_glyphs.len() >= 16);
        for inst in &h_glyphs {
            assert!(
                inst.rect[0] >= 0.0
                    && inst.rect[1] >= 0.0
                    && inst.rect[0] + inst.rect[2] <= h_draw.width as f32
                    && inst.rect[1] + inst.rect[3] <= h_draw.height as f32,
                "headset ruby glyph out of bounds: {:?}",
                inst.rect
            );
        }

        let dialogue_state = sample_state(SurfaceView::Dialogue {
            visibility: CaptionVisibility::default(),
            max_visible_players: None,
            max_entries: 10,
            controls: ControlSnapshot::default(),
            messages: vec![msg],
            notice: None,
            notice_error: false,
            labels: CaptionLabels::default(),
            mode: Mode::Wrist,
            follow_view: false,
            busy: false,
            error: None,
            font_size: 26,
            opacity: 0.94,
            edit_mode: None,
        });
        let (d_layout, d_draw) = engine.render_surface(&dialogue_state, &mut rt, now);
        d_layout.validate(SurfaceId::Dialogue).unwrap();
        assert!(
            d_draw
                .instances
                .iter()
                .filter(|i| i.kind == mask_r8)
                .count()
                >= 16,
            "dialogue should emit ruby and base glyphs"
        );
    }
}
