//! Shared reactive TUI state synchronized with Core HTTP + WebSocket events.

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::task::AbortHandle;

use super::text::TextInput;

const MAX_SUBTITLES: usize = 500;
const MAX_LOGS: usize = 500;
pub const MAX_RUBY_CACHE: usize = 1_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Live,
    Learning,
    Automations,
    Settings,
    Diagnostics,
}

impl Tab {
    pub const ALL: [Self; 5] = [
        Self::Live,
        Self::Learning,
        Self::Automations,
        Self::Settings,
        Self::Diagnostics,
    ];

    pub fn index(self) -> usize {
        match self {
            Self::Live => 0,
            Self::Learning => 1,
            Self::Automations => 2,
            Self::Settings => 3,
            Self::Diagnostics => 4,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Live => "1:Live",
            Self::Learning => "2:Learning",
            Self::Automations => "3:Automations",
            Self::Settings => "4:Settings",
            Self::Diagnostics => "5:Diagnostics",
        }
    }

    pub fn from_number(n: u8) -> Option<Self> {
        match n {
            1 => Some(Self::Live),
            2 => Some(Self::Learning),
            3 => Some(Self::Automations),
            4 => Some(Self::Settings),
            5 => Some(Self::Diagnostics),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceFilter {
    All,
    Speaker,
    Microphone,
    Chatbox,
    RemoteChatbox,
}

impl SourceFilter {
    pub fn next(self) -> Self {
        match self {
            Self::All => Self::Speaker,
            Self::Speaker => Self::Microphone,
            Self::Microphone => Self::Chatbox,
            Self::Chatbox => Self::RemoteChatbox,
            Self::RemoteChatbox => Self::All,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Speaker => "Speaker",
            Self::Microphone => "Mic",
            Self::Chatbox => "Chatbox",
            Self::RemoteChatbox => "VRC Chatbox",
        }
    }

    pub fn matches(self, source: &str) -> bool {
        match self {
            Self::All => true,
            Self::Speaker => source == "speaker",
            Self::Microphone => source == "microphone",
            Self::Chatbox => source == "chatbox",
            Self::RemoteChatbox => source == "vrchat_chatbox",
        }
    }
}

#[derive(Debug, Clone)]
pub struct TranslationEntry {
    pub target_language: String,
    pub text: String,
    pub streaming: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SubtitleEntry {
    pub id: Option<i64>,
    pub conversation_id: Option<String>,
    pub source: String,
    pub speaker_label: Option<String>,
    pub language: Option<String>,
    pub text: String,
    pub created_at: String,
    pub translations: Vec<TranslationEntry>,
}

impl SubtitleEntry {
    pub fn from_json(v: &Value) -> Self {
        let id = v.get("id").and_then(Value::as_i64);
        let conversation_id = v
            .get("conversation_id")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let source = v
            .get("source")
            .and_then(Value::as_str)
            .unwrap_or("speaker")
            .to_owned();
        let speaker_label = v.get("speaker").and_then(speaker_name_from_json);
        let language = v
            .get("language")
            .and_then(Value::as_str)
            .or_else(|| v.get("detected_language").and_then(Value::as_str))
            .map(str::to_owned);
        let text = v
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let created_at = v
            .get("created_at")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let translations = v
            .get("translations")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        let text = item.get("text").and_then(Value::as_str)?.to_owned();
                        let target_language = item
                            .get("target_language")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned();
                        Some(TranslationEntry {
                            target_language,
                            text,
                            streaming: false,
                            error: None,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Self {
            id,
            conversation_id,
            source,
            speaker_label,
            language,
            text,
            created_at,
            translations,
        }
    }

    /// Local `HH:MM:SS` for an ISO-8601 `created_at`; UTC (`...Z`) values are shifted by
    /// the Core host's UTC offset.
    pub fn local_time(&self, utc_offset_secs: i32) -> String {
        let Some(hms) = self.created_at.split('T').nth(1).and_then(|r| r.get(..8)) else {
            return "--:--:--".into();
        };
        let mut parts = hms.split(':').map(str::parse::<i64>);
        let (Some(Ok(h)), Some(Ok(m)), Some(Ok(s))) = (parts.next(), parts.next(), parts.next())
        else {
            return hms.to_owned();
        };
        let offset = if self.created_at.ends_with('Z') {
            i64::from(utc_offset_secs)
        } else {
            0
        };
        let secs = (h * 3600 + m * 60 + s + offset).rem_euclid(86_400);
        format!("{:02}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
    }
}

pub fn speaker_name_from_json(speaker: &Value) -> Option<String> {
    if let Some(name) = speaker
        .get("display_name")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
    {
        return Some(name.to_owned());
    }
    if let Some(idx) = speaker.get("index").and_then(Value::as_u64) {
        return Some(format!("Player #{idx}"));
    }
    speaker.get("id").and_then(Value::as_str).map(str::to_owned)
}

#[derive(Debug, Clone)]
pub struct PartialEntry {
    pub utterance_id: String,
    pub source: String,
    pub speaker_label: Option<String>,
    pub language: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct LiveTranslationEntry {
    pub source: String,
    pub target_language: String,
    pub text: String,
    pub translation: String,
}

#[derive(Debug, Clone)]
pub struct ConversationSummary {
    pub id: String,
    pub title: String,
    pub active: bool,
    pub subtitle_count: u64,
}

impl ConversationSummary {
    pub fn from_json(v: &Value) -> Option<Self> {
        let id = v.get("id").and_then(Value::as_str)?.to_owned();
        let title = v
            .get("custom_title")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                v.get("generated_title")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
            })
            .or_else(|| {
                v.get("title")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
            })
            .or_else(|| {
                v.get("world_name")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
            })
            .map(str::to_owned)
            .unwrap_or_else(|| id.chars().take(12).collect());
        let active = v.get("active").and_then(Value::as_bool).unwrap_or(false);
        let subtitle_count = v.get("subtitle_count").and_then(Value::as_u64).unwrap_or(0);
        Some(Self {
            id,
            title,
            active,
            subtitle_count,
        })
    }
}

#[derive(Debug, Clone, Default)]
pub struct AudioMeter {
    pub rms_dbfs: f32,
    pub speech: bool,
    pub updated_at: Option<Instant>,
}

impl AudioMeter {
    pub fn is_fresh(&self) -> bool {
        self.updated_at
            .is_some_and(|t| t.elapsed() < Duration::from_secs(2))
    }
}

#[derive(Debug, Clone)]
pub struct LogLine {
    pub seq: u64,
    pub level: String,
    pub line: String,
}

#[derive(Debug, Clone)]
pub struct Toast {
    pub text: String,
    pub is_error: bool,
    pub expires_at: Instant,
}

#[derive(Debug, Clone)]
pub enum PromptAction {
    SaveProfileCredential {
        profile_id: String,
    },
    SaveServiceToken {
        path: &'static str,
        label: &'static str,
    },
    RenameConversation {
        conversation_id: String,
    },
}

#[derive(Debug, Clone)]
pub enum ConfirmAction {
    Quit,
    Delete { path: String, ok_msg: String },
    SubmitPrompt { action: PromptAction, value: String },
}

/// One choice of a settings picker: the JSON-pointer patches applied when chosen.
#[derive(Debug, Clone)]
pub struct PickerOption {
    pub label: String,
    pub patch: Vec<(&'static str, Value)>,
    pub current: bool,
}

#[derive(Debug, Clone)]
pub struct SearchAiModal {
    pub input: TextInput,
    pub ai_mode: bool,
    pub last_query: String,
    pub hits: Vec<Value>,
    pub selected: usize,
    pub ai_stage: String,
    pub ai_reply: String,
    pub ai_plan: Option<Value>,
    pub streaming: bool,
    pub error: Option<String>,
}

impl SearchAiModal {
    pub fn new(ai_mode: bool) -> Self {
        Self {
            input: TextInput::default(),
            ai_mode,
            last_query: String::new(),
            hits: Vec::new(),
            selected: 0,
            ai_stage: String::new(),
            ai_reply: String::new(),
            ai_plan: None,
            streaming: false,
            error: None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Modal {
    None,
    Help {
        scroll: u16,
    },
    PresetPicker {
        selected: usize,
    },
    SearchAi(SearchAiModal),
    TextPrompt {
        title: String,
        masked: bool,
        input: TextInput,
        action: PromptAction,
    },
    Confirm {
        message: String,
        action: ConfirmAction,
    },
    Picker {
        title: String,
        options: Vec<PickerOption>,
        selected: usize,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveFocus {
    Subtitles,
    Sidebar,
    Chatbox,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsCategory {
    Audio,
    Recognition,
    Translation,
    Profiles,
    Integrations,
}

impl SettingsCategory {
    pub const ALL: [Self; 5] = [
        Self::Audio,
        Self::Recognition,
        Self::Translation,
        Self::Profiles,
        Self::Integrations,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Audio => "Audio & Capture",
            Self::Recognition => "ASR & Local Qwen",
            Self::Translation => "Translation & Models",
            Self::Profiles => "API Profiles & Keys",
            Self::Integrations => "OSC, MCP & LAN",
        }
    }
}

pub struct AppState {
    pub mode_label: String,
    pub http_url: String,
    pub version: String,
    pub compact: bool,
    pub ws_connected: bool,
    pub mouse_captured: bool,
    pub tab: Tab,
    pub modal: Modal,
    pub toast: Option<Toast>,
    pub should_quit: bool,

    // Health & live telemetry
    pub health: Value,
    pub capabilities: Value,
    pub capture_running: bool,
    pub network_running: bool,
    pub speaker_meter: AudioMeter,
    pub mic_meter: AudioMeter,
    pub vrchat_muted: Option<bool>,
    pub room_world: Option<String>,
    pub active_preset_name: Option<String>,
    pub lan_active_requests: usize,
    pub utc_offset_secs: i32,
    // Live view
    pub live_focus: LiveFocus,
    pub show_sidebar: bool,
    pub conversations: Vec<ConversationSummary>,
    pub selected_conv_idx: usize,
    pub active_conv_id: Option<String>,
    pub opened_conv_id: Option<String>,
    pub subtitles: VecDeque<SubtitleEntry>,
    pub selected_subtitle_idx: Option<usize>,
    pub follow_bottom: bool,
    pub source_filter: SourceFilter,
    pub partials: BTreeMap<String, PartialEntry>,
    pub live_translations: BTreeMap<String, LiveTranslationEntry>,
    pub ruby_cache: HashMap<String, Option<String>>,
    pub ruby_cache_order: VecDeque<String>,
    pub ruby_pending: std::collections::HashSet<String>,
    pub ruby_epoch: u64,
    pub chatbox_input: TextInput,
    pub chatbox_history: Vec<String>,
    pub chatbox_history_pos: Option<usize>,
    pub chatbox_preview: Option<String>,
    pub chatbox_send_mode: String,

    // Settings & Models
    pub settings: Value,
    pub settings_cat: SettingsCategory,
    pub settings_row: usize,
    pub audio_devices: Value,
    pub profiles: Vec<Value>,
    pub qwen_models: Vec<Value>,
    pub qwen_runtime: Value,
    pub plamo_status: Value,
    pub ruby_assets: Vec<Value>,
    pub ocr_models: Value,
    pub llama_status: Value,
    pub gpus: Value,
    pub glossaries: Vec<Value>,
    pub lan_server_status: Value,
    pub lan_display_status: Value,
    pub lan_pair_pin: Value,

    // Learning & Dictionary
    pub dict_input: TextInput,
    pub dict_focused: bool,
    pub dict_results: Vec<Value>,
    pub learning_items: Vec<Value>,
    pub selected_learning_idx: usize,
    pub learning_detail: Option<Value>,
    pub ai_stream_text: String,
    pub ai_streaming: bool,
    pub anki_status: Value,

    // Scrollable detail pane shared by Learning and Automations (Tab toggles focus)
    pub detail_focus: bool,
    pub detail_scroll: u16,
    pub detail_max_scroll: Cell<u16>,
    // Automations
    pub automations: Vec<Value>,
    pub automations_paused: bool,
    pub selected_auto_idx: usize,
    pub auto_runs: Vec<Value>,
    pub auto_ai_input: TextInput,
    pub auto_ai_focused: bool,
    pub auto_ai_messages: Vec<Value>,

    // Diagnostics & Logs
    pub logs: Vec<LogLine>,
    pub latest_log_seq: u64,
    pub log_level_filter: String,
    pub storage_stats: Value,
    pub log_scroll: usize,
    pub log_max_scroll: Cell<usize>,

    // Terminal size cache (updated on draw / Resize events)
    pub terminal_size: Cell<(u16, u16)>,

    // Async request sequencing & cancellation
    pub next_request_id: u64,
    pub chatbox_preview_req_id: u64,
    pub subtitles_req_id: u64,
    pub search_ai_req_id: u64,
    pub dict_lookup_req_id: u64,
    pub learning_detail_req_id: u64,
    pub learning_ai_req_id: u64,
    pub automation_runs_req_id: u64,
    pub chatbox_preview_abort: Option<AbortHandle>,
    pub command_ai_abort: Option<AbortHandle>,
    pub learning_ai_abort: Option<AbortHandle>,
}

impl AppState {
    pub fn new(mode_label: String, http_url: String, compact: bool) -> Self {
        Self {
            mode_label,
            http_url,
            version: env!("CARGO_PKG_VERSION").to_owned(),
            compact,
            ws_connected: false,
            mouse_captured: false,
            tab: Tab::Live,
            modal: Modal::None,
            toast: None,
            should_quit: false,
            health: Value::Null,
            capabilities: Value::Null,
            capture_running: false,
            network_running: false,
            speaker_meter: AudioMeter::default(),
            mic_meter: AudioMeter::default(),
            vrchat_muted: None,
            room_world: None,
            active_preset_name: None,
            lan_active_requests: 0,
            utc_offset_secs: 0,
            live_focus: LiveFocus::Subtitles,
            show_sidebar: !compact,
            conversations: Vec::new(),
            selected_conv_idx: 0,
            active_conv_id: None,
            opened_conv_id: None,
            subtitles: VecDeque::new(),
            selected_subtitle_idx: None,
            follow_bottom: true,
            source_filter: SourceFilter::All,
            partials: BTreeMap::new(),
            live_translations: BTreeMap::new(),
            ruby_cache: HashMap::new(),
            ruby_cache_order: VecDeque::new(),
            ruby_pending: std::collections::HashSet::new(),
            ruby_epoch: 0,
            chatbox_input: TextInput::default(),
            chatbox_history: Vec::new(),
            chatbox_history_pos: None,
            chatbox_preview: None,
            chatbox_send_mode: "bilingual".into(),
            settings: Value::Null,
            settings_cat: SettingsCategory::Audio,
            settings_row: 0,
            audio_devices: Value::Null,
            profiles: Vec::new(),
            qwen_models: Vec::new(),
            qwen_runtime: Value::Null,
            plamo_status: Value::Null,
            ruby_assets: Vec::new(),
            ocr_models: Value::Null,
            llama_status: Value::Null,
            gpus: Value::Null,
            glossaries: Vec::new(),
            lan_server_status: Value::Null,
            lan_display_status: Value::Null,
            lan_pair_pin: Value::Null,
            dict_input: TextInput::default(),
            dict_focused: false,
            dict_results: Vec::new(),
            learning_items: Vec::new(),
            selected_learning_idx: 0,
            learning_detail: None,
            ai_stream_text: String::new(),
            ai_streaming: false,
            anki_status: Value::Null,
            detail_focus: false,
            detail_scroll: 0,
            detail_max_scroll: Cell::new(0),
            automations: Vec::new(),
            automations_paused: false,
            selected_auto_idx: 0,
            auto_runs: Vec::new(),
            auto_ai_input: TextInput::default(),
            auto_ai_focused: false,
            auto_ai_messages: Vec::new(),
            logs: Vec::new(),
            latest_log_seq: 0,
            log_level_filter: "ALL".into(),
            storage_stats: Value::Null,
            log_scroll: 0,
            log_max_scroll: Cell::new(0),
            terminal_size: Cell::new((80, 24)),
            next_request_id: 0,
            chatbox_preview_req_id: 0,
            subtitles_req_id: 0,
            search_ai_req_id: 0,
            dict_lookup_req_id: 0,
            learning_detail_req_id: 0,
            learning_ai_req_id: 0,
            automation_runs_req_id: 0,
            chatbox_preview_abort: None,
            command_ai_abort: None,
            learning_ai_abort: None,
        }
    }

    pub fn next_request_id(&mut self) -> u64 {
        self.next_request_id = self.next_request_id.wrapping_add(1).max(1);
        self.next_request_id
    }

    pub fn begin_chatbox_preview_request(&mut self) -> u64 {
        if let Some(handle) = self.chatbox_preview_abort.take() {
            handle.abort();
        }
        let id = self.next_request_id();
        self.chatbox_preview_req_id = id;
        id
    }

    pub fn begin_subtitles_request(&mut self) -> u64 {
        let id = self.next_request_id();
        self.subtitles_req_id = id;
        id
    }

    pub fn begin_search_ai_request(&mut self) -> u64 {
        if let Some(handle) = self.command_ai_abort.take() {
            handle.abort();
        }
        let id = self.next_request_id();
        self.search_ai_req_id = id;
        id
    }

    pub fn abort_command_ai(&mut self) {
        if let Some(handle) = self.command_ai_abort.take() {
            handle.abort();
        }
        self.search_ai_req_id = self.next_request_id();
        if let Modal::SearchAi(m) = &mut self.modal {
            m.streaming = false;
        }
    }

    pub fn begin_dict_lookup_request(&mut self) -> u64 {
        let id = self.next_request_id();
        self.dict_lookup_req_id = id;
        id
    }

    pub fn begin_learning_detail_request(&mut self) -> u64 {
        let id = self.next_request_id();
        self.learning_detail_req_id = id;
        id
    }

    pub fn begin_learning_ai_request(&mut self) -> u64 {
        if let Some(handle) = self.learning_ai_abort.take() {
            handle.abort();
        }
        let id = self.next_request_id();
        self.learning_ai_req_id = id;
        id
    }

    pub fn abort_learning_ai(&mut self) {
        if let Some(handle) = self.learning_ai_abort.take() {
            handle.abort();
        }
        self.ai_streaming = false;
        self.learning_ai_req_id = self.next_request_id();
    }

    pub fn begin_automation_runs_request(&mut self) -> u64 {
        let id = self.next_request_id();
        self.automation_runs_req_id = id;
        id
    }

    pub fn insert_ruby_cache(&mut self, key: String, value: Option<String>) {
        if self.ruby_cache.contains_key(&key)
            && let Some(pos) = self.ruby_cache_order.iter().position(|k| k == &key)
        {
            self.ruby_cache_order.remove(pos);
        }
        self.ruby_cache.insert(key.clone(), value);
        self.ruby_cache_order.push_back(key);
        while self.ruby_cache.len() > MAX_RUBY_CACHE {
            if let Some(oldest) = self.ruby_cache_order.pop_front() {
                self.ruby_cache.remove(&oldest);
            } else {
                break;
            }
        }
    }

    pub fn clear_ruby_cache(&mut self) {
        self.ruby_cache.clear();
        self.ruby_cache_order.clear();
        self.ruby_pending.clear();
        self.ruby_epoch = self.ruby_epoch.wrapping_add(1);
    }

    pub fn apply_settings(&mut self, settings: Value) {
        let prev_script = self
            .settings
            .pointer("/ruby/languages/ja/script")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let next_script = settings
            .pointer("/ruby/languages/ja/script")
            .and_then(Value::as_str)
            .map(str::to_owned);
        self.settings = settings;
        if prev_script != next_script {
            self.clear_ruby_cache();
        }
    }

    pub fn set_toast(&mut self, text: impl Into<String>, is_error: bool) {
        self.toast = Some(Toast {
            text: text.into(),
            is_error,
            expires_at: Instant::now() + Duration::from_secs(if is_error { 6 } else { 3 }),
        });
    }

    pub fn clear_expired_toast(&mut self) {
        if self
            .toast
            .as_ref()
            .is_some_and(|t| Instant::now() >= t.expires_at)
        {
            self.toast = None;
        }
    }

    pub fn apply_health(&mut self, health: Value) {
        if let Some(v) = health.get("version").and_then(Value::as_str) {
            self.version = v.to_owned();
        }
        if let Some(offset) = health.get("utc_offset_seconds").and_then(Value::as_i64) {
            self.utc_offset_secs = offset as i32;
        }
        self.capture_running = health
            .get("capture_running")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        self.network_running = health
            .get("network_capture_running")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        self.vrchat_muted = health
            .pointer("/vrchat_mute_sync/muted")
            .and_then(Value::as_bool);
        self.room_world = health
            .pointer("/room_context/world_name")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned);
        self.active_preset_name = health
            .pointer("/language_session/preset_name")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned);
        self.health = health;
    }

    pub fn apply_catalog(&mut self, catalog: &Value) {
        let Some(items) = catalog.get("conversations").and_then(Value::as_array) else {
            return;
        };
        self.conversations = items
            .iter()
            .filter_map(ConversationSummary::from_json)
            .collect();
        self.active_conv_id = self
            .conversations
            .iter()
            .find(|c| c.active)
            .map(|c| c.id.clone());
        if self.opened_conv_id.is_none() {
            self.opened_conv_id = self
                .active_conv_id
                .clone()
                .or_else(|| self.conversations.first().map(|c| c.id.clone()));
        }
        if self.selected_conv_idx >= self.conversations.len() {
            self.selected_conv_idx = self.conversations.len().saturating_sub(1);
        }
    }

    pub fn set_subtitles(
        &mut self,
        conv_id: Option<String>,
        items: Vec<SubtitleEntry>,
        focus: Option<i64>,
    ) {
        self.opened_conv_id = conv_id;
        self.subtitles = VecDeque::from(items);
        if self.subtitles.len() > MAX_SUBTITLES {
            let drain = self.subtitles.len() - MAX_SUBTITLES;
            self.subtitles.drain(..drain);
        }
        let focused = focus.and_then(|id| self.subtitles.iter().position(|s| s.id == Some(id)));
        if focused.is_some() {
            self.source_filter = SourceFilter::All;
        }
        self.selected_subtitle_idx = focused.or_else(|| self.subtitles.len().checked_sub(1));
        self.follow_bottom = focused.is_none_or(|idx| idx + 1 == self.subtitles.len());
    }

    pub fn push_subtitle(&mut self, sub: SubtitleEntry) {
        if let Some(id) = sub.id
            && let Some(existing) = self.subtitles.iter_mut().find(|s| s.id == Some(id))
        {
            *existing = sub;
            return;
        }
        self.subtitles.push_back(sub);
        if self.subtitles.len() > MAX_SUBTITLES {
            self.subtitles.pop_front();
            if let Some(idx) = self.selected_subtitle_idx {
                self.selected_subtitle_idx = Some(idx.saturating_sub(1));
            }
        }
        if self.follow_bottom {
            self.selected_subtitle_idx = self.subtitles.len().checked_sub(1);
        }
    }

    pub fn filtered_subtitle_indices(&self) -> Vec<usize> {
        self.subtitles
            .iter()
            .enumerate()
            .filter(|(_, s)| self.source_filter.matches(&s.source))
            .map(|(idx, _)| idx)
            .collect()
    }

    pub fn selected_subtitle(&self) -> Option<&SubtitleEntry> {
        self.selected_subtitle_idx
            .and_then(|idx| self.subtitles.get(idx))
    }

    pub fn presets(&self) -> Vec<(String, String)> {
        self.settings
            .get("language_presets")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|p| {
                        let id = p.get("id").and_then(Value::as_str)?.to_owned();
                        let name = p
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or(&id)
                            .to_owned();
                        Some((id, name))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn ruby_enabled(&self) -> bool {
        self.settings
            .pointer("/ruby/enabled")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    pub fn append_logs(&mut self, entries: &[Value], latest_seq: u64) {
        if latest_seq > self.latest_log_seq {
            self.latest_log_seq = latest_seq;
        }
        for entry in entries {
            let Some(seq) = entry.get("seq").and_then(Value::as_u64) else {
                continue;
            };
            if self.logs.last().is_some_and(|last| last.seq >= seq) {
                continue;
            }
            let level = entry
                .get("level")
                .and_then(Value::as_str)
                .unwrap_or("INFO")
                .to_owned();
            let line = entry
                .get("line")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            self.logs.push(LogLine { seq, level, line });
        }
        if self.logs.len() > MAX_LOGS {
            let drain = self.logs.len() - MAX_LOGS;
            self.logs.drain(..drain);
        }
    }

    /// Returns `true` when the caller should trigger a resync (e.g. `resync_required` or `settings_updated`).
    pub fn apply_ws_frame(&mut self, frame: &Value) -> WsFollowup {
        let Some(kind) = frame.get("type").and_then(Value::as_str) else {
            return WsFollowup::None;
        };
        match kind {
            "connected" => {
                self.ws_connected = true;
            }
            "conversation_catalog" => {
                self.apply_catalog(frame);
            }
            "conversation_updated" => {
                if let Some(conv) = frame
                    .get("conversation")
                    .and_then(ConversationSummary::from_json)
                {
                    if let Some(slot) = self.conversations.iter_mut().find(|c| c.id == conv.id) {
                        *slot = conv;
                    } else {
                        self.conversations.insert(0, conv);
                    }
                }
            }
            "conversation_deleted" => {
                if let Some(id) = frame.get("conversation_id").and_then(Value::as_str) {
                    self.conversations.retain(|c| c.id != id);
                }
            }
            "audio_level" => {
                let source = frame.get("source").and_then(Value::as_str).unwrap_or("");
                let rms = frame
                    .get("rms_dbfs")
                    .and_then(Value::as_f64)
                    .unwrap_or(-60.0) as f32;
                let speech = frame
                    .get("speech")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let meter = AudioMeter {
                    rms_dbfs: rms,
                    speech,
                    updated_at: Some(Instant::now()),
                };
                if source == "microphone" {
                    self.mic_meter = meter;
                } else {
                    self.speaker_meter = meter;
                }
            }
            "vrchat_mute_status" => {
                self.vrchat_muted = frame.pointer("/status/muted").and_then(Value::as_bool);
            }
            "language_session_updated" => {
                self.active_preset_name = frame
                    .pointer("/language_session/preset_name")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                    .map(str::to_owned);
            }
            "lan_active_requests_updated" => {
                self.lan_active_requests = frame
                    .get("active_requests")
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as usize;
            }
            "lan_pairing_pin_updated" => {
                if let Some(st) = frame.get("status") {
                    self.lan_pair_pin = st.clone();
                }
            }
            "partial" => {
                if let Some(uid) = frame.get("utterance_id").and_then(Value::as_str) {
                    let source = frame
                        .get("source")
                        .and_then(Value::as_str)
                        .unwrap_or("speaker")
                        .to_owned();
                    let text = frame
                        .get("text")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    let language = frame
                        .get("language")
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    let speaker_label = frame.get("speaker").and_then(speaker_name_from_json);
                    if text.trim().is_empty() {
                        self.partials.remove(uid);
                    } else {
                        self.partials.insert(
                            uid.to_owned(),
                            PartialEntry {
                                utterance_id: uid.to_owned(),
                                source,
                                speaker_label,
                                language,
                                text,
                            },
                        );
                    }
                }
            }
            "live_translation_updated" => {
                if let Some(uid) = frame.get("utterance_id").and_then(Value::as_str) {
                    let source = frame
                        .get("source")
                        .and_then(Value::as_str)
                        .unwrap_or("speaker")
                        .to_owned();
                    let target_language = frame
                        .get("target_language")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    let text = frame
                        .pointer("/conversation_preview/text")
                        .and_then(Value::as_str)
                        .or_else(|| frame.get("text").and_then(Value::as_str))
                        .unwrap_or("")
                        .to_owned();
                    let translation = frame
                        .pointer("/conversation_preview/translation")
                        .and_then(Value::as_str)
                        .or_else(|| frame.get("translation").and_then(Value::as_str))
                        .unwrap_or("")
                        .to_owned();
                    self.live_translations.insert(
                        uid.to_owned(),
                        LiveTranslationEntry {
                            source,
                            target_language,
                            text,
                            translation,
                        },
                    );
                }
            }
            "recognition_cancelled" => {
                if let Some(uid) = frame.get("utterance_id").and_then(Value::as_str) {
                    self.partials.remove(uid);
                    self.live_translations.remove(uid);
                }
            }
            "recognition_reset" => {
                if let Some(source) = frame.get("source").and_then(Value::as_str) {
                    self.partials.retain(|_, p| p.source != source);
                    self.live_translations.retain(|_, l| l.source != source);
                } else {
                    self.partials.clear();
                    self.live_translations.clear();
                }
            }
            "failed" => {
                if let Some(uid) = frame.get("utterance_id").and_then(Value::as_str) {
                    self.partials.remove(uid);
                }
                let code = frame
                    .get("code")
                    .and_then(Value::as_str)
                    .unwrap_or("asr.failed");
                let detail = frame.get("detail").and_then(Value::as_str).unwrap_or("");
                self.set_toast(format!("{code}: {detail}"), true);
            }
            "subtitle" => {
                if let Some(uid) = frame.get("utterance_id").and_then(Value::as_str) {
                    self.partials.remove(uid);
                    self.live_translations.remove(uid);
                }
                if let Some(sub_val) = frame.get("subtitle") {
                    let sub = SubtitleEntry::from_json(sub_val);
                    let viewing_active = self.opened_conv_id == self.active_conv_id
                        || self.opened_conv_id.is_none()
                        || sub.conversation_id == self.opened_conv_id;
                    if viewing_active {
                        self.push_subtitle(sub);
                    }
                    return WsFollowup::MaybeAnnotateRuby;
                }
            }
            "translation_started" | "translation_partial" | "translation_failed" => {
                if let Some(sub_id) = frame.get("subtitle_id").and_then(Value::as_i64)
                    && let Some(sub) = self.subtitles.iter_mut().find(|s| s.id == Some(sub_id))
                {
                    let target = frame
                        .get("target_language")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    let entry = match sub
                        .translations
                        .iter_mut()
                        .find(|t| t.target_language == target)
                    {
                        Some(existing) => existing,
                        None => {
                            sub.translations.push(TranslationEntry {
                                target_language: target,
                                text: String::new(),
                                streaming: true,
                                error: None,
                            });
                            sub.translations.last_mut().expect("pushed entry")
                        }
                    };
                    match kind {
                        "translation_started" => {
                            entry.streaming = true;
                            entry.error = None;
                        }
                        "translation_partial" => {
                            entry.streaming = true;
                            if let Some(text) = frame.get("text").and_then(Value::as_str) {
                                entry.text = text.to_owned();
                            }
                        }
                        "translation_failed" => {
                            entry.streaming = false;
                            let code = frame.get("code").and_then(Value::as_str).unwrap_or("error");
                            entry.error = Some(code.to_owned());
                        }
                        _ => {}
                    }
                }
            }
            "translation_completed" => {
                if let Some(sub_id) = frame.get("subtitle_id").and_then(Value::as_i64)
                    && let Some(sub) = self.subtitles.iter_mut().find(|s| s.id == Some(sub_id))
                    && let Some(tr) = frame.get("translation")
                {
                    let target = tr
                        .get("target_language")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    let text = tr
                        .get("text")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    if let Some(existing) = sub
                        .translations
                        .iter_mut()
                        .find(|t| t.target_language == target)
                    {
                        existing.text = text;
                        existing.streaming = false;
                        existing.error = None;
                    } else {
                        sub.translations.push(TranslationEntry {
                            target_language: target,
                            text,
                            streaming: false,
                            error: None,
                        });
                    }
                }
            }
            "translations_replaced" => {
                if let Some(sub_id) = frame.get("subtitle_id").and_then(Value::as_i64)
                    && let Some(sub) = self.subtitles.iter_mut().find(|s| s.id == Some(sub_id))
                    && let Some(arr) = frame.get("translations").and_then(Value::as_array)
                {
                    sub.translations = arr
                        .iter()
                        .filter_map(|tr| {
                            Some(TranslationEntry {
                                target_language: tr
                                    .get("target_language")
                                    .and_then(Value::as_str)?
                                    .to_owned(),
                                text: tr.get("text").and_then(Value::as_str)?.to_owned(),
                                streaming: false,
                                error: None,
                            })
                        })
                        .collect();
                }
            }
            "settings_updated" => {
                let rev = frame
                    .get("revision")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                return WsFollowup::SettingsUpdated(rev);
            }
            "resync_required" => {
                return WsFollowup::ResyncAll;
            }
            "automation_executed" => {
                if let Some(name) = frame.pointer("/event/rule_name").and_then(Value::as_str) {
                    self.set_toast(format!("Automation ran: {name}"), false);
                }
            }
            _ => {}
        }
        WsFollowup::None
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum WsFollowup {
    None,
    SettingsUpdated(Option<String>),
    ResyncAll,
    MaybeAnnotateRuby,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn local_time_shifts_utc_timestamps_by_core_offset() {
        let mut sub = SubtitleEntry::from_json(&json!({
            "text": "hi",
            "created_at": "2026-12-30T20:15:42.123456Z"
        }));
        assert_eq!(sub.local_time(8 * 3600), "04:15:42");
        assert_eq!(sub.local_time(-5 * 3600), "15:15:42");
        sub.created_at = "2026-12-30T20:15:42+09:00".into();
        assert_eq!(sub.local_time(8 * 3600), "20:15:42");
    }

    #[test]
    fn ws_lifecycle_partial_final_and_translation_merge_cleanly() {
        let mut st = AppState::new("STANDALONE".into(), "http://127.0.0.1:8766".into(), false);
        st.apply_ws_frame(&json!({
            "type": "partial",
            "utterance_id": "u1",
            "source": "speaker",
            "text": "hello...",
            "language": "en"
        }));
        assert_eq!(st.partials.len(), 1);

        st.apply_ws_frame(&json!({
            "type": "subtitle",
            "utterance_id": "u1",
            "subtitle": {
                "id": 42,
                "source": "speaker",
                "text": "hello world",
                "language": "en",
                "created_at": "2026-12-30T12:00:00Z",
                "translations": []
            }
        }));
        assert!(st.partials.is_empty());
        assert_eq!(st.subtitles.len(), 1);

        st.apply_ws_frame(&json!({
            "type": "translation_completed",
            "subtitle_id": 42,
            "translation": { "target_language": "zh-Hans", "text": "你好世界" }
        }));
        assert_eq!(st.subtitles[0].translations.len(), 1);
        assert_eq!(st.subtitles[0].translations[0].text, "你好世界");
    }

    #[test]
    fn push_subtitle_eviction_keeps_selection_synced() {
        let mut st = AppState::new("STANDALONE".into(), "http://127.0.0.1:8766".into(), false);
        for i in 0..MAX_SUBTITLES {
            st.push_subtitle(SubtitleEntry::from_json(&json!({
                "id": i as i64,
                "source": "speaker",
                "text": format!("line-{i}"),
                "created_at": "2026-12-30T12:00:00Z",
            })));
        }
        st.follow_bottom = false;
        st.selected_subtitle_idx = Some(10);
        assert_eq!(st.selected_subtitle().unwrap().id, Some(10));

        st.push_subtitle(SubtitleEntry::from_json(&json!({
            "id": MAX_SUBTITLES as i64,
            "source": "speaker",
            "text": "new-line",
            "created_at": "2026-12-30T12:00:01Z",
        })));
        assert_eq!(st.subtitles.len(), MAX_SUBTITLES);
        assert_eq!(st.selected_subtitle_idx, Some(9));
        assert_eq!(st.selected_subtitle().unwrap().id, Some(10));

        // When index 0 is selected and evicted, saturating_sub keeps it at 0 without underflow.
        st.selected_subtitle_idx = Some(0);
        st.push_subtitle(SubtitleEntry::from_json(&json!({
            "id": (MAX_SUBTITLES + 1) as i64,
            "source": "speaker",
            "text": "another-line",
            "created_at": "2026-12-30T12:00:02Z",
        })));
        assert_eq!(st.selected_subtitle_idx, Some(0));
    }

    #[test]
    fn ruby_cache_is_bounded_stores_none_and_clears_on_ja_script_change() {
        let mut st = AppState::new("STANDALONE".into(), "http://127.0.0.1:8766".into(), false);
        st.apply_settings(
            json!({ "ruby": { "enabled": true, "languages": { "ja": { "script": "hiragana" } } } }),
        );

        for i in 0..(MAX_RUBY_CACHE + 50) {
            let val = if i % 2 == 0 {
                Some(format!("ruby-{i}"))
            } else {
                None
            };
            st.insert_ruby_cache(format!("key-{i}"), val);
        }
        assert_eq!(st.ruby_cache.len(), MAX_RUBY_CACHE);
        assert!(!st.ruby_cache.contains_key("key-0"));
        assert!(!st.ruby_cache.contains_key("key-49"));
        assert!(st.ruby_cache.contains_key("key-50"));
        assert_eq!(st.ruby_cache.get("key-51"), Some(&None));

        // Changing a different setting does not clear ruby_cache.
        let epoch_before = st.ruby_epoch;
        st.apply_settings(json!({
            "ruby": { "enabled": true, "languages": { "ja": { "script": "hiragana" } } },
            "other": 1
        }));
        assert_eq!(st.ruby_cache.len(), MAX_RUBY_CACHE);
        assert_eq!(st.ruby_epoch, epoch_before);

        // Changing /ruby/languages/ja/script clears ruby_cache and advances ruby_epoch.
        st.apply_settings(
            json!({ "ruby": { "enabled": true, "languages": { "ja": { "script": "katakana" } } } }),
        );
        assert!(st.ruby_cache.is_empty());
        assert!(st.ruby_cache_order.is_empty());
        assert_ne!(st.ruby_epoch, epoch_before);
    }

    #[test]
    fn conversation_summary_truncates_utf8_id_safely() {
        let summary = ConversationSummary::from_json(&json!({
            "id": "会話セッション識別子あいうえお",
            "active": true,
            "subtitle_count": 3
        }))
        .unwrap();
        assert_eq!(summary.title.chars().count(), 12);
        assert_eq!(summary.title, "会話セッション識別子あい");
    }
}
