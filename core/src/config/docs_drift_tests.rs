use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::config::{AppConfig, SCHEMA_VERSION};
use crate::providers::ALL_ENDPOINTS;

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

#[test]
fn configuration_doc_matches_current_schema_version() {
    let doc = read_configuration_doc();
    let expected_marker = format!("Schema version: `{SCHEMA_VERSION}`");
    assert!(
        doc.contains(&expected_marker),
        "docs/CONFIGURATION.md is out of date with core/src/config/schema.rs: expected to find `{expected_marker}` for SCHEMA_VERSION = {SCHEMA_VERSION}. Update docs/CONFIGURATION.md when bumping SCHEMA_VERSION."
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
