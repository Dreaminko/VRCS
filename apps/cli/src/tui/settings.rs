//! [4] Settings & Models view and [5] Diagnostics & Logs view.

use std::sync::OnceLock;

use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{List, ListItem, ListState, Paragraph, Wrap};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::session::CoreApiClient;

use super::AsyncEvent;
use super::live::{block, render_scrollbar};
use super::state::{AppState, ConfirmAction, Modal, PickerOption, PromptAction, SettingsCategory};
use super::text::{TextInput, progress_bar, truncate_width};
use super::theme::theme;

#[derive(Clone)]
pub struct SettingRow {
    pub label: String,
    pub value: String,
    pub hint: String,
    pub action: RowAction,
}

#[derive(Clone, Copy)]
pub enum ServiceSecondary {
    None,
    LanPin,
    TestVrcx,
}

#[derive(Clone)]
pub enum RowAction {
    ToggleBool {
        ptr: &'static str,
    },
    CycleString {
        ptr: &'static str,
        options: Vec<String>,
    },
    CycleOutputMode,
    CycleMicrophoneMode,
    CycleAsrBackend,
    CycleAudioDevice {
        is_mic: bool,
    },
    ToggleMicTest,
    ToggleNetworkCapture,
    DownloadQwenRuntime,
    DownloadQwenPackage {
        id: String,
        installed: bool,
        downloading: bool,
    },
    DownloadPlamo {
        revision: String,
        installed: bool,
    },
    DownloadRubyAsset {
        id: String,
        installed: bool,
    },
    DownloadOcrModels {
        installed: bool,
    },
    ProfileAction {
        id: String,
        name: String,
    },
    TestOsc,
    ServiceToggle {
        ptr: &'static str,
        token_path: &'static str,
        label: &'static str,
        secondary: ServiceSecondary,
    },
    ResetLanDisplayAuth,
    InfoOnly,
}

pub fn rows_for_category(state: &AppState) -> Vec<SettingRow> {
    match state.settings_cat {
        SettingsCategory::Audio => audio_rows(state),
        SettingsCategory::Recognition => recognition_rows(state),
        SettingsCategory::Translation => translation_rows(state),
        SettingsCategory::Profiles => profile_rows(state),
        SettingsCategory::Integrations => integration_rows(state),
    }
}

fn s_str<'a>(state: &'a AppState, ptr: &str, fallback: &'a str) -> &'a str {
    state
        .settings
        .pointer(ptr)
        .and_then(Value::as_str)
        .unwrap_or(fallback)
}

fn s_bool(state: &AppState, ptr: &str) -> bool {
    state
        .settings
        .pointer(ptr)
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

fn yn(v: bool) -> String {
    if v { "ON".into() } else { "OFF".into() }
}

fn audio_device_label(state: &AppState, ptr_id: &str, ptr_key: &str, is_mic: bool) -> String {
    let cur_key = state
        .settings
        .pointer(ptr_key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    let cur_id = state.settings.pointer(ptr_id).and_then(Value::as_i64);
    if cur_key.is_none() && cur_id.is_none() {
        return "System Default".into();
    }
    if let Some(arr) = state.audio_devices.as_array()
        && let Some(name) = arr.iter().find_map(|d| {
            let loopback = d
                .get("is_loopback")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if loopback != !is_mic {
                return None;
            }
            let matched = (cur_key.is_some()
                && d.get("device_key").and_then(Value::as_str) == cur_key)
                || (cur_id.is_some() && d.get("id").and_then(Value::as_i64) == cur_id);
            matched
                .then(|| d.get("name").and_then(Value::as_str).map(str::to_owned))
                .flatten()
        })
    {
        return name;
    }
    cur_key
        .map(str::to_owned)
        .or_else(|| cur_id.map(|id| format!("#{id}")))
        .unwrap_or_else(|| "System Default".into())
}

fn audio_rows(state: &AppState) -> Vec<SettingRow> {
    let out_dev = audio_device_label(
        state,
        "/audio/output/device_id",
        "/audio/output/device_key",
        false,
    );
    let mic_dev = audio_device_label(
        state,
        "/audio/microphone/device_id",
        "/audio/microphone/device_key",
        true,
    );
    let mic_test = state
        .health
        .get("microphone_test_running")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    vec![
        SettingRow {
            label: "Output Capture Mode".into(),
            value: s_str(state, "/audio/output/mode", "system").into(),
            hint: "Enter: choose · Space: next — system / vrchat / vrchat_players / disabled"
                .into(),
            action: RowAction::CycleOutputMode,
        },
        SettingRow {
            label: "Output Device".into(),
            value: out_dev,
            hint:
                "Enter: choose · Space: next — available output devices (switches mode to system)"
                    .into(),
            action: RowAction::CycleAudioDevice { is_mic: false },
        },
        SettingRow {
            label: "Microphone Mode".into(),
            value: s_str(state, "/audio/microphone/mode", "default").into(),
            hint: "Enter: toggle default / disabled (or pick a device below)".into(),
            action: RowAction::CycleMicrophoneMode,
        },
        SettingRow {
            label: "Microphone Device".into(),
            value: mic_dev,
            hint: "Enter: choose · Space: next — input devices (System Default uses default mode)"
                .into(),
            action: RowAction::CycleAudioDevice { is_mic: true },
        },
        SettingRow {
            label: "Microphone Level Test".into(),
            value: yn(mic_test),
            hint: "Enter: start/stop live mic meter test".into(),
            action: RowAction::ToggleMicTest,
        },
        SettingRow {
            label: "Experimental VRChat Network Capture".into(),
            value: format!(
                "{} (running: {})",
                yn(s_bool(state, "/audio/output/player_audio/enabled")),
                yn(state.network_running)
            ),
            hint: "Enter: toggle setting | d: start/stop network session".into(),
            action: RowAction::ToggleNetworkCapture,
        },
        SettingRow {
            label: "Receive VRChat Chatbox".into(),
            value: yn(s_bool(state, "/vrchat_chatbox/enabled")),
            hint: "Enter: toggle incoming Chatbox translation".into(),
            action: RowAction::ToggleBool {
                ptr: "/vrchat_chatbox/enabled",
            },
        },
    ]
}

fn asr_backend_choices(state: &AppState) -> Vec<(String, Option<String>)> {
    let mut choices = vec![("qwen_local_managed".to_owned(), None)];
    let service_settings = state
        .settings
        .pointer("/asr/service_settings")
        .and_then(Value::as_object);
    for profile in &state.profiles {
        if profile
            .get("managed")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            continue;
        }
        let Some(profile_id) = profile.get("id").and_then(Value::as_str) else {
            continue;
        };
        let has_stt = profile
            .get("enabled_capabilities")
            .and_then(Value::as_array)
            .is_some_and(|caps| caps.iter().any(|c| c.as_str() == Some("speech_to_text")));
        if !has_stt {
            continue;
        }
        let Some(services) = profile.get("services").and_then(Value::as_array) else {
            continue;
        };
        for service in services {
            let Some(service_id) = service.get("id").and_then(Value::as_str) else {
                continue;
            };
            let supports_stt = service
                .get("capabilities")
                .and_then(Value::as_array)
                .is_some_and(|caps| caps.iter().any(|c| c.as_str() == Some("speech_to_text")));
            let configured = service_settings.is_none_or(|map| map.contains_key(service_id));
            if supports_stt && configured {
                let pair = (service_id.to_owned(), Some(profile_id.to_owned()));
                if !choices.iter().any(|c| c == &pair) {
                    choices.push(pair);
                }
            }
        }
    }
    choices
}

fn recognition_rows(state: &AppState) -> Vec<SettingRow> {
    let mut rows = vec![
        SettingRow {
            label: "ASR Backend".into(),
            value: s_str(state, "/asr/backend", "qwen_local_managed").into(),
            hint: "Enter: choose · Space: next — local Qwen / configured cloud ASR profiles".into(),
            action: RowAction::CycleAsrBackend,
        },
        SettingRow {
            label: "VAD Endpointing".into(),
            value: s_str(state, "/vad/endpointing", "silence").into(),
            hint: "Enter: choose · Space: next — silence / smart_turn".into(),
            action: RowAction::CycleString {
                ptr: "/vad/endpointing",
                options: vec!["silence".into(), "smart_turn".into()],
            },
        },
        SettingRow {
            label: "Local GPU Preference".into(),
            value: s_str(state, "/local_inference/gpu_preference", "auto").into(),
            hint: "Enter: choose · Space: next — auto / available GPUs".into(),
            action: RowAction::CycleString {
                ptr: "/local_inference/gpu_preference",
                options: gpu_options(state),
            },
        },
        SettingRow {
            label: "Managed Qwen Device".into(),
            value: s_str(state, "/asr/managed_qwen/device", "auto").into(),
            hint: "Enter: choose · Space: next — auto / gpu / cpu".into(),
            action: RowAction::CycleString {
                ptr: "/asr/managed_qwen/device",
                options: vec!["auto".into(), "gpu".into(), "cpu".into()],
            },
        },
    ];

    let rt_avail = state
        .qwen_runtime
        .get("available")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let rt_status = state
        .qwen_runtime
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    rows.push(SettingRow {
        label: "Managed llama.cpp Runtime".into(),
        value: format!(
            "{} ({rt_status})",
            if rt_avail {
                "installed"
            } else {
                "not installed"
            }
        ),
        hint: "d / Enter: download or cancel llama.cpp runtime".into(),
        action: RowAction::DownloadQwenRuntime,
    });

    for pkg in &state.qwen_models {
        let id = pkg
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_owned();
        let st = pkg
            .get("state")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        let progress = pkg
            .get("progress")
            .and_then(Value::as_f64)
            .filter(|_| st == "downloading")
            .map(|p| format!(" {} {:.0}%", progress_bar(p, 12), p * 100.0))
            .unwrap_or_default();
        let installed = st == "ready" || st == "installed";
        let downloading = st == "downloading";
        rows.push(SettingRow {
            label: format!("Qwen Model: {id}"),
            value: format!("{st}{progress}"),
            hint: "d: download/cancel | x: delete".into(),
            action: RowAction::DownloadQwenPackage {
                id,
                installed,
                downloading,
            },
        });
    }
    rows
}

fn gpu_options(state: &AppState) -> Vec<String> {
    let mut opts = vec!["auto".into()];
    for key in ["vulkan", "directml"] {
        if let Some(arr) = state.gpus.get(key).and_then(Value::as_array) {
            for dev in arr {
                if let Some(name) = dev.get("name").and_then(Value::as_str) {
                    let selector = format!("gpu:{name}");
                    if !opts.iter().any(|x| x == &selector) {
                        opts.push(selector);
                    }
                }
            }
        }
    }
    let current = s_str(state, "/local_inference/gpu_preference", "auto");
    if !current.is_empty() && !opts.iter().any(|x| x == current) {
        opts.push(current.to_owned());
    }
    opts
}

fn translation_rows(state: &AppState) -> Vec<SettingRow> {
    let plamo_model = state.plamo_status.get("model");
    let plamo_state = plamo_model
        .and_then(|m| m.get("state"))
        .and_then(Value::as_str)
        .unwrap_or("not_installed");
    let plamo_rev = plamo_model
        .and_then(|m| m.get("revision"))
        .and_then(Value::as_str)
        .unwrap_or("7de4409f84a9d70e3a5e87b81e84883d49f77b58")
        .to_owned();
    let plamo_installed = plamo_state == "ready" || plamo_state == "installed";

    let ocr_state = state
        .ocr_models
        .get("state")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    let ocr_installed = ocr_state == "ready" || ocr_state == "installed";

    let custom_count = state
        .llama_status
        .get("models")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);

    let mut rows = vec![
        SettingRow {
            label: "Translation Mode".into(),
            value: s_str(state, "/translation/mode", "disabled").into(),
            hint: "Enter: choose · Space: next — disabled / manual / automatic".into(),
            action: RowAction::CycleString {
                ptr: "/translation/mode",
                options: vec!["disabled".into(), "manual".into(), "automatic".into()],
            },
        },
        SettingRow {
            label: "Local PLaMo Device".into(),
            value: s_str(state, "/local_translation/device", "cpu").into(),
            hint: "Enter: choose · Space: next — cpu / auto / gpu".into(),
            action: RowAction::CycleString {
                ptr: "/local_translation/device",
                options: vec!["cpu".into(), "auto".into(), "gpu".into()],
            },
        },
        SettingRow {
            label: "Local PLaMo Model".into(),
            value: plamo_state.into(),
            hint: "d: download | x: delete".into(),
            action: RowAction::DownloadPlamo {
                revision: plamo_rev,
                installed: plamo_installed,
            },
        },
        SettingRow {
            label: "Offline Japanese Ruby".into(),
            value: yn(s_bool(state, "/ruby/enabled")),
            hint: "Enter: toggle offline furigana / katakana / romaji".into(),
            action: RowAction::ToggleBool {
                ptr: "/ruby/enabled",
            },
        },
        SettingRow {
            label: "Ruby Script".into(),
            value: s_str(state, "/ruby/languages/ja/script", "hiragana").into(),
            hint: "Enter: choose · Space: next — hiragana / katakana / romaji_hepburn".into(),
            action: RowAction::CycleString {
                ptr: "/ruby/languages/ja/script",
                options: vec![
                    "hiragana".into(),
                    "katakana".into(),
                    "romaji_hepburn".into(),
                ],
            },
        },
    ];

    for asset in &state.ruby_assets {
        let id = asset
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("ja-sudachi")
            .to_owned();
        let st = asset
            .get("state")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        let installed = st == "ready" || st == "installed";
        rows.push(SettingRow {
            label: format!("Ruby Dictionary: {id}"),
            value: st.into(),
            hint: "d: download | x: delete".into(),
            action: RowAction::DownloadRubyAsset { id, installed },
        });
    }

    rows.push(SettingRow {
        label: "Local PP-OCRv6 Models".into(),
        value: ocr_state.into(),
        hint: "d: download | x: delete".into(),
        action: RowAction::DownloadOcrModels {
            installed: ocr_installed,
        },
    });
    rows.push(SettingRow {
        label: "Custom Local GGUF Models".into(),
        value: format!("{custom_count} imported"),
        hint: "Manage custom GGUF imports via /api/local-models/llama".into(),
        action: RowAction::InfoOnly,
    });
    rows.push(SettingRow {
        label: "Glossary (LLM / ASR)".into(),
        value: format!(
            "LLM:{} ASR:{} ({} sources)",
            yn(s_bool(state, "/glossary/llm_enabled")),
            yn(s_bool(state, "/glossary/asr_enabled")),
            state.glossaries.len()
        ),
        hint: "Enter: toggle glossary.llm_enabled".into(),
        action: RowAction::ToggleBool {
            ptr: "/glossary/llm_enabled",
        },
    });
    rows
}

fn profile_rows(state: &AppState) -> Vec<SettingRow> {
    let active_asr = state
        .settings
        .pointer("/asr/active_profile_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    if state.profiles.is_empty() {
        return vec![SettingRow {
            label: "No API profiles configured".into(),
            value: "-".into(),
            hint: "Press Ctrl+K (AI) or edit config.json to add provider profiles".into(),
            action: RowAction::InfoOnly,
        }];
    }
    state
        .profiles
        .iter()
        .map(|p| {
            let id = p.get("id").and_then(Value::as_str).unwrap_or("").to_owned();
            let name = p
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or(&id)
                .to_owned();
            let provider = p.get("provider").and_then(Value::as_str).unwrap_or("-");
            let cred_src = p
                .pointer("/credential/source")
                .and_then(Value::as_str)
                .unwrap_or(
                    if p.pointer("/credential/configured")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                    {
                        "configured"
                    } else {
                        "unset"
                    },
                );
            let star = if id == active_asr { " ★ASR" } else { "" };
            SettingRow {
                label: format!("{name} ({provider}){star}"),
                value: format!("key: {cred_src}"),
                hint: "Enter: set API key in OS Keyring | d: test connection | a: set active ASR"
                    .into(),
                action: RowAction::ProfileAction { id, name },
            }
        })
        .collect()
}

fn integration_rows(state: &AppState) -> Vec<SettingRow> {
    let lan_pin = state
        .lan_pair_pin
        .get("pin")
        .and_then(Value::as_str)
        .filter(|_| {
            state
                .lan_pair_pin
                .get("active")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        })
        .map(|p| format!(" PIN:{p}"))
        .unwrap_or_default();
    let lan_display_url = state
        .lan_display_status
        .get("lan_addresses")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(Value::as_str)
        .map(|ip| {
            let port = state
                .settings
                .pointer("/lan_display/port")
                .and_then(Value::as_u64)
                .unwrap_or(8770);
            format!(" http://{ip}:{port}")
        })
        .unwrap_or_default();
    let lan_display_code = state
        .lan_display_status
        .get("access_pin")
        .and_then(Value::as_str)
        .map(|c| format!(" pin:{c}"))
        .unwrap_or_default();
    let vr_hint = if state.mode_label == "STANDALONE" {
        "Enter: toggle (VR Overlay rendering requires Desktop host)"
    } else {
        "Enter: toggle live VR Overlay on attached Desktop host"
    };

    vec![
        SettingRow {
            label: "VRChat OSC Chatbox".into(),
            value: format!(
                "{} (:{})",
                yn(s_bool(state, "/osc/enabled")),
                state
                    .settings
                    .pointer("/osc/port")
                    .and_then(Value::as_u64)
                    .unwrap_or(9000)
            ),
            hint: "Enter: toggle | d: send test OSC message".into(),
            action: RowAction::TestOsc,
        },
        SettingRow {
            label: "VRChat Mute Sync".into(),
            value: yn(s_bool(state, "/osc/mute_sync_enabled")),
            hint: "Enter: toggle OSCQuery mute sync".into(),
            action: RowAction::ToggleBool {
                ptr: "/osc/mute_sync_enabled",
            },
        },
        SettingRow {
            label: "UniText Avatar Output".into(),
            value: yn(s_bool(state, "/unitext/enabled")),
            hint: "Enter: toggle UniText prop OSC output".into(),
            action: RowAction::ToggleBool {
                ptr: "/unitext/enabled",
            },
        },
        SettingRow {
            label: "Built-in MCP Server".into(),
            value: format!(
                "{} ({}:{})",
                yn(s_bool(state, "/mcp/enabled")),
                s_str(state, "/mcp/host", "127.0.0.1"),
                state
                    .settings
                    .pointer("/mcp/port")
                    .and_then(Value::as_u64)
                    .unwrap_or(8768)
            ),
            hint: "Enter: toggle | t: set/clear token in OS Keyring".into(),
            action: RowAction::ServiceToggle {
                ptr: "/mcp/enabled",
                token_path: "/api/mcp/token",
                label: "MCP",
                secondary: ServiceSecondary::None,
            },
        },
        SettingRow {
            label: "LAN Inference Server".into(),
            value: format!("{}{lan_pin}", yn(s_bool(state, "/lan_server/enabled"))),
            hint: "Enter: toggle | t: set/clear token | d: create 6-digit pairing PIN".into(),
            action: RowAction::ServiceToggle {
                ptr: "/lan_server/enabled",
                token_path: "/api/lan-server/token",
                label: "LAN Server",
                secondary: ServiceSecondary::LanPin,
            },
        },
        SettingRow {
            label: "LAN Secondary Display".into(),
            value: format!(
                "{}{lan_display_url}{lan_display_code}",
                yn(s_bool(state, "/lan_display/enabled"))
            ),
            hint: "Enter: toggle | d: rotate access code".into(),
            action: RowAction::ResetLanDisplayAuth,
        },
        SettingRow {
            label: "VRCX-0 Integration".into(),
            value: yn(s_bool(state, "/vrcx/enabled")),
            hint: "Enter: toggle | t: set/clear token | d: test connection".into(),
            action: RowAction::ServiceToggle {
                ptr: "/vrcx/enabled",
                token_path: "/api/vrcx/token",
                label: "VRCX-0",
                secondary: ServiceSecondary::TestVrcx,
            },
        },
        SettingRow {
            label: "External API Server".into(),
            value: yn(s_bool(state, "/external_api/enabled")),
            hint: "Enter: toggle | t: set/clear token in OS Keyring".into(),
            action: RowAction::ServiceToggle {
                ptr: "/external_api/enabled",
                token_path: "/api/external-api/token",
                label: "External API",
                secondary: ServiceSecondary::None,
            },
        },
        SettingRow {
            label: "VR Overlay".into(),
            value: yn(s_bool(state, "/vr_overlay/enabled")),
            hint: vr_hint.into(),
            action: RowAction::ToggleBool {
                ptr: "/vr_overlay/enabled",
            },
        },
    ]
}

pub fn render_settings_tab(frame: &mut Frame, area: Rect, state: &AppState) {
    let t = theme();
    let horiz = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(26), Constraint::Min(34)])
        .split(area);

    let cats: Vec<ListItem> = SettingsCategory::ALL
        .iter()
        .map(|c| ListItem::new(c.label()))
        .collect();
    let mut cat_state = ListState::default();
    cat_state.select(
        SettingsCategory::ALL
            .iter()
            .position(|c| *c == state.settings_cat),
    );
    let cat_list = List::new(cats)
        .block(block(" Categories (h/l) ", false))
        .highlight_style(t.bold(t.accent))
        .highlight_symbol("> ");
    frame.render_stateful_widget(cat_list, horiz[0], &mut cat_state);

    let rows = rows_for_category(state);
    let selected = state.settings_row.min(rows.len().saturating_sub(1));
    let right = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(5), Constraint::Length(3)])
        .split(horiz[1]);

    let label_w = (right[0].width as usize * 45 / 100).clamp(12, 34);
    let items: Vec<ListItem> = rows
        .iter()
        .map(|r| {
            let value_style = if r.value.starts_with("ON") {
                t.fg(t.ok)
            } else if r.value.starts_with("OFF") {
                t.fg(t.muted)
            } else {
                t.fg(t.warn)
            };
            ListItem::new(Line::from(vec![
                Span::raw(format!("{:<label_w$} ", truncate_width(&r.label, label_w))),
                Span::styled(r.value.as_str(), value_style),
            ]))
        })
        .collect();
    let mut row_state = ListState::default();
    if !rows.is_empty() {
        row_state.select(Some(selected));
    }
    let list = List::new(items)
        .block(block(format!(" {} ", state.settings_cat.label()), true))
        .highlight_style(t.selection)
        .highlight_symbol("> ");
    frame.render_stateful_widget(list, right[0], &mut row_state);

    let hint = rows
        .get(selected)
        .map(|r| r.hint.as_str())
        .unwrap_or("Press r to reload settings and model status");
    frame.render_widget(
        Paragraph::new(Span::styled(hint, t.fg(t.muted)))
            .wrap(Wrap { trim: true })
            .block(block(" Action Hint ", false)),
        right[1],
    );
}

pub fn render_diagnostics_tab(frame: &mut Frame, area: Rect, state: &AppState) {
    let t = theme();
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(6), Constraint::Min(6)])
        .split(area);

    let cap = |key: &str| {
        state
            .capabilities
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("-")
            .to_owned()
    };
    let vad = state
        .health
        .get("vad_backend")
        .and_then(Value::as_str)
        .unwrap_or("-");
    let db_bytes = state
        .storage_stats
        .get("database_bytes")
        .or_else(|| state.storage_stats.get("subtitle_bytes"))
        .and_then(Value::as_u64)
        .map(|b| format!("{:.2} MiB", b as f64 / 1_048_576.0))
        .unwrap_or_else(|| "-".into());
    let last_error = state
        .health
        .get("last_error")
        .and_then(Value::as_str)
        .unwrap_or("none");
    let summary = vec![
        Line::from(format!(
            "Platform: {}/{} | Mode: {} | Core: {} | VAD: {vad}",
            cap("os"),
            cap("arch"),
            state.mode_label,
            state.http_url
        )),
        Line::from(format!(
            "Storage: {db_bytes} | Capture: {} | Network: {} | Room: {}",
            yn(state.capture_running),
            yn(state.network_running),
            state.room_world.as_deref().unwrap_or("-")
        )),
        Line::from(vec![
            Span::raw("Last Error: "),
            Span::styled(
                last_error,
                t.fg(if last_error == "none" {
                    t.muted
                } else {
                    t.error
                }),
            ),
        ]),
        Line::from(Span::styled(
            format!(
                "Log Filter: {} (f cycle · r refresh)",
                state.log_level_filter
            ),
            t.fg(t.muted),
        )),
    ];
    frame.render_widget(
        Paragraph::new(summary).block(block(" Diagnostics & Platform ", false)),
        chunks[0],
    );

    let filtered: Vec<Line> = state
        .logs
        .iter()
        .filter(|entry| state.log_level_filter == "ALL" || entry.level == state.log_level_filter)
        .map(|entry| {
            let color = match entry.level.as_str() {
                "ERROR" => t.error,
                "WARN" => t.warn,
                "DEBUG" | "TRACE" => t.muted,
                _ => t.translation,
            };
            Line::from(Span::styled(entry.line.as_str(), t.fg(color)))
        })
        .collect();

    let visible = chunks[1].height.saturating_sub(2) as usize;
    let total = filtered.len();
    let max_scroll = total.saturating_sub(visible);
    state.log_max_scroll.set(max_scroll);
    let offset = max_scroll - state.log_scroll.min(max_scroll);
    frame.render_widget(
        Paragraph::new(filtered)
            .block(block(format!(" Live Core Logs ({total}) "), true))
            .scroll((offset.min(u16::MAX as usize) as u16, 0)),
        chunks[1],
    );
    render_scrollbar(frame, chunks[1], total, visible, offset);
}

async fn fetch(
    client: &CoreApiClient,
    tx: &mpsc::Sender<AsyncEvent>,
    path: &str,
    wrap: impl FnOnce(Value) -> AsyncEvent,
) {
    if let Ok(v) = client.get_json(path).await {
        let _ = tx.send(wrap(v)).await;
    }
}

fn array_at(v: &Value, key: &str) -> Vec<Value> {
    v.get(key)
        .and_then(Value::as_array)
        .or_else(|| v.as_array())
        .cloned()
        .unwrap_or_default()
}

pub fn spawn_settings_refresh(client: CoreApiClient, tx: mpsc::Sender<AsyncEvent>) {
    tokio::spawn(async move {
        let (c, t) = (&client, &tx);
        tokio::join!(
            fetch(c, t, "/api/audio/devices", AsyncEvent::AudioDevices),
            fetch(c, t, "/api/profile", |v| {
                AsyncEvent::Profiles(array_at(&v, "profiles"))
            }),
            fetch(c, t, "/api/local-models/llama", AsyncEvent::LlamaStatus),
            fetch(c, t, "/api/local-models/gpus", AsyncEvent::Gpus),
            fetch(c, t, "/api/glossaries/status", |v| {
                AsyncEvent::Glossaries(array_at(&v, "glossaries"))
            }),
            fetch(c, t, "/api/lan-server/status", AsyncEvent::LanServerStatus),
            fetch(
                c,
                t,
                "/api/lan-display/status",
                AsyncEvent::LanDisplayStatus
            ),
            fetch(c, t, "/api/storage/stats", AsyncEvent::StorageStats),
            refresh_models(c, t),
        );
    });
}

/// Model and download state; also polled while the Settings tab is visible.
pub async fn refresh_models(c: &CoreApiClient, t: &mpsc::Sender<AsyncEvent>) {
    tokio::join!(
        fetch(c, t, "/api/asr/local-models/qwen", |v| {
            AsyncEvent::QwenModels(array_at(&v, "models"))
        }),
        fetch(
            c,
            t,
            "/api/asr/local-models/qwen/runtime",
            AsyncEvent::QwenRuntime
        ),
        fetch(c, t, "/api/local-translation", AsyncEvent::PlamoStatus),
        fetch(c, t, "/api/ruby/assets", |v| {
            AsyncEvent::RubyAssets(array_at(&v, "assets"))
        }),
        fetch(c, t, "/api/ocr/models", AsyncEvent::OcrModels),
    );
}

fn opt(label: impl Into<String>, patch: Vec<(&'static str, Value)>, current: bool) -> PickerOption {
    PickerOption {
        label: label.into(),
        patch,
        current,
    }
}

/// Choices for rows that select one value out of a list (picker on Enter, next on Space).
fn picker_options(state: &AppState, action: &RowAction) -> Option<Vec<PickerOption>> {
    let options = match action {
        RowAction::CycleString { ptr, options } => {
            let cur = s_str(state, ptr, "");
            options
                .iter()
                .map(|o| opt(o.clone(), vec![(*ptr, json!(o))], o == cur))
                .collect()
        }
        RowAction::CycleOutputMode => {
            let cur = s_str(state, "/audio/output/mode", "system");
            ["system", "vrchat", "vrchat_players", "disabled"]
                .into_iter()
                .map(|m| {
                    let mut patch = vec![("/audio/output/mode", json!(m))];
                    if m != "system" {
                        patch.push(("/audio/output/device_id", Value::Null));
                        patch.push(("/audio/output/device_key", Value::Null));
                    }
                    opt(m, patch, m == cur)
                })
                .collect()
        }
        RowAction::CycleMicrophoneMode => {
            let cur = s_str(state, "/audio/microphone/mode", "default");
            ["default", "disabled"]
                .into_iter()
                .map(|m| {
                    let patch = vec![
                        ("/audio/microphone/mode", json!(m)),
                        ("/audio/microphone/device_id", Value::Null),
                        ("/audio/microphone/device_key", Value::Null),
                    ];
                    opt(m, patch, m == cur)
                })
                .collect()
        }
        RowAction::CycleAsrBackend => {
            let cur_backend = s_str(state, "/asr/backend", "qwen_local_managed");
            let cur_profile = state
                .settings
                .pointer("/asr/active_profile_id")
                .and_then(Value::as_str);
            asr_backend_choices(state)
                .into_iter()
                .map(|(backend, profile)| {
                    let current = backend == cur_backend
                        && (profile.is_none() || profile.as_deref() == cur_profile);
                    let label = match &profile {
                        Some(p) => format!("{backend} ({p})"),
                        None => backend.clone(),
                    };
                    let mut patch = vec![("/asr/backend", json!(backend))];
                    if let Some(p) = profile {
                        patch.push(("/asr/active_profile_id", json!(p)));
                    }
                    opt(label, patch, current)
                })
                .collect()
        }
        RowAction::CycleAudioDevice { is_mic } => {
            let (mode_ptr, id_ptr, key_ptr, default_mode, device_mode) = if *is_mic {
                (
                    "/audio/microphone/mode",
                    "/audio/microphone/device_id",
                    "/audio/microphone/device_key",
                    "default",
                    "device",
                )
            } else {
                (
                    "/audio/output/mode",
                    "/audio/output/device_id",
                    "/audio/output/device_key",
                    "system",
                    "system",
                )
            };
            let cur_key = state
                .settings
                .pointer(key_ptr)
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty());
            let cur_id = state.settings.pointer(id_ptr).and_then(Value::as_i64);
            let mut options = vec![opt(
                "System Default",
                vec![
                    (mode_ptr, json!(default_mode)),
                    (id_ptr, Value::Null),
                    (key_ptr, Value::Null),
                ],
                cur_key.is_none() && cur_id.is_none(),
            )];
            let devices = state.audio_devices.as_array().into_iter().flatten();
            for d in devices.filter(|d| {
                d.get("is_loopback")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                    == !is_mic
            }) {
                let key = d.get("device_key").and_then(Value::as_str);
                let id = d.get("id").and_then(Value::as_i64);
                let current =
                    (cur_key.is_some() && key == cur_key) || (cur_id.is_some() && id == cur_id);
                let name = d
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("Unknown device");
                let patch = vec![
                    (mode_ptr, json!(device_mode)),
                    (id_ptr, d.get("id").cloned().unwrap_or(Value::Null)),
                    (key_ptr, d.get("device_key").cloned().unwrap_or(Value::Null)),
                ];
                options.push(opt(name, patch, current));
            }
            options
        }
        _ => return None,
    };
    Some(options)
}

pub fn apply_patch(
    patch: Vec<(&'static str, Value)>,
    client: &CoreApiClient,
    tx: &mpsc::Sender<AsyncEvent>,
) {
    mutate_settings(client.clone(), tx.clone(), move |cfg| {
        for (ptr, value) in patch {
            set_json_ptr(cfg, ptr, value);
        }
    });
}

fn confirm_delete(state: &mut AppState, path: String, what: String) {
    state.modal = Modal::Confirm {
        message: format!("Delete {what}? It has to be downloaded again before use."),
        action: ConfirmAction::Delete {
            path,
            ok_msg: format!("Deleted {what}"),
        },
    };
}

pub fn trigger_setting_action(
    state: &mut AppState,
    key: char,
    client: &CoreApiClient,
    tx: &mpsc::Sender<AsyncEvent>,
) {
    let rows = rows_for_category(state);
    let Some(row) = rows.get(state.settings_row).cloned() else {
        return;
    };
    if matches!(row.action, RowAction::CycleAsrBackend)
        && asr_backend_choices(state).len() <= 1
        && matches!(key, '\n' | ' ')
    {
        state.set_toast(
            "No cloud ASR API profile configured; using local Qwen",
            false,
        );
        return;
    }
    if let Some(options) = picker_options(state, &row.action) {
        let current = options.iter().position(|o| o.current);
        match key {
            '\n' => {
                state.modal = Modal::Picker {
                    title: row.label,
                    selected: current.unwrap_or(0),
                    options,
                };
            }
            ' ' => {
                let next = current.map_or(0, |i| (i + 1) % options.len());
                apply_patch(options[next].patch.clone(), client, tx);
            }
            _ => {}
        }
        return;
    }
    match row.action {
        RowAction::ToggleBool { ptr } if key == '\n' || key == ' ' => {
            toggle_setting_bool(ptr, client, tx);
        }
        RowAction::ToggleMicTest if key == '\n' || key == ' ' => {
            let running = state
                .health
                .get("microphone_test_running")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let path = if running {
                "/api/audio/microphone-test/stop"
            } else {
                "/api/audio/microphone-test/start"
            };
            simple_post(
                client.clone(),
                path,
                json!({}),
                "Microphone test updated",
                tx.clone(),
            );
        }
        RowAction::ToggleNetworkCapture => {
            if key == 'd' {
                let path = if state.network_running {
                    "/api/capture/network/stop"
                } else {
                    "/api/capture/network/start"
                };
                simple_post(
                    client.clone(),
                    path,
                    json!({}),
                    "Network capture updated",
                    tx.clone(),
                );
            } else if key == '\n' || key == ' ' {
                toggle_setting_bool("/audio/output/player_audio/enabled", client, tx);
            }
        }
        RowAction::DownloadQwenRuntime if key == 'd' || key == '\n' => {
            simple_post(
                client.clone(),
                "/api/asr/local-models/qwen/runtime/download",
                json!({}),
                "Qwen runtime download started",
                tx.clone(),
            );
        }
        RowAction::DownloadQwenPackage {
            id,
            installed,
            downloading,
        } => {
            if key == 'x' && installed {
                confirm_delete(
                    state,
                    format!("/api/asr/local-models/qwen/{id}"),
                    format!("Qwen model {id}"),
                );
            } else if key == 'd' || key == '\n' {
                let suffix = if downloading { "cancel" } else { "download" };
                simple_post(
                    client.clone(),
                    format!("/api/asr/local-models/qwen/{id}/{suffix}"),
                    json!({}),
                    format!("Qwen {id}: {suffix} requested"),
                    tx.clone(),
                );
            }
        }
        RowAction::DownloadPlamo {
            revision,
            installed,
        } => {
            if key == 'x' && installed {
                confirm_delete(
                    state,
                    "/api/local-translation/models/plamo-3-translate-0.8b".into(),
                    "PLaMo model".into(),
                );
            } else if key == 'd' || key == '\n' {
                simple_post(
                    client.clone(),
                    "/api/local-translation/download",
                    json!({ "id": "plamo-3-translate-0.8b", "revision": revision }),
                    "PLaMo download started",
                    tx.clone(),
                );
            }
        }
        RowAction::DownloadRubyAsset { id, installed } => {
            if key == 'x' && installed {
                confirm_delete(
                    state,
                    format!("/api/ruby/assets/{id}"),
                    format!("Ruby asset {id}"),
                );
            } else if key == 'd' || key == '\n' {
                simple_post(
                    client.clone(),
                    format!("/api/ruby/assets/{id}/download"),
                    json!({}),
                    format!("Ruby {id} download started"),
                    tx.clone(),
                );
            }
        }
        RowAction::DownloadOcrModels { installed } => {
            if key == 'x' && installed {
                confirm_delete(state, "/api/ocr/models".into(), "OCR models".into());
            } else if key == 'd' || key == '\n' {
                simple_post(
                    client.clone(),
                    "/api/ocr/models/download",
                    json!({}),
                    "OCR model download started",
                    tx.clone(),
                );
            }
        }
        RowAction::ProfileAction { id, name } => match key {
            '\n' => {
                state.modal = Modal::TextPrompt {
                    title: format!("API Key for {name} (OS Keyring, empty clears)"),
                    masked: true,
                    input: TextInput::default(),
                    action: PromptAction::SaveProfileCredential { profile_id: id },
                };
            }
            'd' => {
                let c = client.clone();
                let t = tx.clone();
                tokio::spawn(async move {
                    match c
                        .post_json(&format!("/api/profile/{id}/test"), &json!({}))
                        .await
                    {
                        Ok(res) => {
                            let ok = res.get("ok").and_then(Value::as_bool).unwrap_or(false);
                            let ms = res.get("latency_ms").and_then(Value::as_u64).unwrap_or(0);
                            let verdict = if ok { "OK" } else { "FAILED" };
                            let _ = t
                                .send(AsyncEvent::Toast(
                                    format!("{name} test: {verdict} ({ms} ms)"),
                                    !ok,
                                ))
                                .await;
                        }
                        Err(e) => {
                            let _ = t.send(AsyncEvent::Toast(e, true)).await;
                        }
                    }
                });
            }
            'a' => {
                let c = client.clone();
                let t = tx.clone();
                tokio::spawn(async move {
                    match c
                        .put_json("/api/asr/active", &json!({ "profile_id": id }))
                        .await
                    {
                        Ok(_) => {
                            let _ = t
                                .send(AsyncEvent::Toast(
                                    format!("Active ASR profile: {name}"),
                                    false,
                                ))
                                .await;
                            spawn_settings_refresh(c, t);
                        }
                        Err(e) => {
                            let _ = t.send(AsyncEvent::Toast(e, true)).await;
                        }
                    }
                });
            }
            _ => {}
        },
        RowAction::TestOsc => {
            if key == 'd' {
                simple_post(
                    client.clone(),
                    "/api/osc/test",
                    json!({}),
                    "Sent OSC test message",
                    tx.clone(),
                );
            } else if key == '\n' || key == ' ' {
                toggle_setting_bool("/osc/enabled", client, tx);
            }
        }
        RowAction::ServiceToggle {
            ptr,
            token_path,
            label,
            secondary,
        } => match key {
            '\n' | ' ' => toggle_setting_bool(ptr, client, tx),
            't' => {
                state.modal = Modal::TextPrompt {
                    title: format!("{label} Token (OS Keyring, empty clears)"),
                    masked: true,
                    input: TextInput::default(),
                    action: PromptAction::SaveServiceToken {
                        path: token_path,
                        label,
                    },
                };
            }
            'd' => match secondary {
                ServiceSecondary::LanPin => {
                    let c = client.clone();
                    let t = tx.clone();
                    tokio::spawn(async move {
                        match c.post_json("/api/lan-server/pair-pin", &json!({})).await {
                            Ok(res) => {
                                let pin = res.get("pin").and_then(Value::as_str).unwrap_or("-");
                                let _ = t
                                    .send(AsyncEvent::Toast(
                                        format!("LAN Pairing PIN: {pin}"),
                                        false,
                                    ))
                                    .await;
                                let _ = t.send(AsyncEvent::LanPairPin(res)).await;
                            }
                            Err(e) => {
                                let _ = t.send(AsyncEvent::Toast(e, true)).await;
                            }
                        }
                    });
                }
                ServiceSecondary::TestVrcx => {
                    simple_post(
                        client.clone(),
                        "/api/vrcx/test",
                        json!({}),
                        "VRCX connection OK",
                        tx.clone(),
                    );
                }
                ServiceSecondary::None => {}
            },
            _ => {}
        },
        RowAction::ResetLanDisplayAuth => {
            if key == 'd' {
                simple_post(
                    client.clone(),
                    "/api/lan-display/reset-auth",
                    json!({}),
                    "Rotated LAN Display access code",
                    tx.clone(),
                );
            } else if key == '\n' || key == ' ' {
                toggle_setting_bool("/lan_display/enabled", client, tx);
            }
        }
        _ => {}
    }
}

/// Writes `value` at a JSON pointer, creating missing intermediate objects.
fn set_json_ptr(root: &mut Value, ptr: &str, value: Value) {
    let mut keys: Vec<&str> = ptr.split('/').skip(1).collect();
    let Some(last) = keys.pop() else {
        return;
    };
    let mut cur = root;
    for key in keys {
        if cur.is_null() {
            *cur = json!({});
        }
        let Some(obj) = cur.as_object_mut() else {
            return;
        };
        cur = obj.entry(key).or_insert(Value::Null);
    }
    if cur.is_null() {
        *cur = json!({});
    }
    if let Some(obj) = cur.as_object_mut() {
        obj.insert(last.to_owned(), value);
    }
}

fn toggle_setting_bool(ptr: &'static str, client: &CoreApiClient, tx: &mpsc::Sender<AsyncEvent>) {
    mutate_settings(client.clone(), tx.clone(), move |cfg| {
        let next = !cfg.pointer(ptr).and_then(Value::as_bool).unwrap_or(false);
        set_json_ptr(cfg, ptr, json!(next));
    });
}

fn mutate_settings(
    client: CoreApiClient,
    tx: mpsc::Sender<AsyncEvent>,
    mutate: impl FnOnce(&mut Value) + Send + 'static,
) {
    static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    tokio::spawn(async move {
        let _guard = LOCK
            .get_or_init(|| tokio::sync::Mutex::new(()))
            .lock()
            .await;
        let mut updated = match client.get_json("/api/settings").await {
            Ok(v) => v,
            Err(e) => {
                let _ = tx.send(AsyncEvent::Toast(e, true)).await;
                return;
            }
        };
        mutate(&mut updated);
        match client.put_json("/api/settings", &updated).await {
            Ok(saved) => {
                let _ = tx.send(AsyncEvent::Settings(saved)).await;
                let _ = tx
                    .send(AsyncEvent::Toast("Settings saved".into(), false))
                    .await;
                spawn_settings_refresh(client, tx);
            }
            Err(e) => {
                let _ = tx.send(AsyncEvent::Toast(e, true)).await;
            }
        }
    });
}

fn simple_post(
    client: CoreApiClient,
    path: impl Into<String>,
    body: Value,
    ok_msg: impl Into<String>,
    tx: mpsc::Sender<AsyncEvent>,
) {
    let path = path.into();
    let ok_msg = ok_msg.into();
    tokio::spawn(async move {
        match client.post_json(&path, &body).await {
            Ok(_) => {
                let _ = tx.send(AsyncEvent::Toast(ok_msg, false)).await;
                spawn_settings_refresh(client, tx);
            }
            Err(e) => {
                let _ = tx.send(AsyncEvent::Toast(e, true)).await;
            }
        }
    });
}

pub fn simple_delete(
    client: CoreApiClient,
    path: String,
    ok_msg: String,
    tx: mpsc::Sender<AsyncEvent>,
) {
    tokio::spawn(async move {
        match client.delete_json(&path).await {
            Ok(_) => {
                let _ = tx.send(AsyncEvent::Toast(ok_msg, false)).await;
                spawn_settings_refresh(client, tx);
            }
            Err(e) => {
                let _ = tx.send(AsyncEvent::Toast(e, true)).await;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_json_ptr_creates_missing_objects() {
        let mut cfg = json!({ "osc": { "port": 9000 } });
        set_json_ptr(&mut cfg, "/osc/enabled", json!(true));
        set_json_ptr(&mut cfg, "/ruby/languages/ja/script", json!("katakana"));
        assert_eq!(cfg["osc"], json!({ "port": 9000, "enabled": true }));
        assert_eq!(cfg["ruby"]["languages"]["ja"]["script"], "katakana");
    }
}
