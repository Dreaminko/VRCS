use serde::{Deserialize, Serialize};

pub const DEFAULT_PROFILE_TIMEOUT_MS: u64 = 8_000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApiProfile {
    pub id: String,
    pub name: String,
    pub provider: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tls_cert_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_mode: Option<String>,
    #[serde(default)]
    pub enabled_capabilities: Vec<String>,
    #[serde(default)]
    pub auth_mode: ApiAuthMode,
    #[serde(default)]
    pub is_local: bool,
    #[serde(default = "default_profile_timeout_ms")]
    pub timeout_ms: u64,
    #[serde(default)]
    pub headers: Vec<HttpHeaderConfig>,
}

impl Default for ApiProfile {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            provider: String::new(),
            region: None,
            workspace_id: None,
            base_url: None,
            tls_cert_sha256: None,
            thinking_mode: None,
            enabled_capabilities: Vec::new(),
            auth_mode: ApiAuthMode::Bearer,
            is_local: false,
            timeout_ms: DEFAULT_PROFILE_TIMEOUT_MS,
            headers: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApiAuthMode {
    #[default]
    Bearer,
    None,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HttpHeaderConfig {
    pub name: String,
    pub value: String,
}

fn default_profile_timeout_ms() -> u64 {
    DEFAULT_PROFILE_TIMEOUT_MS
}

impl ApiProfile {
    pub fn requires_api_key(&self) -> bool {
        self.auth_mode == ApiAuthMode::Bearer
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum ReasoningSetting {
    Effort(String),
    BudgetTokens(i64),
}

impl ReasoningSetting {
    pub fn validate(&self) -> Result<(), String> {
        match self {
            Self::Effort(value)
                if !value.is_empty()
                    && value.len() <= 32
                    && value.bytes().all(|byte| {
                        byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_'
                    }) =>
            {
                Ok(())
            }
            Self::BudgetTokens(value)
                if *value == -1 || (1..=i64::from(u32::MAX)).contains(value) =>
            {
                Ok(())
            }
            _ => Err("Invalid reasoning control value".into()),
        }
    }
}
