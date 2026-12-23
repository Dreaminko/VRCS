use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ProgressLabels(pub(super) BTreeMap<String, String>);

#[cfg(any(windows, test))]
impl ProgressLabels {
    pub(super) fn text<'a>(&'a self, key: &str, fallback: &'a str) -> &'a str {
        self.0
            .get(key)
            .filter(|text| !text.is_empty())
            .map(String::as_str)
            .unwrap_or(fallback)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Pending,
    Active,
    Complete,
    Skipped,
    Failed,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProgressTask {
    #[default]
    Ocr,
    Key,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgressView {
    #[serde(default)]
    pub task: ProgressTask,
    pub scan_id: u64,
    pub status: String,
    pub detail: String,
    pub elapsed_seconds: u64,
    pub stages: [Stage; 4],
    pub stage_labels: [String; 4],
    pub translation_fraction: Option<(usize, usize)>,
}

#[cfg(windows)]
pub fn failure_code(error: &str) -> &'static str {
    if error.contains("timed out") {
        "timeout"
    } else if error.contains("models are missing") {
        "models_missing"
    } else if error.contains("configuration changed") {
        "configuration_changed"
    } else if error.contains("tracking") || error.contains("pose") {
        "tracking_lost"
    } else if error.contains("position")
        || error.contains("scene")
        || error.contains("view changed")
    {
        "view_changed"
    } else if error.contains("network") || error.contains("download") {
        "network"
    } else if error.contains("model")
        || error.contains("recognition failed")
        || error.contains("detection failed")
    {
        "local_failed"
    } else {
        "unavailable"
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OcrState {
    Disabled,
    #[cfg(windows)]
    WaitingVr,
    #[cfg(windows)]
    Ready,
    #[cfg(windows)]
    Unbound,
    #[cfg(windows)]
    Selecting,
    #[cfg(windows)]
    Capturing,
    #[cfg(windows)]
    LoadingModel,
    #[cfg(windows)]
    Recognizing,
    #[cfg(windows)]
    Translating,
    #[cfg(windows)]
    Recognized,
    #[cfg(any(windows, test))]
    NoText,
    #[cfg(any(windows, test))]
    LowConfidence,
    #[cfg(any(windows, test))]
    SourceVisible,
    #[cfg(any(windows, test))]
    PartialVisible,
    #[cfg(any(windows, test))]
    TranslationFailed,
    #[cfg(any(windows, test))]
    TimedOut,
    #[cfg(any(windows, test))]
    Visible,
    #[cfg(any(windows, test))]
    Invalid,
    #[cfg(any(windows, test))]
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OcrStatus {
    pub state: OcrState,
    pub scan_id: u64,
    pub block_count: usize,
    pub controller_bound: bool,
    pub gesture_available: bool,
    pub layout_limited: bool,
    pub completed_translations: usize,
    pub failed_translations: usize,
    pub timed_out: bool,
    pub last_error_code: Option<String>,
    pub last_error: Option<String>,
    pub wrist_state: OcrWristState,
    pub wrist_error: Option<String>,
    pub progress: Option<ProgressView>,
    pub progress_error: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OcrWristState {
    #[default]
    Hidden,
    #[cfg(windows)]
    Visible,
    #[cfg(windows)]
    DeviceUnavailable,
    #[cfg(windows)]
    Error,
}

impl Default for OcrStatus {
    fn default() -> Self {
        Self {
            state: OcrState::Disabled,
            scan_id: 0,
            block_count: 0,
            controller_bound: false,
            gesture_available: false,
            layout_limited: false,
            completed_translations: 0,
            failed_translations: 0,
            timed_out: false,
            last_error_code: None,
            last_error: None,
            wrist_state: OcrWristState::Hidden,
            wrist_error: None,
            progress: None,
            progress_error: None,
        }
    }
}
