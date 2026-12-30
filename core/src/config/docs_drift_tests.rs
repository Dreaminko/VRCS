use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::vr_overlay::AUTOMATION_WRIST_MENU_PREFIX;
use crate::config::{
    ApiProfile, AppConfig, LanDisplayConfig, LanDisplayPermissionsConfig, LanServerConfig,
    LanServerExportsConfig, McpPermissionsConfig, SCHEMA_VERSION, WristMenuItemId,
    default_service_settings,
};
use crate::llm::local_models::{LocalLlamaOptions, LocalTranslationProtocolSetting};
use crate::providers::endpoints::alibaba::{
    FUN_ASR_MODELS, QWEN_MODELS, is_legacy_qwen_live_translate_model,
};
use crate::providers::{
    ALL_ENDPOINTS, SERVICE_FUN_ASR_REALTIME, SERVICE_QWEN_LIVE_TRANSLATE, SERVICE_QWEN_REALTIME,
    SERVICE_TOKEN_PLAN_REALTIME,
};
use crate::proxy::{
    ALL_PROXY_ENV_VARS, HTTP_PROXY_ENV_VARS, HTTPS_PROXY_ENV_VARS, NO_PROXY_ENV_VARS,
};

fn configuration_doc_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("docs")
        .join("CONFIGURATION.md")
}

fn read_configuration_doc() -> String {
    let path = configuration_doc_path();
    std::fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!(
            "Failed to read configuration reference at {}: {error}",
            path.display()
        )
    })
}

fn core_readme_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("README.md")
}

fn read_core_readme() -> String {
    let path = core_readme_path();
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("Failed to read core README at {}: {error}", path.display()))
}

fn root_readme_path(filename: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(filename)
}

fn read_root_readme(filename: &str) -> String {
    let path = root_readme_path(filename);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("Failed to read root README at {}: {error}", path.display()))
}

fn contributing_doc_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("docs")
        .join("CONTRIBUTING.md")
}

fn read_contributing_doc() -> String {
    let path = contributing_doc_path();
    std::fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!(
            "Failed to read contributor guide at {}: {error}",
            path.display()
        )
    })
}

fn third_party_notices_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("docs")
        .join("THIRD_PARTY_NOTICES.md")
}

fn read_third_party_notices() -> String {
    let path = third_party_notices_path();
    std::fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!(
            "Failed to read third-party notices at {}: {error}",
            path.display()
        )
    })
}

fn llama_runtime_manifest_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("assets")
        .join("llama-runtime.json")
}

fn read_llama_runtime_version() -> String {
    let path = llama_runtime_manifest_path();
    let raw = std::fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!(
            "Failed to read llama runtime manifest at {}: {error}",
            path.display()
        )
    });
    let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap_or_else(|error| {
        panic!(
            "Failed to parse llama runtime manifest at {}: {error}",
            path.display()
        )
    });
    parsed
        .get("version")
        .and_then(serde_json::Value::as_str)
        .filter(|version| !version.is_empty())
        .unwrap_or_else(|| {
            panic!(
                "llama runtime manifest at {} must define a non-empty string `version`",
                path.display()
            )
        })
        .to_owned()
}

fn stale_llama_runtime_pins(doc: &str, expected_version: &str) -> Vec<String> {
    let pin_re = regex::Regex::new(r"\bb\d{4,}\b").expect("valid llama.cpp pin regex");
    assert!(
        pin_re.is_match(expected_version),
        "expected llama-runtime.json version `{expected_version}` to match `b<digits>`"
    );

    let mut stale = Vec::new();
    for (index, line) in doc.lines().enumerate() {
        let lower = line.to_ascii_lowercase();
        let is_runtime_line = lower.contains("llama.cpp")
            || lower.contains("llama-server")
            || lower.contains("qwen")
            || lower.contains("plamo")
            || line.contains("运行组件");
        if !is_runtime_line {
            continue;
        }
        for matched in pin_re.find_iter(line) {
            if matched.as_str() != expected_version {
                stale.push(format!("line {}: `{}`", index + 1, matched.as_str()));
            }
        }
    }
    stale
}

#[test]
fn configuration_doc_matches_current_schema_version() {
    let doc = read_configuration_doc();
    let expected_marker = format!("Schema version: `{SCHEMA_VERSION}`");
    assert!(
        doc.contains(&expected_marker),
        "docs/CONFIGURATION.md is out of date with core/src/config/schema.rs: expected to find `{expected_marker}` for SCHEMA_VERSION = {SCHEMA_VERSION}. Update docs/CONFIGURATION.md when bumping SCHEMA_VERSION."
    );

    let expected_current =
        format!("- **Current `config.json` schema version**: `{SCHEMA_VERSION}`");
    assert!(
        doc.contains(&expected_current),
        "docs/CONFIGURATION.md is out of date with core/src/config/schema.rs: expected to find `{expected_current}` for SCHEMA_VERSION = {SCHEMA_VERSION}."
    );

    let expected_heading = format!("## `config.json` Reference (Schema v{SCHEMA_VERSION})");
    assert!(
        doc.contains(&expected_heading),
        "docs/CONFIGURATION.md is out of date with core/src/config/schema.rs: expected to find `{expected_heading}` for SCHEMA_VERSION = {SCHEMA_VERSION}."
    );

    let schema_section = configuration_doc_section(&doc, "#### `schema_version`");
    let expected_default = format!("- **Default**: `{SCHEMA_VERSION}`");
    assert!(
        schema_section.contains(&expected_default),
        "docs/CONFIGURATION.md `#### `schema_version`` is out of date with core/src/config/schema.rs: expected to find `{expected_default}` for SCHEMA_VERSION = {SCHEMA_VERSION}."
    );
}

#[test]
fn configuration_doc_covers_all_app_config_top_level_keys() {
    let doc = read_configuration_doc();
    let serialized = serde_json::to_value(AppConfig::default())
        .expect("AppConfig::default() must serialize to JSON");
    let object = serialized
        .as_object()
        .expect("AppConfig::default() must serialize as a JSON object");

    let missing: Vec<&str> = object
        .keys()
        .map(String::as_str)
        .filter(|key| {
            let table_entry = format!("| `{key}` |");
            let heading = format!("#### `{key}`");
            !doc.contains(&table_entry) || !doc.contains(&heading)
        })
        .collect();

    assert!(
        missing.is_empty(),
        "docs/CONFIGURATION.md is missing top-level AppConfig section documentation (expected both `| `<key>` |` in the summary table and `#### `<key>`` subsection) for: {}",
        missing.join(", ")
    );
}

#[test]
fn configuration_doc_covers_all_provider_environment_variables() {
    let doc = read_configuration_doc();
    let mut missing = Vec::new();
    let mut seen = BTreeSet::new();

    for spec in ALL_ENDPOINTS {
        for &env_var in spec
            .connection
            .environment_variables
            .iter()
            .chain(spec.connection.legacy_environment_variables.iter())
        {
            if !seen.insert(env_var) {
                continue;
            }
            let token = format!("`{env_var}`");
            if !doc.contains(&token) {
                missing.push(format!("{env_var} (provider: {})", spec.id));
            }
        }
    }

    assert!(
        missing.is_empty(),
        "docs/CONFIGURATION.md is missing provider API key environment variable documentation for: {}",
        missing.join(", ")
    );
}

#[test]
fn configuration_doc_covers_core_and_integration_env_vars() {
    let doc = read_configuration_doc();
    let required = [
        "VRCS_CONFIG",
        "VRCS_HOST",
        "VRCS_PORT",
        "VRCS_SESSION_TOKEN",
        "VRCS_SILERO_MODEL",
        "VRCS_ASR_MODEL_DIR",
        "VRCS_EXTERNAL_API_TOKEN",
        "VRCS_MCP_TOKEN",
        "VRCS_LAN_SERVER_TOKEN",
        "VRCS_LAN_DISPLAY_TOKEN",
        "VRCS_VRCX_INTEGRATION_TOKEN",
    ];
    let missing: Vec<&str> = required
        .into_iter()
        .filter(|name| !doc.contains(&format!("`{name}`")))
        .collect();

    assert!(
        missing.is_empty(),
        "docs/CONFIGURATION.md is missing core/integration environment variables: {}",
        missing.join(", ")
    );
}

#[test]
fn configuration_doc_covers_custom_local_models_and_local_llama_options() {
    let doc = read_configuration_doc();
    assert!(
        doc.contains("`custom-local-models.json`"),
        "docs/CONFIGURATION.md must document the `custom-local-models.json` sidecar file"
    );

    let default_options = LocalLlamaOptions {
        gpu_device: Some("auto".into()),
        ..LocalLlamaOptions::default()
    };
    let serialized = serde_json::to_value(default_options)
        .expect("LocalLlamaOptions::default() must serialize to JSON");
    let object = serialized
        .as_object()
        .expect("LocalLlamaOptions must serialize as a JSON object");

    let missing_keys: Vec<&str> = object
        .keys()
        .map(String::as_str)
        .filter(|key| !doc.contains(&format!("`{key}`")))
        .collect();

    assert!(
        missing_keys.is_empty(),
        "docs/CONFIGURATION.md is missing LocalLlamaOptions field documentation for: {}",
        missing_keys.join(", ")
    );

    let all_protocol_settings = [
        LocalTranslationProtocolSetting::Auto,
        LocalTranslationProtocolSetting::StandardChat,
        LocalTranslationProtocolSetting::PlamoPfml3,
        LocalTranslationProtocolSetting::TranslateGemma,
        LocalTranslationProtocolSetting::IndexTranslate,
        LocalTranslationProtocolSetting::HunyuanMt,
    ];

    let mut missing_protocols = Vec::new();
    for setting in all_protocol_settings {
        match setting {
            LocalTranslationProtocolSetting::Auto
            | LocalTranslationProtocolSetting::StandardChat
            | LocalTranslationProtocolSetting::PlamoPfml3
            | LocalTranslationProtocolSetting::TranslateGemma
            | LocalTranslationProtocolSetting::IndexTranslate
            | LocalTranslationProtocolSetting::HunyuanMt => {}
        }
        let serialized_value = serde_json::to_value(setting)
            .expect("LocalTranslationProtocolSetting must serialize to JSON");
        let wire_name = serialized_value
            .as_str()
            .expect("LocalTranslationProtocolSetting must serialize as a JSON string");
        if !doc.contains(&format!("`{wire_name}`")) {
            missing_protocols.push(wire_name.to_owned());
        }
    }

    assert!(
        missing_protocols.is_empty(),
        "docs/CONFIGURATION.md is missing LocalTranslationProtocolSetting value documentation for: {}",
        missing_protocols.join(", ")
    );
}

#[test]
fn configuration_doc_covers_all_provider_ids_and_display_names() {
    let doc = read_configuration_doc();
    let mut missing = Vec::new();

    for spec in ALL_ENDPOINTS {
        let id_token = format!("`{}`", spec.id);
        if !doc.contains(&id_token) {
            missing.push(format!("id `{}`", spec.id));
        }
        if !doc.contains(spec.display_name) {
            missing.push(format!(
                "display_name \"{}\" (provider: {})",
                spec.display_name, spec.id
            ));
        }
    }

    assert!(
        missing.is_empty(),
        "docs/CONFIGURATION.md is missing ALL_ENDPOINTS provider documentation for: {}",
        missing.join(", ")
    );
}

#[test]
fn core_readme_matches_current_schema_version() {
    let readme = read_core_readme();
    let expected_marker = format!("schema v1→v{SCHEMA_VERSION}");
    assert!(
        readme.contains(&expected_marker),
        "core/README.md is out of date with core/src/config/schema.rs: expected to find `{expected_marker}` for SCHEMA_VERSION = {SCHEMA_VERSION}. Update core/README.md when bumping SCHEMA_VERSION."
    );
}

#[test]
fn contributing_doc_matches_current_llama_runtime_version() {
    let doc = read_contributing_doc();
    let expected_version = read_llama_runtime_version();
    assert!(
        doc.contains(&expected_version),
        "docs/CONTRIBUTING.md is out of date with core/assets/llama-runtime.json: expected to find `{expected_version}`. Update docs/CONTRIBUTING.md when bumping llama-runtime.json."
    );
    let stale = stale_llama_runtime_pins(&doc, &expected_version);
    assert!(
        stale.is_empty(),
        "docs/CONTRIBUTING.md contains stale llama.cpp runtime version pin(s) (expected `{expected_version}`): {}",
        stale.join(", ")
    );
}

#[test]
fn core_readme_matches_current_llama_runtime_version() {
    let readme = read_core_readme();
    let expected_version = read_llama_runtime_version();
    assert!(
        readme.contains(&expected_version),
        "core/README.md is out of date with core/assets/llama-runtime.json: expected to find `{expected_version}`. Update core/README.md when bumping llama-runtime.json."
    );
    let stale = stale_llama_runtime_pins(&readme, &expected_version);
    assert!(
        stale.is_empty(),
        "core/README.md contains stale llama.cpp runtime version pin(s) (expected `{expected_version}`): {}",
        stale.join(", ")
    );
}

#[test]
fn configuration_doc_covers_lan_server_config_keys() {
    let doc = read_configuration_doc();

    let lan_server = serde_json::to_value(LanServerConfig::default())
        .expect("LanServerConfig::default() must serialize to JSON");
    let lan_server_object = lan_server
        .as_object()
        .expect("LanServerConfig must serialize as a JSON object");

    let missing_lan_keys: Vec<&str> = lan_server_object
        .keys()
        .map(String::as_str)
        .filter(|key| !doc.contains(&format!("`{key}`")))
        .collect();

    assert!(
        missing_lan_keys.is_empty(),
        "docs/CONFIGURATION.md is missing LanServerConfig field documentation for: {}",
        missing_lan_keys.join(", ")
    );

    let exports = serde_json::to_value(LanServerExportsConfig::default())
        .expect("LanServerExportsConfig::default() must serialize to JSON");
    let exports_object = exports
        .as_object()
        .expect("LanServerExportsConfig must serialize as a JSON object");

    let missing_export_keys: Vec<&str> = exports_object
        .keys()
        .map(String::as_str)
        .filter(|key| !doc.contains(&format!("`{key}`")))
        .collect();

    assert!(
        missing_export_keys.is_empty(),
        "docs/CONFIGURATION.md is missing LanServerExportsConfig field documentation for: {}",
        missing_export_keys.join(", ")
    );
}

#[test]
fn configuration_doc_covers_lan_display_config_keys() {
    let doc = read_configuration_doc();
    let section = configuration_doc_section(&doc, "#### `lan_display`");

    let lan_display = serde_json::to_value(LanDisplayConfig::default())
        .expect("LanDisplayConfig::default() must serialize to JSON");
    let lan_display_object = lan_display
        .as_object()
        .expect("LanDisplayConfig must serialize as a JSON object");

    let missing_keys: Vec<&str> = lan_display_object
        .keys()
        .map(String::as_str)
        .filter(|key| !section.contains(&format!("`{key}`")))
        .collect();

    assert!(
        missing_keys.is_empty(),
        "docs/CONFIGURATION.md `#### `lan_display`` is missing LanDisplayConfig field documentation for: {}",
        missing_keys.join(", ")
    );

    let permissions = serde_json::to_value(LanDisplayPermissionsConfig::default())
        .expect("LanDisplayPermissionsConfig::default() must serialize to JSON");
    let permissions_object = permissions
        .as_object()
        .expect("LanDisplayPermissionsConfig must serialize as a JSON object");

    let missing_perm_keys: Vec<&str> = permissions_object
        .keys()
        .map(String::as_str)
        .filter(|key| {
            !section.contains(&format!("`{key}`")) && !section.contains(&format!("`{key}:"))
        })
        .collect();

    assert!(
        missing_perm_keys.is_empty(),
        "docs/CONFIGURATION.md `#### `lan_display`` is missing LanDisplayPermissionsConfig field documentation for: {}",
        missing_perm_keys.join(", ")
    );
}

#[test]
fn configuration_doc_covers_api_profile_tls_cert_sha256() {
    let doc = read_configuration_doc();
    let profile = ApiProfile {
        tls_cert_sha256: Some("0".repeat(64)),
        ..ApiProfile::default()
    };
    let serialized = serde_json::to_value(profile).expect("ApiProfile must serialize to JSON");
    let object = serialized
        .as_object()
        .expect("ApiProfile must serialize as a JSON object");

    let key = object
        .keys()
        .map(String::as_str)
        .find(|key| *key == "tls_cert_sha256")
        .expect("ApiProfile with tls_cert_sha256 = Some(...) must serialize `tls_cert_sha256`");

    assert!(
        doc.contains(&format!("`{key}`")),
        "docs/CONFIGURATION.md is missing ApiProfile field documentation for `{key}`"
    );
}

#[test]
fn configuration_doc_covers_api_profile_thinking_mode() {
    let doc = read_configuration_doc();
    let profile = ApiProfile {
        thinking_mode: Some("disabled".into()),
        ..ApiProfile::default()
    };
    let serialized = serde_json::to_value(profile).expect("ApiProfile must serialize to JSON");
    let object = serialized
        .as_object()
        .expect("ApiProfile must serialize as a JSON object");

    let key = object
        .keys()
        .map(String::as_str)
        .find(|key| *key == "thinking_mode")
        .expect("ApiProfile with thinking_mode = Some(...) must serialize `thinking_mode`");

    assert!(
        doc.contains(&format!("`{key}`")),
        "docs/CONFIGURATION.md is missing ApiProfile field documentation for `{key}`"
    );
}

#[test]
fn configuration_doc_covers_all_provider_connection_field_options() {
    let doc = read_configuration_doc();
    let mut missing = Vec::new();

    for spec in ALL_ENDPOINTS {
        for field in spec.connection_fields {
            if field.options.is_empty() {
                continue;
            }
            for option in field.options {
                let token = format!("`{}`", option.value);
                if !doc.contains(&token) {
                    missing.push(format!(
                        "{} (provider: {}, field: {})",
                        option.value, spec.id, field.id
                    ));
                }
            }
            if let Some(default_value) = field.default {
                let token = format!("`{default_value}`");
                if !doc.contains(&token) {
                    missing.push(format!(
                        "default {default_value} (provider: {}, field: {})",
                        spec.id, field.id
                    ));
                }
            }
        }
    }

    assert!(
        missing.is_empty(),
        "docs/CONFIGURATION.md is missing provider connection field option documentation for: {}",
        missing.join(", ")
    );
}

#[test]
fn configuration_doc_covers_alibaba_and_qwen_asr_model_rules() {
    let doc = read_configuration_doc();
    let defaults = default_service_settings();
    let mut missing = Vec::new();

    let alibaba_services = [
        SERVICE_QWEN_REALTIME,
        SERVICE_QWEN_LIVE_TRANSLATE,
        SERVICE_FUN_ASR_REALTIME,
        SERVICE_TOKEN_PLAN_REALTIME,
    ];

    for service_id in alibaba_services {
        if !doc.contains(&format!("`{service_id}`")) {
            missing.push(format!("service `{service_id}`"));
        }
        let default_model = defaults
            .get(service_id)
            .map(|settings| settings.model.as_str())
            .unwrap_or_else(|| {
                panic!("default_service_settings() must define a default for `{service_id}`")
            });
        if !doc.contains(&format!("`{default_model}`")) {
            missing.push(format!(
                "default model `{default_model}` (service: {service_id})"
            ));
        }
    }

    for &model in QWEN_MODELS.iter().chain(FUN_ASR_MODELS.iter()) {
        if !doc.contains(&format!("`{model}`")) {
            missing.push(format!("supported model `{model}`"));
        }
    }

    let legacy_live_translate_prefixes = ["qwen3.5-livetranslate", "qwen3-livetranslate"];
    for prefix in legacy_live_translate_prefixes {
        assert!(
            is_legacy_qwen_live_translate_model(prefix),
            "expected `{prefix}` to be recognized as a legacy qwen_live_translate model prefix"
        );
        if !doc.contains(&format!("`{prefix}")) {
            missing.push(format!("legacy qwen_live_translate prefix `{prefix}`"));
        }
    }

    if !doc.contains("vad.silence_seconds >= 0.2") {
        missing.push("fun_asr_realtime minimum silence rule (`vad.silence_seconds >= 0.2`)".into());
    }

    assert!(
        missing.is_empty(),
        "docs/CONFIGURATION.md is missing Alibaba/Qwen ASR model documentation for: {}",
        missing.join(", ")
    );
}

#[test]
fn configuration_doc_covers_proxy_env_vars() {
    let doc = read_configuration_doc();
    let required_tokens: Vec<&str> = HTTP_PROXY_ENV_VARS
        .into_iter()
        .chain(HTTPS_PROXY_ENV_VARS)
        .chain(ALL_PROXY_ENV_VARS)
        .chain(NO_PROXY_ENV_VARS)
        .chain(["socks5h", "<local>"])
        .collect();

    let missing: Vec<&str> = required_tokens
        .into_iter()
        .filter(|token| !doc.contains(&format!("`{token}`")))
        .collect();

    assert!(
        missing.is_empty(),
        "docs/CONFIGURATION.md is missing proxy documentation tokens: {}",
        missing.join(", ")
    );
}

#[test]
fn configuration_doc_covers_explicit_no_proxy_exemptions() {
    let doc = read_configuration_doc();
    let exemptions_start = doc
        .find("Explicit `.no_proxy()` exemptions")
        .expect("docs/CONFIGURATION.md must contain the Explicit `.no_proxy()` exemptions list");
    let rest = &doc[exemptions_start..];
    let section_end = rest.find("\n---").unwrap_or(rest.len());
    let section = &rest[..section_end];

    let required_clients = [
        "core/src/anki/client.rs",
        "core/src/unitext/mod.rs",
        "core/src/vrchat_mute_sync.rs",
        "core/src/osc/oscquery_fallback.rs",
    ];

    let missing: Vec<&str> = required_clients
        .into_iter()
        .filter(|path| !section.contains(&format!("`{path}`")))
        .collect();

    assert!(
        missing.is_empty(),
        "docs/CONFIGURATION.md is missing explicit `.no_proxy()` exemption entries for: {}",
        missing.join(", ")
    );
}

#[test]
fn core_readme_covers_nullable_profile_update_fields() {
    let readme = read_core_readme();
    let api_section_start = readme
        .find("## API Profile")
        .expect("core/README.md must contain the `## API Profile` section");
    let rest = &readme[api_section_start..];
    let section_end = rest[1..]
        .find("\n## ")
        .map(|offset| offset + 1)
        .unwrap_or(rest.len());
    let section = &rest[..section_end];

    let nullable_fields = [
        "region",
        "workspace_id",
        "base_url",
        "tls_cert_sha256",
        "thinking_mode",
    ];

    let nullable_paragraph = section
        .split("\n\n")
        .find(|paragraph| paragraph.contains("`null`") && paragraph.contains("`region`"))
        .expect(
            "core/README.md `## API Profile` section must document which fields can be cleared with `null`",
        );

    let missing: Vec<&str> = nullable_fields
        .into_iter()
        .filter(|field| !nullable_paragraph.contains(&format!("`{field}`")))
        .collect();

    assert!(
        missing.is_empty(),
        "core/README.md is missing nullable PUT /api/profile/{{profile_id}} field documentation for: {}",
        missing.join(", ")
    );
}

fn configuration_doc_section<'a>(doc: &'a str, heading: &str) -> &'a str {
    let start = doc
        .find(heading)
        .unwrap_or_else(|| panic!("docs/CONFIGURATION.md must contain section `{heading}`"));
    let rest = &doc[start..];
    let end = rest[heading.len()..]
        .find("\n#### ")
        .or_else(|| rest[heading.len()..].find("\n---"))
        .map(|offset| heading.len() + offset)
        .unwrap_or(rest.len());
    &rest[..end]
}

#[test]
fn configuration_doc_covers_mcp_permissions_keys() {
    let doc = read_configuration_doc();
    let mcp_section = configuration_doc_section(&doc, "#### `mcp`");
    let serialized = serde_json::to_value(McpPermissionsConfig::default())
        .expect("McpPermissionsConfig::default() must serialize to JSON");
    let object = serialized
        .as_object()
        .expect("McpPermissionsConfig must serialize as a JSON object");

    let missing: Vec<&str> = object
        .keys()
        .map(String::as_str)
        .filter(|key| {
            !mcp_section.contains(&format!("`{key}`")) && !mcp_section.contains(&format!("`{key}:"))
        })
        .collect();

    assert!(
        missing.is_empty(),
        "docs/CONFIGURATION.md `#### `mcp`` section is missing McpPermissionsConfig field documentation for: {}",
        missing.join(", ")
    );
}

#[test]
fn configuration_doc_covers_automation_wrist_menu_syntax() {
    let doc = read_configuration_doc();
    let vr_overlay_section = configuration_doc_section(&doc, "#### `vr_overlay`");
    let serialized = serde_json::to_value(WristMenuItemId::Automation("sample".into()))
        .expect("WristMenuItemId::Automation must serialize to JSON");
    let wire_value = serialized
        .as_str()
        .expect("WristMenuItemId::Automation must serialize as a JSON string");
    assert!(
        wire_value.starts_with(AUTOMATION_WRIST_MENU_PREFIX),
        "expected serialized automation wrist menu item `{wire_value}` to start with `{AUTOMATION_WRIST_MENU_PREFIX}`"
    );

    assert!(
        vr_overlay_section.contains(AUTOMATION_WRIST_MENU_PREFIX),
        "docs/CONFIGURATION.md `#### `vr_overlay`` section must document `{AUTOMATION_WRIST_MENU_PREFIX}` wrist menu syntax"
    );
    assert!(
        vr_overlay_section.contains("128"),
        "docs/CONFIGURATION.md `#### `vr_overlay`` section must document the 1–128 character ASCII ID rule for pinned automations"
    );
}

#[test]
fn configuration_doc_covers_enhanced_capture_mode_security_and_mcp_protection() {
    let doc = read_configuration_doc();
    let audio_section = configuration_doc_section(&doc, "#### `audio`");
    let enhanced_line = audio_section
        .lines()
        .find(|line| line.contains("`enhanced_capture_mode`"))
        .expect(
            "docs/CONFIGURATION.md `#### `audio`` section must document `enhanced_capture_mode`",
        );

    assert!(
        enhanced_line.contains("System32") && enhanced_line.contains("wpcap.dll"),
        "docs/CONFIGURATION.md `enhanced_capture_mode` documentation must note System32-only `wpcap.dll` loading"
    );
    assert!(
        enhanced_line.contains("MCP") && enhanced_line.to_ascii_lowercase().contains("protected"),
        "docs/CONFIGURATION.md `enhanced_capture_mode` documentation must note that it is protected from MCP settings patches"
    );
}

#[test]
fn configuration_doc_covers_ruby_config_keys() {
    let doc = read_configuration_doc();
    let ruby_section = configuration_doc_section(&doc, "#### `ruby`");
    for token in [
        "enabled",
        "font_scale",
        "surfaces",
        "languages",
        "desktop",
        "compact",
        "vr_headset",
        "vr_panel",
        "lan_display",
        "anki_export",
        "hiragana",
        "katakana",
        "romaji_hepburn",
        "back_only",
        "front_and_back",
    ] {
        assert!(
            ruby_section.contains(&format!("`{token}`"))
                || ruby_section.contains(&format!("\"{token}\""))
                || ruby_section.contains(&format!("{token}:")),
            "docs/CONFIGURATION.md `#### `ruby`` section is missing token `{token}`"
        );
    }
}

#[test]
fn core_readme_covers_ruby_subsystem_and_routes() {
    let readme = read_core_readme();
    let required_tokens = [
        "src/ruby/",
        "/api/ruby/annotate",
        "/api/ruby/assets",
        "/api/ruby/assets/{id}/download",
        "/api/ruby/assets/{id}/cancel",
        "DELETE /api/ruby/assets/{id}",
    ];
    let missing: Vec<&str> = required_tokens
        .into_iter()
        .filter(|token| !readme.contains(token))
        .collect();

    assert!(
        missing.is_empty(),
        "core/README.md is missing Ruby subsystem/route documentation tokens: {}",
        missing.join(", ")
    );
}

#[test]
fn docs_cover_shared_model_directory_managed_roots() {
    let managed_roots = ["Qwen", "PLaMo", "PP-OCRv6", "Ruby"];

    let core_readme = read_core_readme();
    let core_storage_paragraph = core_readme
        .split("\n\n")
        .find(|paragraph| paragraph.contains("`storage.model_directory`"))
        .expect("core/README.md must contain a paragraph documenting `storage.model_directory`");

    let missing_core_roots: Vec<&str> = managed_roots
        .into_iter()
        .filter(|root| !core_storage_paragraph.contains(root))
        .collect();
    assert!(
        missing_core_roots.is_empty(),
        "core/README.md `storage.model_directory` paragraph is missing managed model roots: {}",
        missing_core_roots.join(", ")
    );
    assert!(
        !core_storage_paragraph.contains("只迁移托管 Qwen"),
        "core/README.md `storage.model_directory` paragraph must not claim ASR-only Qwen migration"
    );

    let config_doc = read_configuration_doc();
    let storage_section = configuration_doc_section(&config_doc, "#### `storage`");
    let model_dir_line = storage_section
        .lines()
        .find(|line| line.contains("`model_directory`"))
        .expect("docs/CONFIGURATION.md `#### `storage`` section must document `model_directory`");

    let missing_config_roots: Vec<&str> = managed_roots
        .into_iter()
        .filter(|root| !model_dir_line.contains(root))
        .collect();
    assert!(
        missing_config_roots.is_empty(),
        "docs/CONFIGURATION.md `storage.model_directory` is missing managed model roots: {}",
        missing_config_roots.join(", ")
    );
    assert!(
        !model_dir_line
            .to_ascii_lowercase()
            .contains("managed local asr model storage"),
        "docs/CONFIGURATION.md `storage.model_directory` must not describe storage as ASR-only"
    );

    let env_var_line = config_doc
        .lines()
        .find(|line| line.contains("| `VRCS_ASR_MODEL_DIR` |"))
        .expect(
            "docs/CONFIGURATION.md must document `VRCS_ASR_MODEL_DIR` in the startup env table",
        );
    let missing_env_roots: Vec<&str> = managed_roots
        .into_iter()
        .filter(|root| !env_var_line.contains(root))
        .collect();
    assert!(
        missing_env_roots.is_empty(),
        "docs/CONFIGURATION.md `VRCS_ASR_MODEL_DIR` row is missing managed model roots: {}",
        missing_env_roots.join(", ")
    );
}

#[test]
fn root_readmes_cover_ruby_annotations() {
    let readmes = [
        "README.md",
        "README.zh-CN.md",
        "README.zh-Hant.md",
        "README.ja-JP.md",
    ];
    let ruby_tokens = ["ruby", "furigana", "假名", "ルビ", "ふりがな"];

    let missing: Vec<&str> = readmes
        .into_iter()
        .filter(|filename| {
            let content = read_root_readme(filename);
            let lower = content.to_ascii_lowercase();
            !ruby_tokens
                .iter()
                .any(|token| lower.contains(token) || content.contains(token))
        })
        .collect();

    assert!(
        missing.is_empty(),
        "Root README(s) are missing Japanese Ruby / furigana annotation coverage: {}",
        missing.join(", ")
    );
}

#[test]
fn contributing_doc_covers_ci_security_and_ruby_layout() {
    let doc = read_contributing_doc();

    let core_layout_row = doc
        .lines()
        .find(|line| line.starts_with("| `core/` |"))
        .expect(
            "docs/CONTRIBUTING.md must contain a `| `core/` |` row in the Project layout table",
        );
    assert!(
        core_layout_row.contains("Ruby annotations"),
        "docs/CONTRIBUTING.md `core/` Project layout row must document Ruby annotations"
    );

    let frontend_checks_start = doc
        .find("### Frontend and localization")
        .expect("docs/CONTRIBUTING.md must contain `### Frontend and localization`");
    let frontend_checks_rest = &doc[frontend_checks_start..];
    let frontend_checks_end = frontend_checks_rest[1..]
        .find("\n### ")
        .map(|offset| offset + 1)
        .unwrap_or(frontend_checks_rest.len());
    let frontend_checks_section = &frontend_checks_rest[..frontend_checks_end];
    assert!(
        frontend_checks_section.contains("npm audit --audit-level=moderate"),
        "docs/CONTRIBUTING.md `### Frontend and localization` must include `npm audit --audit-level=moderate`"
    );

    let ci_section_start = doc
        .find("## CI, preview builds, and releases")
        .expect("docs/CONTRIBUTING.md must contain `## CI, preview builds, and releases`");
    let ci_section = &doc[ci_section_start..];

    let frontend_ci_bullet = ci_section
        .lines()
        .find(|line| line.starts_with("- **`frontend`**:"))
        .expect("docs/CONTRIBUTING.md CI section must contain a `- **`frontend`**:` bullet");
    assert!(
        frontend_ci_bullet.contains("npm audit --audit-level=moderate"),
        "docs/CONTRIBUTING.md `frontend` CI bullet must include `npm audit --audit-level=moderate`"
    );

    for token in [
        "security-audit.yml",
        "09:00 UTC",
        "workflow_dispatch",
        "cargo-deny",
        "npm-audit",
        "dependabot.yml",
        "`cargo`",
        "`npm`",
        "`github-actions`",
        "`windows-core`",
        "`0.62.x`",
    ] {
        assert!(
            ci_section.contains(token),
            "docs/CONTRIBUTING.md `## CI, preview builds, and releases` is missing security/dependency automation token `{token}`"
        );
    }
}

#[test]
fn configuration_doc_covers_runtime_env_vars_count_and_preview_ruby_dic() {
    let doc = read_configuration_doc();
    let heading = "## Runtime & Developer Environment Variables";
    let start = doc
        .find(heading)
        .unwrap_or_else(|| panic!("docs/CONFIGURATION.md must contain `{heading}`"));
    let rest = &doc[start..];
    let end = rest.find("\n---").unwrap_or(rest.len());
    let section = &rest[..end];

    let env_rows: Vec<&str> = section
        .lines()
        .filter(|line| line.starts_with("| `"))
        .collect();
    let expected_count_phrase = format!("These {} variables", env_rows.len());
    assert!(
        section.contains(&expected_count_phrase),
        "docs/CONFIGURATION.md `{heading}` lead-in count is out of sync with the table row count: expected `{expected_count_phrase}`"
    );

    let preview_ruby_row = env_rows
        .iter()
        .copied()
        .find(|line| line.starts_with("| `VRCS_PREVIEW_RUBY_DIC` |"))
        .expect("docs/CONFIGURATION.md must document `VRCS_PREVIEW_RUBY_DIC` in the Runtime & Developer Environment Variables table");
    assert!(
        preview_ruby_row.contains("vr-preview") && preview_ruby_row.contains("system.dic"),
        "docs/CONFIGURATION.md `VRCS_PREVIEW_RUBY_DIC` row must describe `vr-preview` scope and `system.dic` handling"
    );
}

#[test]
fn root_readmes_cover_lan_display() {
    let readmes = [
        "README.md",
        "README.zh-CN.md",
        "README.zh-Hant.md",
        "README.ja-JP.md",
    ];
    let lan_display_tokens = [
        "lan secondary display",
        "局域网副屏",
        "區域網路副螢幕",
        "lan セカンダリディスプレイ",
    ];
    let ruby_bullet_markers = [
        "Offline Japanese Ruby",
        "离线日语假名注音",
        "離線日語假名注音",
        "オフライン日本語ルビ",
    ];

    for filename in readmes {
        let content = read_root_readme(filename);
        let lower = content.to_ascii_lowercase();
        assert!(
            lan_display_tokens
                .iter()
                .any(|token| lower.contains(token) || content.contains(token)),
            "{filename} is missing LAN secondary display feature coverage"
        );

        let ruby_line = content
            .lines()
            .find(|line| {
                ruby_bullet_markers
                    .iter()
                    .any(|marker| line.starts_with(&format!("- **{marker}")))
            })
            .unwrap_or_else(|| {
                panic!("{filename} must contain an offline Japanese Ruby feature bullet")
            });
        let ruby_line_lower = ruby_line.to_ascii_lowercase();
        assert!(
            lan_display_tokens
                .iter()
                .any(|token| ruby_line_lower.contains(token) || ruby_line.contains(token)),
            "{filename} offline Japanese Ruby bullet must include the LAN display surface"
        );
    }
}

#[test]
fn core_readme_covers_lan_display_routes_and_ws_event() {
    let readme = read_core_readme();
    let row = readme
        .lines()
        .find(|line| line.starts_with("| 局域网副屏服务 |"))
        .expect("core/README.md must contain a `| 局域网副屏服务 |` capability row");

    let required_tokens = [
        "GET /api/lan-display/status",
        "POST /api/lan-display/reset-auth",
        "lan_display_clients_updated",
        "src/lan_display/",
        "src/server/lan_display.rs",
    ];
    let missing: Vec<&str> = required_tokens
        .into_iter()
        .filter(|token| !row.contains(token))
        .collect();

    assert!(
        missing.is_empty(),
        "core/README.md LAN display row is missing documentation tokens: {}",
        missing.join(", ")
    );
}

#[test]
fn configuration_doc_covers_lan_display_endpoints_and_limits() {
    let doc = read_configuration_doc();
    let section = configuration_doc_section(&doc, "#### `lan_display`");

    let required_tokens = [
        "`GET /`",
        "`GET /assets/{file}`",
        "/api/v1/auth/status",
        "/api/v1/session",
        "/api/v1/bootstrap",
        "/api/v1/subtitles",
        "/api/v1/ws",
        "/api/v1/ruby",
        "/api/v1/chatbox/preferences",
        "/api/v1/chatbox/translate",
        "/api/v1/chatbox/preview",
        "/api/v1/chatbox/send",
        "/api/v1/chatbox/clear-unitext",
        "/api/v1/subtitles/{subtitle_id}/translate",
        "/api/v1/language-session",
        "/api/v1/translation-settings",
        "`vrcs_display_session`",
        "5 failed attempts",
        "60 seconds",
    ];
    let missing: Vec<&str> = required_tokens
        .into_iter()
        .filter(|token| !section.contains(token))
        .collect();

    assert!(
        missing.is_empty(),
        "docs/CONFIGURATION.md `#### `lan_display`` is missing endpoint/security tokens: {}",
        missing.join(", ")
    );

    let expected_cap = format!(
        "MAX_DISPLAY_CLIENTS = {}",
        crate::lan_display::MAX_DISPLAY_CLIENTS
    );
    assert!(
        section.contains(&expected_cap),
        "docs/CONFIGURATION.md `#### `lan_display`` must document `{expected_cap}`"
    );

    let ruby_summary_row = doc
        .lines()
        .find(|line| line.starts_with("| `ruby` |"))
        .expect("docs/CONFIGURATION.md must contain a `| `ruby` |` summary table row");
    assert!(
        ruby_summary_row
            .to_ascii_lowercase()
            .contains("lan display"),
        "docs/CONFIGURATION.md `| `ruby` |` summary row must include LAN display"
    );
}

#[test]
fn contributing_doc_covers_lan_display_layout() {
    let doc = read_contributing_doc();
    let core_layout_row = doc
        .lines()
        .find(|line| line.starts_with("| `core/` |"))
        .expect(
            "docs/CONTRIBUTING.md must contain a `| `core/` |` row in the Project layout table",
        );

    assert!(
        core_layout_row.contains("LAN secondary display")
            && core_layout_row.contains("core/src/lan_display/"),
        "docs/CONTRIBUTING.md `core/` Project layout row must document LAN secondary display (`core/src/lan_display/`)"
    );
}

#[test]
fn third_party_notices_covers_tanstack_react_virtual() {
    let notices = read_third_party_notices();
    let entry = notices
        .lines()
        .find(|line| line.contains("@tanstack/react-virtual"))
        .expect("docs/THIRD_PARTY_NOTICES.md must document `@tanstack/react-virtual`");
    assert!(
        entry.contains("MIT"),
        "docs/THIRD_PARTY_NOTICES.md `@tanstack/react-virtual` entry must state its MIT license"
    );
}
