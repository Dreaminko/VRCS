use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct WristLabels(BTreeMap<String, String>);

impl Default for WristLabels {
    fn default() -> Self {
        let labels: BTreeMap<String, String> = serde_json::from_str(include_str!(concat!(
            env!("OUT_DIR"),
            "/wrist_labels_en.json"
        )))
        .expect("valid embedded wrist labels");
        Self(labels)
    }
}

#[cfg(windows)]
impl WristLabels {
    pub fn text<'a>(&'a self, key: &'a str) -> &'a str {
        self.0
            .get(key)
            .filter(|text| !text.is_empty())
            .map(String::as_str)
            .unwrap_or(key)
    }
}
