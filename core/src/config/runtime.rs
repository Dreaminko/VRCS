use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LocalInferenceConfig {
    pub gpu_preference: String,
}

impl Default for LocalInferenceConfig {
    fn default() -> Self {
        Self {
            gpu_preference: "auto".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ServerConfig {
    #[serde(default = "default_host")]
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StorageConfig {
    #[serde(default = "default_database_path")]
    pub database_path: String,
    #[serde(default = "default_model_directory")]
    pub model_directory: String,
    #[serde(default = "default_history_max_bytes")]
    pub subtitle_history_max_bytes: u64,
    #[serde(default)]
    pub model_download_source: ModelDownloadSource,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelDownloadSource {
    #[default]
    Auto,
    Official,
    #[serde(alias = "modelscope")]
    Mirror,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExternalApiConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_external_api_host")]
    pub host: String,
    #[serde(default = "default_external_api_port")]
    pub port: u16,
    #[serde(default)]
    pub require_token: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct McpPermissionsConfig {
    pub allow_read: bool,
    pub allow_learning_write: bool,
    pub allow_automation_write: bool,
    pub allow_chatbox_send: bool,
    pub allow_runtime_control: bool,
    pub allow_settings_write: bool,
}

impl Default for McpPermissionsConfig {
    fn default() -> Self {
        Self {
            allow_read: true,
            allow_learning_write: true,
            allow_automation_write: false,
            allow_chatbox_send: false,
            allow_runtime_control: false,
            allow_settings_write: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct McpConfig {
    pub enabled: bool,
    pub host: String,
    pub port: u16,
    pub require_token: bool,
    pub permissions: McpPermissionsConfig,
}

impl Default for McpConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            host: default_external_api_host(),
            port: default_mcp_port(),
            require_token: true,
            permissions: McpPermissionsConfig::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LanServerExportsConfig {
    pub asr_qwen: bool,
    pub translation_plamo: bool,
    pub llm_llama: bool,
}

impl Default for LanServerExportsConfig {
    fn default() -> Self {
        Self {
            asr_qwen: true,
            translation_plamo: true,
            llm_llama: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LanServerConfig {
    pub enabled: bool,
    pub host: String,
    pub port: u16,
    pub node_name: String,
    pub mdns_enabled: bool,
    pub allow_private_networks_only: bool,
    pub exports: LanServerExportsConfig,
}

impl Default for LanServerConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            host: default_lan_server_host(),
            port: default_lan_server_port(),
            node_name: String::new(),
            mdns_enabled: true,
            allow_private_networks_only: true,
            exports: LanServerExportsConfig::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LanDisplayPermissionsConfig {
    pub allow_chatbox_send: bool,
    pub allow_translation_control: bool,
}

impl Default for LanDisplayPermissionsConfig {
    fn default() -> Self {
        Self {
            allow_chatbox_send: true,
            allow_translation_control: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LanDisplayConfig {
    pub enabled: bool,
    pub host: String,
    pub port: u16,
    pub require_auth: bool,
    pub allow_private_networks_only: bool,
    pub show_partials: bool,
    pub show_translation_partials: bool,
    pub include_speaker: bool,
    pub include_microphone: bool,
    pub include_chatbox: bool,
    pub history_limit: u16,
    pub permissions: LanDisplayPermissionsConfig,
}

impl Default for LanDisplayConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            host: default_lan_server_host(),
            port: default_lan_display_port(),
            require_auth: true,
            allow_private_networks_only: true,
            show_partials: true,
            show_translation_partials: true,
            include_speaker: true,
            include_microphone: true,
            include_chatbox: true,
            history_limit: default_lan_display_history_limit(),
            permissions: LanDisplayPermissionsConfig::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VrcxConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_vrcx_port")]
    pub port: u16,
    #[serde(default)]
    pub include_in_llm_context: bool,
    #[serde(default)]
    pub include_in_asr_context: bool,
}

fn default_host() -> String {
    "127.0.0.1".into()
}

fn default_port() -> u16 {
    8766
}

fn default_external_api_host() -> String {
    "127.0.0.1".into()
}

fn default_external_api_port() -> u16 {
    8767
}

fn default_mcp_port() -> u16 {
    8768
}

fn default_lan_server_host() -> String {
    "0.0.0.0".into()
}

fn default_lan_server_port() -> u16 {
    8769
}

fn default_lan_display_port() -> u16 {
    8770
}

fn default_lan_display_history_limit() -> u16 {
    100
}

fn default_vrcx_port() -> u16 {
    8799
}

fn default_database_path() -> String {
    "data/vrcs.db".into()
}

fn default_model_directory() -> String {
    "models/asr".into()
}

pub(super) const DEFAULT_HISTORY_MAX_BYTES: u64 = 512 * 1024 * 1024;

fn default_history_max_bytes() -> u64 {
    DEFAULT_HISTORY_MAX_BYTES
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            host: default_host(),
            port: default_port(),
        }
    }
}

impl Default for StorageConfig {
    fn default() -> Self {
        Self {
            database_path: default_database_path(),
            model_directory: default_model_directory(),
            subtitle_history_max_bytes: default_history_max_bytes(),
            model_download_source: ModelDownloadSource::Auto,
        }
    }
}

impl Default for ExternalApiConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            host: default_external_api_host(),
            port: default_external_api_port(),
            require_token: false,
        }
    }
}

impl Default for VrcxConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            port: default_vrcx_port(),
            include_in_llm_context: false,
            include_in_asr_context: false,
        }
    }
}
