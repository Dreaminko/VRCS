use serde::{Deserialize, Serialize};

use super::ocr_status::ProgressView;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prompt {
    pub request_id: u32,
    pub title: String,
    pub intro: String,
    pub sections: Vec<Section>,
    pub remaining_seconds: u32,
    pub reading_status: String,
    pub confirm: String,
    pub cancel: String,
    pub previous: String,
    pub next: String,
    pub scroll_hint: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Section {
    pub title: String,
    pub paragraphs: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct View {
    pub notice: Option<Prompt>,
    pub progress: Option<ProgressView>,
}

#[cfg(any(windows, linux_vr, test))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Decision {
    pub owner_epoch: u32,
    pub request_id: u32,
    pub accepted: bool,
}

#[cfg(any(windows, linux_vr, test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Cancel,
    Confirm,
    Previous,
    Next,
}
