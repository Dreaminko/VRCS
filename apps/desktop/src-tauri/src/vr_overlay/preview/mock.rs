//! Development-only mock fixtures, synthetic poses, and state reducers for VR preview.
//! Strictly gated behind `cfg(all(windows, debug_assertions, feature = "vr-preview"))`.

use std::sync::Arc;

use vrcs_core::VrOverlayConfig;
use vrcs_core::ocr::{BlockTranslation, TextBlock, TranslatedBlock};

use super::{Input, Scene};
use crate::vr_overlay::control_protocol::ControlSnapshot;
use crate::vr_overlay::dashboard::{
    CaptionVisibility, DashboardAction, DashboardChoice, DashboardOption,
    DashboardRecognitionChoice, DashboardRecognitionOption, DashboardUi, DashboardViewModel,
    DisplayKind, PositionField, TargetGroup,
};
use crate::vr_overlay::layout_edit::{EditTarget, LayoutEditSession};
use crate::vr_overlay::ocr_plane::{OcrScene, OcrSceneBlock};
use crate::vr_overlay::ocr_progress::{ProgressTask, ProgressView, Stage};
use crate::vr_overlay::ocr_status::OcrState;
use crate::vr_overlay::ocr_wrist::{Reader, View, ViewMode};
use crate::vr_overlay::placement::{Mode, Placement, Pose};
use crate::vr_overlay::player_audio_ui;
use crate::vr_overlay::player_display;
use crate::vr_overlay::presentation::{CaptionLine, CaptionLineKind, MessageSide, WristMessage};
use crate::vr_overlay::surface_protocol::SurfaceView;
use crate::vr_overlay::transform;

pub(super) fn load_fixture_view() -> DashboardViewModel {
    serde_json::from_str(include_str!("../preview-fixture.json")).expect("valid preview fixture")
}

pub(super) fn default_controls(live: bool, view: &DashboardViewModel) -> ControlSnapshot {
    let mut controls = ControlSnapshot {
        owner_epoch: 1,
        revision: 1,
        ..Default::default()
    };
    for (item, label) in controls.items.iter_mut().zip([
        "Dialogue",
        "Subtitles",
        "OSC",
        "Transcribe",
        "Frame gesture",
        "Network capture",
        "UniText",
        "Mute sync",
        "Translation",
        "OCR",
        "Vision",
    ]) {
        item.available = !live;
        item.label = label.into();
    }
    controls.labels = [
        ("emptyDialogue", "No recent dialogue"),
        (
            "dragHint",
            "Point at the handle and hold grip to drag; move stick up/down to adjust distance",
        ),
        ("anchorWrist", "Attach to wrist"),
        ("anchorWorld", "Anchor in space"),
        ("followView", "Follow view"),
        ("controlBusy", "Working"),
        ("waitingContent", "Enabled, waiting for content"),
        ("settings", "Settings"),
        ("layoutEdit", "Layout edit"),
    ]
    .into_iter()
    .map(|(k, v)| (k.into(), v.into()))
    .collect();
    controls.items[4].requested = view.ocr.gesture;
    controls.items[4].effective = view.ocr.gesture;
    controls.items[4].hidden = !view.ocr_available && !view.vision_available;
    controls.items[5].hidden = !view.network_capture.visible;
    controls.items[6].requested = view.unitext.enabled;
    controls.items[6].effective = view.unitext.enabled;
    controls.items[7].requested = view.osc.mute_sync;
    controls.items[7].effective = view.osc.mute_sync;
    let auto_tl = view.language.mode.value != "source_only";
    controls.items[8].requested = auto_tl;
    controls.items[8].effective = auto_tl;
    controls.items[9].requested = view.ocr.enabled;
    controls.items[9].effective = view.ocr.enabled;
    controls.items[9].hidden = !view.ocr_available;
    controls.items[10].requested = view.vision.enabled;
    controls.items[10].effective = view.vision.enabled;
    controls.items[10].hidden = !view.vision_available;
    controls
}

pub(super) fn default_edit_config() -> VrOverlayConfig {
    let mut edit_config = VrOverlayConfig {
        enabled: true,
        ..Default::default()
    };
    edit_config.headset.width_m = 1.20;
    edit_config.wrist.width_m = 0.32;
    edit_config.wrist_menu.enabled = true;
    edit_config.wrist_menu.width_m = 0.28;
    edit_config.wrist_menu.items = vrcs_core::DEFAULT_WRIST_MENU_ITEMS.to_vec();
    edit_config.wrist_menu.opacity = 1.0;
    edit_config
}

pub(super) fn default_vision_view() -> View {
    View {
        mode: ViewMode::Vision,
        source: "What does this panel show?".into(),
        translation: String::new(),
        translation_label: "answer".into(),
        target_language: None,
        title: "visionTitle".into(),
        status: "complete".into(),
        detail: String::new(),
        block_index: 0,
        block_count: 1,
        page: 0,
        pinned: false,
        world_anchored: true,
        follow_view: false,
        source_only: false,
        language_count: 1,
        hovered: None,
    }
}

pub(super) fn head_pose() -> Pose {
    transform::matrix(0., 0., 0., [0., 1.6, 0.])
}

pub(super) fn wrist_pose() -> Pose {
    transform::matrix(0., 0., 0., [0., 1.2, -0.6])
}

pub(super) fn synthetic_controller(input: Input) -> Pose {
    let [u, v] = input.point.unwrap_or([0.5, 0.5]);
    transform::matrix(
        input.rotation[0].clamp(-180., 180.),
        input.rotation[1].clamp(-180., 180.),
        input.rotation[2].clamp(-180., 180.),
        [
            (u - 0.5) * 2.,
            1.6 + (0.5 - v) * 2.,
            -input.depth.clamp(0.2, 3.),
        ],
    )
}

pub(super) fn synthetic_edit_ray(
    panel_world: Pose,
    point: [f32; 2],
    width_m: f32,
    aspect: f32,
) -> Pose {
    let height_m = width_m / aspect.max(0.1);
    let x = (point[0] - 0.5) * width_m;
    let y = (0.5 - point[1]) * height_m;
    transform::compose(panel_world, transform::matrix(0.0, 0.0, 0.0, [x, y, 1.0]))
}

pub(super) struct FixtureViewContext<'a> {
    pub(super) panel: u32,
    pub(super) scene: Scene,
    pub(super) advance: usize,
    pub(super) controls: &'a ControlSnapshot,
    pub(super) view: &'a DashboardViewModel,
    pub(super) dashboard_ui: &'a DashboardUi,
    pub(super) placement: &'a Placement,
    pub(super) layout_edit: &'a LayoutEditSession,
    pub(super) edit_config: &'a VrOverlayConfig,
    pub(super) reader: &'a Reader,
    pub(super) reader_world_anchored: bool,
    pub(super) reader_follow_view: bool,
    pub(super) vision: &'a View,
    pub(super) source: &'a str,
    pub(super) translation: &'a str,
    pub(super) has_ruby_service: bool,
}

pub(super) fn build_fixture_panel_view(ctx: FixtureViewContext<'_>) -> Option<SurfaceView> {
    Some(match ctx.panel {
        1 => SurfaceView::Dashboard {
            dark: ctx.controls.dark,
            dashboard: Arc::new(ctx.view.clone()),
            ui: ctx.dashboard_ui.clone(),
        },
        2 => {
            let messages = if matches!(ctx.scene, Scene::Empty | Scene::Expired) {
                Vec::new()
            } else {
                let src_text = ctx
                    .source
                    .repeat(if ctx.scene == Scene::Long { 8 } else { 1 });
                let lines = if ctx.view.wrist.ruby_enabled {
                    vec![sample_ruby_caption_line()]
                } else {
                    Vec::new()
                };
                vec![
                    WristMessage {
                        original: None,
                        speaker: None,
                        text: if ctx.view.wrist.ruby_enabled && !ctx.has_ruby_service {
                            "東京で食べ物を申し込む。".into()
                        } else {
                            src_text
                        },
                        side: MessageSide::Left,
                        lines,
                    },
                    WristMessage {
                        original: None,
                        speaker: None,
                        text: ctx.translation.to_owned(),
                        side: MessageSide::Right,
                        lines: Vec::new(),
                    },
                ]
            };
            SurfaceView::Dialogue {
                visibility: CaptionVisibility::default(),
                max_visible_players: None,
                max_entries: 10,
                controls: ctx.controls.clone(),
                messages,
                notice: None,
                notice_error: false,
                labels: Default::default(),
                mode: ctx.placement.display_mode(),
                follow_view: ctx.placement.follow_view(),
                busy: ctx.placement.busy(),
                error: ctx.placement.error_cloned(),
                font_size: 28,
                opacity: 0.94,
                edit_mode: ctx
                    .layout_edit
                    .surface_overlay(EditTarget::Wrist, &ctx.view.labels),
            }
        }
        3 => SurfaceView::Headset {
            visibility: CaptionVisibility::default(),
            max_visible_players: None,
            dark: ctx.controls.dark,
            messages: if matches!(ctx.scene, Scene::Empty | Scene::Expired) {
                Vec::new()
            } else {
                vec![WristMessage {
                    original: None,
                    speaker: Some("Alex".into()),
                    side: MessageSide::Left,
                    lines: if ctx.view.headset.ruby_enabled {
                        vec![
                            sample_ruby_caption_line(),
                            CaptionLine {
                                kind: CaptionLineKind::Translation,
                                text: ctx.translation.to_owned(),
                                language: Some("en".into()),
                                preset_ruby: Vec::new(),
                            },
                        ]
                    } else {
                        Vec::new()
                    },
                    text: if matches!(ctx.scene, Scene::Empty | Scene::Expired) {
                        String::new()
                    } else if ctx.scene == Scene::Partial {
                        format!("{} …", ctx.source)
                    } else if ctx.scene == Scene::Long {
                        format!("{}\n{}", ctx.source.repeat(20), ctx.translation.repeat(20))
                    } else {
                        format!("{}\n{}", ctx.source, ctx.translation)
                    },
                }]
            },
            notice: None,
            notice_error: false,
            labels: Default::default(),
            lines_per_language: 2,
            font_size: 38,
            opacity: 0.65,
            edit_mode: ctx
                .layout_edit
                .surface_overlay(EditTarget::Headset, &ctx.view.labels),
        },
        4 | 5 | 9 => {
            let mut reader = if ctx.panel == 4 {
                let mut view = ctx.reader.view_with_labels(
                    OcrState::Visible,
                    false,
                    false,
                    &ctx.view.labels.wrist_reader,
                );
                view.world_anchored = ctx.reader_world_anchored;
                view.follow_view = ctx.reader_world_anchored && ctx.reader_follow_view;
                view
            } else {
                ctx.vision.clone()
            };
            if ctx.panel == 9 {
                reader.status =
                    ["listening", "finalizing", "requesting", "complete"][ctx.advance % 4].into();
            }
            reader.hovered = None;
            SurfaceView::Reader {
                dark: ctx.controls.dark,
                labels: ctx.view.labels.wrist_reader.clone(),
                reader,
                font_size: 28,
                opacity: 0.94,
            }
        }
        6 => SurfaceView::OcrSelection {
            dark: ctx.controls.dark,
        },
        7 => SurfaceView::OcrResult {
            dark: ctx.controls.dark,
            scene: sample_scene(ctx.scene).into(),
        },
        8 => {
            let step = ctx.advance % 4;
            let failed = matches!(ctx.scene, Scene::Error | Scene::Timeout);
            SurfaceView::OcrProgress {
                dark: ctx.controls.dark,
                progress: (!matches!(ctx.scene, Scene::Empty | Scene::Expired)).then(|| {
                    ProgressView {
                        task: ProgressTask::Ocr,
                        scan_id: 1,
                        status: if ctx.scene == Scene::Timeout {
                            "Timed out"
                        } else {
                            "Synthetic OCR"
                        }
                        .into(),
                        detail: if failed {
                            "Recognition failed"
                        } else {
                            "Advance to inspect recognition and translation stages"
                        }
                        .into(),
                        elapsed_seconds: ctx.advance as u64,
                        stages: std::array::from_fn(|i| {
                            if i < step {
                                Stage::Complete
                            } else if i == step {
                                if failed { Stage::Failed } else { Stage::Active }
                            } else {
                                Stage::Pending
                            }
                        }),
                        stage_labels: [
                            "Capture".into(),
                            "Recognize".into(),
                            "Translate".into(),
                            "Display".into(),
                        ],
                        translation_fraction: Some((ctx.advance.min(3), 3)),
                    }
                }),
            }
        }
        10 => SurfaceView::DashboardThumbnail {
            dark: ctx.controls.dark,
        },
        11 => SurfaceView::OcrProgress {
            dark: ctx.controls.dark,
            progress: sample_key_progress(ctx.scene, ctx.advance),
        },
        12 => {
            let placeholder = if ctx.scene == Scene::Expired {
                String::new()
            } else {
                ctx.view.labels.wrist_reader.text("listening").to_owned()
            };
            let text = match ctx.scene {
                Scene::Empty | Scene::Expired => String::new(),
                Scene::Long => format!(
                    "{} {}",
                    ctx.source.replace('\n', " ").repeat(10),
                    ctx.translation.replace('\n', " ").repeat(10)
                ),
                Scene::Partial => {
                    let extra = " show when streaming".repeat(ctx.advance % 4);
                    format!("What does this panel{extra}")
                }
                _ => {
                    if ctx.advance > 0 {
                        format!("{} ({})", ctx.source, ctx.advance)
                    } else {
                        ctx.source.to_owned()
                    }
                }
            };
            SurfaceView::VisionDraft {
                dark: ctx.controls.dark,
                text,
                placeholder,
                font_size: 38,
                opacity: 0.92,
            }
        }
        13 => {
            let mut toolbar = ctx
                .layout_edit
                .toolbar_view(&ctx.view.labels)
                .unwrap_or_else(|| {
                    let mut fallback = LayoutEditSession::default();
                    fallback.enter(ctx.edit_config, false, Some(head_pose()));
                    fallback
                        .toolbar_view(&ctx.view.labels)
                        .expect("active fallback toolbar")
                });
            if ctx.scene == Scene::Busy {
                toolbar.saving = true;
                toolbar.status_label = ctx.view.labels.saving.clone();
            }
            if ctx.scene == Scene::Error && toolbar.error.is_none() {
                toolbar.error = Some("Synthetic layout save failed".into());
            }
            SurfaceView::EditToolbar {
                dark: ctx.controls.dark,
                toolbar,
            }
        }
        14 => SurfaceView::PlayerAudio {
            dark: ctx.controls.dark,
            notice: sample_player_audio_prompt(ctx.scene, ctx.advance),
        },
        _ => return None,
    })
}

pub(super) fn sync_mock_dashboard_from_controls(
    view: &mut DashboardViewModel,
    controls: &ControlSnapshot,
    placement: &Placement,
) {
    view.wrist.enabled = controls.items[0].requested;
    view.headset.enabled = controls.items[1].requested;
    view.osc.enabled = controls.items[2].requested;
    view.capture.running = controls.items[3].requested;
    view.ocr.gesture = controls.items[4].requested;
    view.network_capture.running = controls.items[5].requested;
    view.unitext.enabled = controls.items[6].requested;
    view.osc.mute_sync = controls.items[7].requested;
    let auto_tl = controls.items[8].requested;
    if auto_tl && view.language.mode.value == "source_only" {
        view.language.mode.value = "bilingual".into();
    } else if !auto_tl && view.language.mode.value != "source_only" {
        view.language.mode.value = "source_only".into();
    }
    view.ocr.enabled = controls.items[9].requested;
    view.vision.enabled = controls.items[10].requested;
    view.wrist.anchor_mode = match placement.mode() {
        Mode::Wrist => "wrist",
        Mode::World => "world",
    }
    .into();
    view.wrist.follow_view = placement.follow_view();
}

pub(super) fn sample_player_audio_prompt(scene: Scene, advance: usize) -> player_audio_ui::Prompt {
    let remaining_seconds = if scene == Scene::Busy {
        5u32.saturating_sub(advance as u32)
    } else {
        0
    };
    let section_count = if scene == Scene::Long { 6 } else { 2 };
    let sections = (0..section_count)
        .map(|i| player_audio_ui::Section {
            title: format!("Section {}: Audio processing scope", i + 1),
            paragraphs: vec![
                "Only explicitly selected player audio tracks are transcribed and translated."
                    .into(),
                if scene == Scene::Long {
                    "You can pause, hide, or disable individual players at any time from the wrist menu or desktop app."
                        .into()
                } else {
                    "Audio data is processed strictly according to your active ASR provider."
                        .into()
                },
            ],
        })
        .collect();
    player_audio_ui::Prompt {
        request_id: 1,
        title: "Player audio consent".into(),
        intro: "Review how per-player VRChat audio capture works before enabling it.".into(),
        sections,
        remaining_seconds,
        reading_status: if remaining_seconds > 0 {
            format!("Please read ({remaining_seconds}s)")
        } else {
            "Ready".into()
        },
        confirm: "Confirm".into(),
        cancel: "Cancel".into(),
        previous: "Previous".into(),
        next: "Next".into(),
        scroll_hint: "Scroll to read".into(),
    }
}

pub(super) fn sample_answer(long: bool) -> String {
    let answer = "## VR overlay\n\nThe panel keeps recent **transcriptions** and translations visible.\n\n- Trigger: activate a button\n- Grip: move the dialogue panel\n\n| Mode | Anchor |\n| --- | --- |\n| Wrist | Controller |\n| World | Tracking space |\n\n```rust\nlet overlay = \"VRCS\";\n```\n\n> Game movement continues while you use the panel.\n\n";
    answer.repeat(if long { 12 } else { 1 })
}

pub(super) fn sample_blocks(long: bool) -> Vec<TranslatedBlock> {
    ["Welcome to VRCS", "Recent dialogue and translated text"]
        .into_iter()
        .enumerate()
        .map(|(id, text)| {
            let top = 100. + id as f32 * 160.;
            TranslatedBlock {
                source: TextBlock {
                    id,
                    text: text.repeat(if long { 30 } else { 1 }),
                    confidence: 0.99,
                    polygon: [[80., top], [680., top], [680., top + 90.], [80., top + 90.]],
                },
                fragments: Vec::new(),
                translations: vec![
                    BlockTranslation {
                        target_language: "zh-CN".into(),
                        text: Some(
                            "欢迎使用 VRCS。面板交互期间可以继续在游戏内移动。".repeat(if long {
                                25
                            } else {
                                1
                            }),
                        ),
                        error_code: None,
                    },
                    BlockTranslation {
                        target_language: "ja".into(),
                        text: Some("VRCS へようこそ。".into()),
                        error_code: None,
                    },
                ],
            }
        })
        .collect()
}

pub(super) fn sample_scene(scene: Scene) -> OcrScene {
    let blocks = if matches!(scene, Scene::Normal | Scene::Long | Scene::Partial) {
        sample_blocks(scene == Scene::Long)
            .into_iter()
            .take(if scene == Scene::Partial { 1 } else { 2 })
            .map(|block| {
                let quad = block.source.polygon.map(|[x, y]| [x / 768., y / 512.]);
                OcrSceneBlock {
                    id: block.source.id,
                    text: block.translations[0].text.clone().unwrap_or_default(),
                    quad,
                    masks: vec![quad],
                }
            })
            .collect()
    } else {
        Vec::new()
    };
    OcrScene {
        blocks,
        excluded: Vec::new(),
        opacity: 0.94,
        aspect: 1.5,
    }
}

pub(super) fn sample_key_progress(scene: Scene, advance: usize) -> Option<ProgressView> {
    if matches!(scene, Scene::Empty | Scene::Expired) {
        return None;
    }
    let mut stages = [
        Stage::Complete,
        Stage::Complete,
        Stage::Active,
        Stage::Pending,
    ];
    let mut fraction = None;
    let (status, detail) = match scene {
        Scene::Unavailable => {
            stages = [
                Stage::Failed,
                Stage::Pending,
                Stage::Pending,
                Stage::Pending,
            ];
            (
                "System preparation needs attention",
                "Complete the required steps on the desktop.",
            )
        }
        Scene::Busy => {
            stages = [
                Stage::Active,
                Stage::Pending,
                Stage::Pending,
                Stage::Pending,
            ];
            (
                [
                    "Checking administrator access",
                    "Checking memory compression",
                    "Restarting with administrator access",
                ][advance % 3],
                "Advance to inspect system preparation.",
            )
        }
        Scene::Error => {
            stages[2] = Stage::Failed;
            (
                "Voice key acquisition failed",
                "Check the pagefile drive and Windows memory compression.",
            )
        }
        Scene::Timeout => (
            "Retrying voice key acquisition",
            "The scan timed out; acquisition will retry.",
        ),
        _ => match advance % 6 {
            0 => ("Preparing memory pages", "The game may pause briefly."),
            step @ (1 | 2) => {
                fraction = Some((step * 2 - 1, 4));
                (
                    "Scanning for the voice key",
                    "Checking key candidates for the current session.",
                )
            }
            3 => (
                "Verifying the voice key",
                "Checking the key against current session traffic.",
            ),
            4 => {
                stages.fill(Stage::Complete);
                ("Voice key acquired", "Audio reception is ready.")
            }
            _ => return None,
        },
    };
    Some(ProgressView {
        task: ProgressTask::Key,
        scan_id: 0,
        status: status.into(),
        detail: format!("Elapsed {}s · {detail}", advance + 1),
        elapsed_seconds: advance as u64 + 1,
        stages,
        stage_labels: ["System", "Game", "Voice key", "Audio ready"].map(String::from),
        translation_fraction: fraction,
    })
}

pub(super) fn sample_player_display(scene: Scene) -> player_display::View {
    let mut players = Vec::new();
    if !matches!(scene, Scene::Empty | Scene::Expired) {
        let current = if scene == Scene::Long { 13 } else { 4 };
        let history = if scene == Scene::Long { 8 } else { 3 };
        for index in 0..current + history {
            let user = if index == 3 { 1 } else { index + 1 };
            players.push(player_display::Player {
                track_id: Some(format!("track-{}", index + 1)),
                user_id: (index != 2).then(|| format!("usr_00000000-0000-0000-0000-{user:012}")),
                name: if index == 2 {
                    "Identity pending".into()
                } else if index == 0 && scene == Scene::Long {
                    "Alex with a deliberately long display name for a two-line wrist row".into()
                } else if matches!(index, 0 | 1 | 3) {
                    "Alex".into()
                } else {
                    format!("Player {}", index + 1)
                },
                detail: if index == 2 {
                    "Track 3 - waiting for player identity".into()
                } else {
                    format!("Track {} - account {user:04}", index + 1)
                },
                current: index < current,
                hidden: false,
                chatbox_disabled: index == 1,
                voice_disabled: index == 3,
                voice_locked: index == 3,
            });
        }
        players.push(player_display::Player {
            track_id: None,
            user_id: Some("usr_00000000-0000-0000-0000-000000000999".into()),
            name: "Saved offline player".into(),
            detail: "Saved selection - account 0999".into(),
            current: false,
            hidden: false,
            chatbox_disabled: false,
            voice_disabled: true,
            voice_locked: false,
        });
    }
    player_display::View {
        available: scene != Scene::Unavailable,
        processing_available: scene != Scene::Unavailable,
        player_mode: true,
        proximity_available: true,
        source_mode: "allowlist".into(),
        players,
        proximity: Some(player_display::Proximity {
            enabled: false,
            radius_m: 10.0,
        }),
        view_priority: Some(player_display::ViewPriority {
            enabled: false,
            horizontal_fov_deg: 120.0,
            local_view: !matches!(scene, Scene::Unavailable | Scene::Expired | Scene::Empty),
        }),
        languages: [
            ("en", "English"),
            ("ja", "Japanese"),
            ("zh-CN", "Simplified Chinese"),
            ("zh-TW", "Traditional Chinese"),
            ("ko", "Korean"),
            ("fr", "French"),
            ("de", "German"),
            ("es", "Spanish"),
            ("it", "Italian"),
            ("pt", "Portuguese"),
            ("ru", "Russian"),
            ("ar", "Arabic"),
            ("hi", "Hindi"),
            ("th", "Thai"),
            ("vi", "Vietnamese"),
            ("id", "Indonesian"),
        ]
        .into_iter()
        .map(|(code, label)| player_display::Language {
            code: code.into(),
            label: label.into(),
            hidden: matches!(code, "en" | "ja"),
        })
        .collect(),
        follow_default: true,
        default_languages: vec!["English".into(), "Japanese".into()],
        labels: [
            ("title", "Capture management"),
            ("playersTab", "People"),
            ("rulesTab", "Rules"),
            ("languagesTab", "Languages"),
            ("historySaved", "History"),
            ("sourceMode", "Player sources"),
            ("sourceModeEveryone", "Everyone"),
            ("sourceModeAllowlist", "Allowlist"),
            (
                "processingUnavailable",
                "Distance filtering requires per-player audio or Chatbox capture; view priority requires per-player audio and a connected Core.",
            ),
            (
                "unavailable",
                "Open the main VRCS window to use these settings.",
            ),
            ("languages", "Hidden original languages"),
            ("hiddenLanguagesCount", "{{count}} hidden"),
            ("followDefault", "Follow default"),
            ("noHiddenLanguages", "No languages hidden"),
            ("showAll", "Restore people display"),
            ("proximityOff", "Off"),
            ("proximityRadius", "Recognition distance"),
            ("viewPriority", "Prioritize players in view (experimental)"),
            ("viewAngle", "Horizontal view"),
            (
                "viewWaiting",
                "Waiting for view data; players currently run at normal priority.",
            ),
            ("outOfRange", "Out of range"),
            ("voiceLocked", "Hidden record · voice locked"),
            ("chatboxLabel", "Chatbox"),
            ("voiceLabel", "Voice"),
            ("empty", "Waiting for tracks or loading history."),
            (
                "currentEmpty",
                "No players in the current world yet. Players appear here after capture starts.",
            ),
            ("historyEmpty", "No history or saved people yet."),
            ("show", "Show"),
            ("hide", "Hide"),
            ("current", "Current world"),
            ("close", "Close"),
            ("previous", "Previous"),
            ("next", "Next"),
            ("busy", "Saving..."),
        ]
        .into_iter()
        .map(|(key, value)| (key.into(), value.into()))
        .collect(),
        busy: matches!(scene, Scene::Busy | Scene::Timeout),
        error: (scene == Scene::Error)
            .then(|| "Synthetic save failed; previous settings retained".into()),
    }
}

pub(super) fn apply_player_display(
    view: &mut player_display::View,
    action: player_display::Action,
) {
    use player_display::Action;
    match action {
        Action::SetViewPriority {
            enabled,
            horizontal_fov_deg,
        } => {
            if let Some(view_priority) = &mut view.view_priority {
                view_priority.enabled = enabled;
                view_priority.horizontal_fov_deg = horizontal_fov_deg;
            }
        }
        Action::SetUserSourceDisabled {
            user_id,
            source,
            disabled,
        } => {
            for player in &mut view.players {
                if player.user_id.as_ref() == Some(&user_id) {
                    if source == "vrchat_chatbox" {
                        player.chatbox_disabled = disabled;
                    } else {
                        player.voice_disabled = disabled;
                    }
                }
            }
        }
        Action::SetTrackHidden { track_id, hidden } => {
            for player in &mut view.players {
                if player.track_id.as_ref() == Some(&track_id) {
                    player.hidden = hidden;
                    // Hiding also stops voice processing for the account.
                    player.voice_disabled = hidden;
                    player.voice_locked = hidden;
                }
            }
        }
        Action::ShowAllTracks(()) => {
            for player in &mut view.players {
                player.hidden = false;
            }
        }
        Action::SetFollowDefault(follow) => {
            view.follow_default = follow;
            if follow {
                for language in &mut view.languages {
                    language.hidden = view.default_languages.contains(&language.label);
                }
            }
        }
        Action::SetSourceLanguageHidden { language, hidden } => {
            if let Some(candidate) = view
                .languages
                .iter_mut()
                .find(|candidate| candidate.code == language)
            {
                candidate.hidden = hidden;
            }
        }
        Action::ClearHiddenLanguages(()) => {
            view.follow_default = false;
            for language in &mut view.languages {
                language.hidden = false;
            }
        }
        Action::SetProximityRadius(radius_m) => {
            if let Some(proximity) = &mut view.proximity {
                proximity.enabled = radius_m > 0.0;
                proximity.radius_m = radius_m;
            }
        }
        Action::SetSourceMode(mode) => view.source_mode = mode,
    }
}

pub(super) fn apply_dashboard(view: &mut DashboardViewModel, action: DashboardAction) {
    use DashboardAction::*;
    fn targets(group: TargetGroup, view: &mut DashboardViewModel) -> &mut Vec<DashboardChoice> {
        match group {
            TargetGroup::Speaker => &mut view.language.speaker_targets,
            TargetGroup::Microphone => &mut view.language.microphone_targets,
        }
    }
    fn recognition(
        group: TargetGroup,
        view: &mut DashboardViewModel,
    ) -> &mut DashboardRecognitionChoice {
        match group {
            TargetGroup::Speaker => &mut view.language.speaker_recognition,
            TargetGroup::Microphone => &mut view.language.microphone_recognition,
        }
    }
    fn sync_recognition(choice: &mut DashboardRecognitionChoice, auto_label: &str) {
        for (idx, item) in choice.selected.iter_mut().enumerate() {
            item.can_prioritize = idx > 0 && choice.options.iter().any(|o| o.value == item.value);
        }
        choice.summary = if choice.selected.is_empty() {
            auto_label.to_owned()
        } else {
            choice
                .selected
                .iter()
                .map(|item| item.label.as_str())
                .collect::<Vec<_>>()
                .join(" / ")
        };
    }
    let auto_label = if view.labels.recognition_auto.is_empty() {
        "Auto".to_owned()
    } else {
        view.labels.recognition_auto.clone()
    };
    match action {
        ToggleMaster => view.enabled = !view.enabled,
        ToggleHeadsetRuby => view.headset.ruby_enabled = !view.headset.ruby_enabled,
        ToggleWristRuby => view.wrist.ruby_enabled = !view.wrist.ruby_enabled,
        ToggleWristFollowView => view.wrist.follow_view = !view.wrist.follow_view,
        ToggleWristMenu => view.wrist_menu.enabled = !view.wrist_menu.enabled,
        ToggleOcr => view.ocr.enabled = !view.ocr.enabled,
        ToggleVision => view.vision.enabled = !view.vision.enabled,
        ToggleOcrGesture => view.ocr.gesture = !view.ocr.gesture,
        ToggleOscOriginal => view.osc.original = !view.osc.original,
        ToggleOscMuteSync => view.osc.mute_sync = !view.osc.mute_sync,
        ToggleUnitext => view.unitext.enabled = !view.unitext.enabled,
        ToggleUnitextIncludeMicrophone => {
            view.unitext.include_microphone = !view.unitext.include_microphone;
        }
        ToggleUnitextMuteSync => view.unitext.mute_sync = !view.unitext.mute_sync,
        ToggleUnitextIncludeSpeaker => {
            view.unitext.include_speaker = !view.unitext.include_speaker;
        }
        ToggleUnitextPreserveOriginal => {
            view.unitext.preserve_original = !view.unitext.preserve_original;
        }
        SetDisplayContent(value) => view.content.value = value,
        SetWristHand(value) => view.wrist.hand.value = value,
        SetOscStrategy(value) => view.osc.strategy.value = value,
        ToggleRecognitionLanguage { group, value } => {
            let choice = recognition(group, view);
            if let Some(pos) = choice.selected.iter().position(|item| item.value == value) {
                choice.selected.remove(pos);
            } else if choice.selected.len() < choice.max_selected
                && let Some(opt) = choice.options.iter().find(|opt| opt.value == value)
            {
                choice.selected.push(DashboardRecognitionOption {
                    value: opt.value.clone(),
                    label: opt.label.clone(),
                    can_prioritize: !choice.selected.is_empty(),
                });
            }
            sync_recognition(choice, &auto_label);
        }
        PrioritizeRecognitionLanguage { group, index } => {
            let choice = recognition(group, view);
            if index > 0 && index < choice.selected.len() {
                let picked = choice.selected.remove(index);
                choice.selected.insert(0, picked);
                sync_recognition(choice, &auto_label);
            }
        }
        ClearRecognitionLanguages(group) => {
            let choice = recognition(group, view);
            choice.selected.clear();
            sync_recognition(choice, &auto_label);
        }
        SetTranslationMode(value) => view.language.mode.value = value,
        SetTargetLanguage {
            group,
            index,
            value,
        } => {
            if let Some(choice) = targets(group, view).get_mut(index) {
                choice.value = value;
            }
        }
        AddTarget(group) => {
            let list = targets(group, view);
            if list.len() < 3 {
                list.push(list.first().cloned().unwrap_or_default());
            }
        }
        DeleteTarget { group, index } => {
            let list = targets(group, view);
            if index < list.len() {
                list.remove(index);
            }
        }
        MoveTarget {
            group,
            index,
            offset,
        } => {
            let list = targets(group, view);
            let next = index as i32 + offset;
            if index < list.len() && next >= 0 && (next as usize) < list.len() {
                list.swap(index, next as usize);
            }
        }
        SaveLanguagePreset(_) => {
            let id = format!("preview-{}", view.language.presets.options.len() + 1);
            view.language.presets.options.push(DashboardOption {
                value: id,
                label: "Preview preset".into(),
            });
        }
        ApplyLanguagePreset(value) => view.language.presets.value = value,
        DeleteLanguagePreset(value) => view.language.presets.options.retain(|v| v.value != value),
        HeadsetWidthDown | HeadsetWidthUp => step_number(
            &mut view.headset.width,
            if action == HeadsetWidthUp {
                0.02
            } else {
                -0.02
            },
            " m",
        ),
        WristWidthDown | WristWidthUp => step_number(
            &mut view.wrist.width,
            if action == WristWidthUp { 0.02 } else { -0.02 },
            " m",
        ),
        HeadsetOpacityDown | HeadsetOpacityUp => step_number(
            &mut view.headset.opacity,
            if action == HeadsetOpacityUp { 5. } else { -5. },
            "%",
        ),
        WristOpacityDown | WristOpacityUp => step_number(
            &mut view.wrist.opacity,
            if action == WristOpacityUp { 5. } else { -5. },
            "%",
        ),
        AdjustDisplayPosition {
            kind,
            field,
            direction,
            coarse,
        } => {
            let list = if kind == DisplayKind::Wrist {
                &mut view.wrist.position
            } else {
                &mut view.headset.position
            };
            let rotation = matches!(
                field,
                PositionField::Pitch | PositionField::Yaw | PositionField::Roll
            );
            if let Some(value) = list.iter_mut().find(|v| v.field == field) {
                step_number(
                    &mut value.value,
                    direction as f32
                        * if rotation { 5. } else { 0.01 }
                        * if coarse { 5. } else { 1. },
                    if rotation { "°" } else { " m" },
                );
            }
        }
        AdjustDisplayAppearance {
            kind,
            field,
            direction,
            coarse,
        } => {
            use crate::vr_overlay::dashboard::AppearanceField;
            let list = if kind == DisplayKind::Wrist {
                &mut view.wrist.appearance
            } else {
                &mut view.headset.appearance
            };
            let delta = direction as f32
                * match field {
                    AppearanceField::Width => {
                        if kind == DisplayKind::Wrist {
                            if coarse { 0.05 } else { 0.01 }
                        } else if coarse {
                            0.15
                        } else {
                            0.05
                        }
                    }
                    AppearanceField::Opacity => {
                        if coarse {
                            10.
                        } else {
                            5.
                        }
                    }
                    AppearanceField::FontSize => {
                        if coarse {
                            5.
                        } else {
                            1.
                        }
                    }
                };
            if let Some(item) = list.iter_mut().find(|v| v.field == field) {
                let unit = match field {
                    AppearanceField::Width => " m",
                    AppearanceField::FontSize => " px",
                    _ => "%",
                };
                let number = item
                    .value
                    .trim_end_matches(|c: char| !c.is_ascii_digit() && c != '.')
                    .parse::<f32>()
                    .unwrap_or(0.);
                let next = number + delta;
                item.value = if field == AppearanceField::Width {
                    format!("{next:.2}{unit}")
                } else {
                    format!("{}{unit}", next.round() as i32)
                };
                if field == AppearanceField::Width {
                    if kind == DisplayKind::Wrist {
                        view.wrist.width = item.value.clone();
                    } else {
                        view.headset.width = item.value.clone();
                    }
                } else if field == AppearanceField::Opacity {
                    if kind == DisplayKind::Wrist {
                        view.wrist.opacity = item.value.clone();
                    } else {
                        view.headset.opacity = item.value.clone();
                    }
                }
            }
        }
        ResetDisplayPosition(kind) => {
            let defaults = load_fixture_view();
            if kind == DisplayKind::Wrist {
                view.wrist.position = defaults.wrist.position;
            } else {
                view.headset.position = defaults.headset.position;
            }
        }
        AdjustWristMenuOpacity { direction, coarse } => {
            let current = view
                .wrist_menu
                .opacity
                .trim_end_matches('%')
                .parse::<i32>()
                .unwrap_or(100);
            let step = if coarse { 10 } else { 5 };
            set_view_wrist_menu_opacity(view, current + direction * step);
        }
        _ => {}
    }
}

pub(super) fn set_view_wrist_menu_opacity(view: &mut DashboardViewModel, pct: i32) {
    let clamped = pct.clamp(10, 100);
    view.wrist_menu.opacity = format!("{clamped}%");
    view.wrist_menu.can_decrease_opacity = clamped > 10;
    view.wrist_menu.can_increase_opacity = clamped < 100;
}

fn step_number(value: &mut String, delta: f32, unit: &str) {
    let number = value
        .trim_end_matches(|c: char| !c.is_ascii_digit() && c != '.')
        .parse::<f32>()
        .unwrap_or(0.);
    *value = format!("{:.2}{unit}", number + delta);
}

fn sample_ruby_caption_line() -> CaptionLine {
    use vrcs_core::RubyRun;
    CaptionLine {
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
    }
}
