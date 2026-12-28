use std::sync::Arc;

use serde_json::{Map, Value, json};

use crate::app_ops::AppOpError;
use crate::app_ops::settings::{apply_validated_candidate_update, dry_run_candidate_update};
use crate::audio;
use crate::config::{AppConfig, GlossarySource, QWEN_MANAGED_BACKEND};
use crate::models::SettingsUpdate;
use crate::providers;
use crate::runtime::{AppState, revision_token_for};

const MAX_DIFF_ITEMS: usize = 200;

#[derive(Debug)]
pub(crate) struct McpToolError {
    pub(crate) code: String,
    pub(crate) detail: String,
}

impl McpToolError {
    pub(crate) fn new(code: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            detail: detail.into(),
        }
    }

    pub(crate) fn from_op(error: AppOpError) -> Self {
        Self {
            code: error.code,
            detail: error.detail,
        }
    }
}

pub(crate) fn get_settings_payload(
    state: &Arc<AppState>,
    sections: Option<&[String]>,
) -> Result<Value, McpToolError> {
    let snapshot = state.config.committed_snapshot();
    let revision = revision_token_for(&state.config, snapshot.revision);
    let mut sanitized = sanitize_config_json(&snapshot.config);
    if let Some(sections) = sections {
        let Some(map) = sanitized.as_object() else {
            return Err(McpToolError::new(
                "mcp.internal_error",
                "Invalid settings object",
            ));
        };
        let mut filtered = Map::new();
        for key in sections {
            if let Some(value) = map.get(key.as_str()) {
                filtered.insert(key.clone(), value.clone());
            } else {
                return Err(McpToolError::new(
                    "mcp.invalid_arguments",
                    format!("Unknown settings section: {key}"),
                ));
            }
        }
        sanitized = Value::Object(filtered);
    }
    Ok(json!({
        "revision": revision,
        "settings": sanitized,
    }))
}

pub(crate) async fn get_settings_catalog_payload(
    state: &Arc<AppState>,
) -> Result<Value, McpToolError> {
    let manager = Arc::clone(&state.capture.model_manager);
    let local_translation_models = Arc::clone(&state.content.local_translation_models);
    let local_llama_models = Arc::clone(&state.content.local_llama_models);
    let (
        audio_devices,
        qwen_models,
        local_translation,
        custom_local_models,
        qwen_gpus,
        directml_gpus,
    ) = collect_catalog_probes(
        audio::list_devices,
        move || manager.list_qwen(),
        move || local_translation_models.status(),
        move || local_llama_models.list(),
        state.capture.qwen_runtime.devices(),
        state.config.gpu_catalog.directml_devices_async(false),
    )
    .await?;

    let config = state.config.config.read().expect("config lock").clone();
    let built_in_index = providers::managed_index_translate_profile();
    let profiles: Vec<Value> = config
        .asr
        .api_profiles
        .iter()
        .map(|profile| {
            json!({
                "id": profile.id,
                "name": profile.name,
                "provider": profile.provider,
                "enabled_capabilities": profile.enabled_capabilities,
                "is_local": profile.is_local,
            })
        })
        .chain(std::iter::once(json!({
            "id": built_in_index.id,
            "name": built_in_index.name,
            "provider": built_in_index.provider,
            "enabled_capabilities": built_in_index.enabled_capabilities,
            "is_local": built_in_index.is_local,
            "managed": true,
        })))
        .collect();
    let recognition_services: Vec<&str> = std::iter::once(QWEN_MANAGED_BACKEND)
        .chain(
            providers::catalog()
                .into_iter()
                .flat_map(|p| p.services.iter())
                .filter(|s| {
                    s.capabilities
                        .contains(&providers::CAPABILITY_SPEECH_TO_TEXT)
                })
                .map(|s| s.id),
        )
        .collect();

    Ok(json!({
        "audio_devices": audio_devices,
        "api_profiles": profiles,
        "qwen_asr_models": qwen_models,
        "local_translation_model": local_translation,
        "custom_local_models": custom_local_models,
        "gpus": {
            "qwen": qwen_gpus,
            "directml": directml_gpus,
        },
        "enums": {
            "asr_backends": recognition_services,
            "asr_languages": crate::config::ASR_LANGUAGES,
            "translation_modes": ["disabled", "manual", "automatic"],
            "translation_languages": providers::LLM_TRANSLATION_LANGUAGES,
            "title_output_languages": crate::config::TITLE_OUTPUT_LANGUAGES,
            "osc_translation_strategies": ["preferred_only", "round_robin", "all_languages"],
            "osc_overflow_policies": ["smart_truncate", "split"],
            "chatbox_formats": [
                "original_newline_translation",
                "translation_newline_original",
                "slash_separated",
                "custom"
            ],
            "vr_overlay_backends": ["auto", "openvr", "openxr"],
            "vr_overlay_translation_displays": ["preferred_only", "all_languages"],
            "ruby_ja_scripts": ["hiragana", "katakana", "romaji_hepburn"],
            "ruby_anki_export_modes": ["off", "back_only", "front_and_back"],
        },
        "language_presets": config.language_presets.iter().map(|p| json!({
            "id": p.id,
            "name": p.name,
        })).collect::<Vec<_>>(),
    }))
}

async fn collect_catalog_probes<FA, FQ, FT, FL, FQG, FDG, A, E, Q, QE, T, L, QG, DG>(
    list_audio: FA,
    list_qwen: FQ,
    translation_status: FT,
    list_custom_local: FL,
    qwen_gpus_fut: FQG,
    directml_gpus_fut: FDG,
) -> Result<(Vec<A>, Vec<Q>, T, Vec<L>, QG, DG), McpToolError>
where
    FA: FnOnce() -> Result<Vec<A>, E> + Send + 'static,
    FQ: FnOnce() -> Result<Vec<Q>, QE> + Send + 'static,
    FT: FnOnce() -> T + Send + 'static,
    FL: FnOnce() -> Vec<L> + Send + 'static,
    FQG: std::future::Future<Output = QG>,
    FDG: std::future::Future<Output = DG>,
    A: Send + 'static,
    E: Send + 'static,
    Q: Send + 'static,
    QE: Send + 'static,
    T: Send + 'static,
    L: Send + 'static,
{
    let (
        audio_devices,
        qwen_models,
        local_translation,
        custom_local_models,
        qwen_gpus,
        directml_gpus,
    ) = tokio::join!(
        tokio::task::spawn_blocking(list_audio),
        tokio::task::spawn_blocking(list_qwen),
        tokio::task::spawn_blocking(translation_status),
        tokio::task::spawn_blocking(list_custom_local),
        qwen_gpus_fut,
        directml_gpus_fut,
    );
    let audio_devices = audio_devices
        .map_err(|error| McpToolError::new("mcp.internal_error", error.to_string()))?
        .unwrap_or_default();
    let qwen_models = qwen_models.ok().and_then(Result::ok).unwrap_or_default();
    let local_translation = local_translation
        .map_err(|error| McpToolError::new("mcp.internal_error", error.to_string()))?;
    let custom_local_models = custom_local_models
        .map_err(|error| McpToolError::new("mcp.internal_error", error.to_string()))?;
    Ok((
        audio_devices,
        qwen_models,
        local_translation,
        custom_local_models,
        qwen_gpus,
        directml_gpus,
    ))
}

fn build_candidate_config(
    current: &AppConfig,
    patch: &Value,
) -> Result<Box<AppConfig>, McpToolError> {
    if !patch.is_object() {
        return Err(McpToolError::new(
            "mcp.invalid_arguments",
            "patch must be a JSON object",
        ));
    }

    let current_json = serde_json::to_value(current)
        .map_err(|error| McpToolError::new("mcp.internal_error", error.to_string()))?;

    check_protected_patch(current, &current_json, patch)?;

    let mut candidate_json = current_json;
    json_merge_patch(&mut candidate_json, patch);
    check_protected_candidate(current, &candidate_json)?;

    let bytes = serde_json::to_vec(&candidate_json)
        .map_err(|error| McpToolError::new("mcp.internal_error", error.to_string()))?;
    let mut ignored = Vec::new();
    let mut deserializer = serde_json::Deserializer::from_slice(&bytes);
    let update: SettingsUpdate = serde_ignored::deserialize(&mut deserializer, |path| {
        ignored.push(path.to_string());
    })
    .map_err(|error| McpToolError::new("settings.invalid", error.to_string()))?;
    if let Some(path) = ignored.first() {
        return Err(McpToolError::new(
            "settings.invalid",
            format!("Settings patch contains an unknown field: {path}"),
        ));
    }
    if update.schema_version != crate::config::SCHEMA_VERSION {
        return Err(McpToolError::new(
            "settings.invalid",
            "schema_version cannot be modified",
        ));
    }

    let candidate = Box::new(AppConfig {
        schema_version: update.schema_version,
        model_defaults: update.model_defaults,
        learning_ai: update.learning_ai,
        features: update.features,
        server: update.server,
        storage: update.storage,
        conversation_titles: update.conversation_titles,
        audio: update.audio,
        vrchat_chatbox: update.vrchat_chatbox,
        vrchat_context: update.vrchat_context,
        vrchat_player_id: update.vrchat_player_id,
        vad: update.vad,
        asr: update.asr,
        glossary: update.glossary,
        translation: update.translation,
        local_inference: update.local_inference,
        local_translation: update.local_translation,
        mcp: update.mcp,
        lan_server: update.lan_server,
        lan_display: update.lan_display,
        language_presets: update.language_presets,
        osc: update.osc,
        unitext: update.unitext,
        dictionary: update.dictionary,
        anki: update.anki,
        external_api: update.external_api,
        vrcx: update.vrcx,
        vr_overlay: update.vr_overlay,
        ocr: update.ocr,
        vision: update.vision,
        ruby: update.ruby,
    });

    check_protected_app_config(current, &candidate)?;

    Ok(candidate)
}

pub(crate) fn update_settings_with_patch<'a>(
    state: &'a Arc<AppState>,
    patch: Value,
    expected_revision: Option<String>,
    dry_run: bool,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Value, McpToolError>> + Send + 'a>> {
    Box::pin(async move {
        let current = Box::new({
            let mut cfg = state.config.config.read().expect("config lock").clone();
            cfg.resolve_model_assignments();
            cfg
        });
        let candidate = build_candidate_config(&current, &patch)?;

        let current_sanitized = sanitize_config_json(&current);

        if dry_run {
            let rev = Box::pin(dry_run_candidate_update(
                state,
                *candidate.clone(),
                expected_revision,
            ))
            .await
            .map_err(McpToolError::from_op)?;
            let mut preview_candidate = *candidate;
            preview_candidate.resolve_model_assignments();
            let after_sanitized = sanitize_config_json(&preview_candidate);
            let mut changes = Vec::new();
            collect_diff("", &current_sanitized, &after_sanitized, &mut changes);
            return Ok(json!({
                "dry_run": true,
                "revision": revision_token_for(&state.config, rev),
                "change_count": changes.len(),
                "changes": changes,
            }));
        }

        let (rev, committed) = Box::pin(apply_validated_candidate_update(
            state,
            *candidate,
            expected_revision,
        ))
        .await
        .map_err(McpToolError::from_op)?;
        let after_sanitized = sanitize_config_json(&committed);
        let mut changes = Vec::new();
        collect_diff("", &current_sanitized, &after_sanitized, &mut changes);
        Ok(json!({
            "dry_run": false,
            "revision": revision_token_for(&state.config, rev),
            "change_count": changes.len(),
            "changes": changes,
        }))
    })
}

fn sanitize_config_json(config: &AppConfig) -> Value {
    let mut value = serde_json::to_value(config).unwrap_or_else(|_| json!({}));
    if let Some(profiles) = value
        .pointer_mut("/asr/api_profiles")
        .and_then(Value::as_array_mut)
    {
        for profile in profiles {
            if let Some(headers) = profile.get_mut("headers").and_then(Value::as_array_mut) {
                for header in headers {
                    if let Some(obj) = header.as_object_mut()
                        && obj.contains_key("value")
                    {
                        obj.insert("value".into(), Value::String("***".into()));
                    }
                }
            }
        }
    }
    value
}

fn json_merge_patch(target: &mut Value, patch: &Value) {
    let Some(patch_obj) = patch.as_object() else {
        *target = patch.clone();
        return;
    };
    if !target.is_object() {
        *target = Value::Object(Map::new());
    }
    let target_obj = target.as_object_mut().expect("target is object");
    for (key, value) in patch_obj {
        if value.is_null() {
            target_obj.remove(key);
        } else if let Some(existing) = target_obj.get_mut(key) {
            json_merge_patch(existing, value);
        } else {
            let mut empty = Value::Null;
            json_merge_patch(&mut empty, value);
            target_obj.insert(key.clone(), empty);
        }
    }
}

fn protected_field_error(path: &str) -> McpToolError {
    McpToolError::new(
        "mcp.settings_field_protected",
        format!("Settings path '{path}' is protected and cannot be modified via MCP"),
    )
}

fn check_protected_path(patch: &Value, segments: &[&str]) -> Result<(), McpToolError> {
    let mut cursor = patch;
    for (idx, segment) in segments.iter().enumerate() {
        let Some(next) = cursor.get(*segment) else {
            return Ok(());
        };
        let is_leaf = idx + 1 == segments.len();
        if is_leaf || !next.is_object() {
            let path = segments[..=idx].join(".");
            return Err(protected_field_error(&path));
        }
        cursor = next;
    }
    Ok(())
}

fn check_protected_patch(
    current: &AppConfig,
    _current_json: &Value,
    patch: &Value,
) -> Result<(), McpToolError> {
    const PROTECTED_PATHS: &[&[&str]] = &[
        &["schema_version"],
        &["mcp"],
        &["features", "mcp"],
        &["external_api"],
        &["features", "external_api"],
        &["lan_display"],
        &["features", "lan_display"],
        &["server"],
        &["storage", "database_path"],
        &["storage", "model_directory"],
        &["audio", "output", "player_audio", "opus_library_path"],
        &["audio", "output", "player_audio", "pagefile_drive"],
        &["audio", "output", "player_audio", "enabled"],
        &["audio", "output", "player_audio", "enhanced_capture_mode"],
        &["asr", "api_profiles"],
    ];

    for path in PROTECTED_PATHS {
        check_protected_path(patch, path)?;
    }

    if let Some(new_bytes) = patch
        .pointer("/storage/subtitle_history_max_bytes")
        .and_then(Value::as_u64)
        && new_bytes < current.storage.subtitle_history_max_bytes
    {
        return Err(protected_field_error(
            "storage.subtitle_history_max_bytes (cannot decrease quota)",
        ));
    }
    Ok(())
}

fn check_protected_app_config(
    current: &AppConfig,
    candidate: &AppConfig,
) -> Result<(), McpToolError> {
    if candidate.mcp != current.mcp {
        return Err(protected_field_error("mcp"));
    }
    if candidate.features.mcp != current.features.mcp {
        return Err(protected_field_error("features.mcp"));
    }
    if candidate.external_api != current.external_api {
        return Err(protected_field_error("external_api"));
    }
    if candidate.features.external_api != current.features.external_api {
        return Err(protected_field_error("features.external_api"));
    }
    if candidate.lan_display != current.lan_display {
        return Err(protected_field_error("lan_display"));
    }
    if candidate.features.lan_display != current.features.lan_display {
        return Err(protected_field_error("features.lan_display"));
    }
    if candidate.server != current.server {
        return Err(protected_field_error("server"));
    }
    if candidate.storage.database_path != current.storage.database_path {
        return Err(protected_field_error("storage.database_path"));
    }
    if candidate.storage.model_directory != current.storage.model_directory {
        return Err(protected_field_error("storage.model_directory"));
    }
    if candidate.storage.subtitle_history_max_bytes < current.storage.subtitle_history_max_bytes {
        return Err(protected_field_error(
            "storage.subtitle_history_max_bytes (cannot decrease quota)",
        ));
    }
    if candidate.audio.output.player_audio.opus_library_path
        != current.audio.output.player_audio.opus_library_path
    {
        return Err(protected_field_error(
            "audio.output.player_audio.opus_library_path",
        ));
    }
    if candidate.audio.output.player_audio.pagefile_drive
        != current.audio.output.player_audio.pagefile_drive
    {
        return Err(protected_field_error(
            "audio.output.player_audio.pagefile_drive",
        ));
    }
    if candidate.audio.output.player_audio.enabled != current.audio.output.player_audio.enabled {
        return Err(protected_field_error("audio.output.player_audio.enabled"));
    }
    if candidate.audio.output.player_audio.enhanced_capture_mode
        != current.audio.output.player_audio.enhanced_capture_mode
    {
        return Err(protected_field_error(
            "audio.output.player_audio.enhanced_capture_mode",
        ));
    }
    if candidate.asr.api_profiles != current.asr.api_profiles {
        return Err(protected_field_error("asr.api_profiles"));
    }
    Ok(())
}

fn check_protected_candidate(current: &AppConfig, candidate: &Value) -> Result<(), McpToolError> {
    let Some(sources) = candidate
        .pointer("/glossary/sources")
        .and_then(Value::as_array)
    else {
        return Ok(());
    };
    let parsed: Vec<GlossarySource> = serde_json::from_value(Value::Array(sources.clone()))
        .map_err(|error| McpToolError::new("settings.invalid", error.to_string()))?;
    for source in parsed {
        if let GlossarySource::Subscription {
            id,
            url,
            display_name,
            ..
        } = source
        {
            let unchanged = current.glossary.sources.iter().any(|existing| {
                matches!(
                    existing,
                    GlossarySource::Subscription {
                        id: eid,
                        url: eurl,
                        display_name: edisplay,
                        ..
                    } if eid == &id && eurl == &url && edisplay == &display_name
                )
            });
            if !unchanged {
                return Err(McpToolError::new(
                    "mcp.settings_field_protected",
                    "Adding or modifying remote glossary subscription URLs is protected via MCP",
                ));
            }
        }
    }
    Ok(())
}

fn collect_diff(prefix: &str, before: &Value, after: &Value, out: &mut Vec<Value>) {
    if out.len() >= MAX_DIFF_ITEMS || before == after {
        return;
    }
    if let (Some(b_obj), Some(a_obj)) = (before.as_object(), after.as_object()) {
        for (key, b_val) in b_obj {
            if out.len() >= MAX_DIFF_ITEMS {
                break;
            }
            let path = if prefix.is_empty() {
                key.clone()
            } else {
                format!("{prefix}.{key}")
            };
            collect_diff(&path, b_val, a_obj.get(key).unwrap_or(&Value::Null), out);
        }
        for (key, a_val) in a_obj {
            if out.len() >= MAX_DIFF_ITEMS {
                break;
            }
            if !b_obj.contains_key(key) {
                let path = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                collect_diff(&path, &Value::Null, a_val, out);
            }
        }
        return;
    }
    out.push(json!({
        "path": prefix,
        "before": before,
        "after": after,
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_candidate_config_allows_non_protected_audio_siblings_and_preserves_protected_fields() {
        let mut current = AppConfig::default();
        current.audio.output.player_audio.enabled = true;
        current.audio.output.player_audio.enhanced_capture_mode = true;
        current.audio.output.player_audio.opus_library_path = "/opt/vrcs/custom/libopus.so".into();
        current.audio.output.player_audio.pagefile_drive = "D:".into();

        let candidate = build_candidate_config(
            &current,
            &json!({
                "audio": {
                    "output": {
                        "trigger_threshold_dbfs": -40.0,
                        "player_audio": {
                            "max_players": 8,
                            "proximity": { "enabled": true, "radius_m": 15.0 }
                        }
                    }
                }
            }),
        )
        .expect("non-protected sibling patch should succeed");

        assert_eq!(candidate.audio.output.trigger_threshold_dbfs, -40.0);
        assert_eq!(candidate.audio.output.player_audio.max_players, 8);
        assert!(candidate.audio.output.player_audio.proximity.enabled);
        assert_eq!(candidate.audio.output.player_audio.proximity.radius_m, 15.0);
        assert!(candidate.audio.output.player_audio.enabled);
        assert!(candidate.audio.output.player_audio.enhanced_capture_mode);
        assert_eq!(
            candidate.audio.output.player_audio.opus_library_path,
            "/opt/vrcs/custom/libopus.so"
        );
        assert_eq!(candidate.audio.output.player_audio.pagefile_drive, "D:");
    }

    #[test]
    fn build_candidate_config_rejects_enhanced_capture_mode_patch() {
        let current = AppConfig::default();
        let err = build_candidate_config(
            &current,
            &json!({
                "audio": {
                    "output": {
                        "player_audio": {
                            "enhanced_capture_mode": true
                        }
                    }
                }
            }),
        )
        .expect_err("enhanced_capture_mode patch should be rejected");
        assert_eq!(err.code, "mcp.settings_field_protected");
        assert!(
            err.detail
                .contains("audio.output.player_audio.enhanced_capture_mode"),
            "unexpected error detail: {}",
            err.detail
        );
    }

    #[test]
    fn check_protected_app_config_rejects_every_protected_field_mutation() {
        let mut base = AppConfig::default();
        base.audio.output.player_audio.enabled = true;
        base.audio.output.player_audio.opus_library_path = "/opt/vrcs/custom/libopus.so".into();
        base.audio.output.player_audio.pagefile_drive = "D:".into();

        type Mutation = (&'static str, fn(&mut AppConfig));
        let mutations: &[Mutation] = &[
            ("mcp", |c| c.mcp.require_token = false),
            ("features.mcp", |c| c.features.mcp = false),
            ("external_api", |c| c.external_api.enabled = true),
            ("features.external_api", |c| c.features.external_api = false),
            ("server", |c| c.server.port = 9999),
            ("storage.database_path", |c| {
                c.storage.database_path = "evil.db".into()
            }),
            ("storage.model_directory", |c| {
                c.storage.model_directory = "evil_models".into()
            }),
            ("storage.subtitle_history_max_bytes", |c| {
                c.storage.subtitle_history_max_bytes -= 1
            }),
            ("audio.output.player_audio.opus_library_path", |c| {
                c.audio.output.player_audio.opus_library_path.clear()
            }),
            ("audio.output.player_audio.pagefile_drive", |c| {
                c.audio.output.player_audio.pagefile_drive = "C:".into()
            }),
            ("audio.output.player_audio.enabled", |c| {
                c.audio.output.player_audio.enabled = false
            }),
            ("audio.output.player_audio.enhanced_capture_mode", |c| {
                c.audio.output.player_audio.enhanced_capture_mode = true
            }),
            ("asr.api_profiles", |c| {
                c.asr.api_profiles.push(Default::default())
            }),
        ];

        for (label, mutate) in mutations {
            let mut candidate = base.clone();
            mutate(&mut candidate);
            let err = check_protected_app_config(&base, &candidate)
                .expect_err(&format!("expected rejection for {label}"));
            assert_eq!(err.code, "mcp.settings_field_protected", "field={label}");
        }
    }

    #[tokio::test]
    async fn catalog_probes_run_concurrently_off_tokio_worker() {
        use std::sync::Barrier;
        use std::time::Duration;

        let worker_thread = std::thread::current().id();
        let barrier = Arc::new(Barrier::new(4));
        let b1 = Arc::clone(&barrier);
        let b2 = Arc::clone(&barrier);
        let b3 = Arc::clone(&barrier);
        let b4 = Arc::clone(&barrier);

        let (audio, qwen, translation, custom, qwen_gpus, directml_gpus) = tokio::time::timeout(
            Duration::from_secs(5),
            collect_catalog_probes(
                move || -> Result<Vec<&'static str>, &'static str> {
                    assert_ne!(std::thread::current().id(), worker_thread);
                    b1.wait();
                    Ok(vec!["mic"])
                },
                move || -> Result<Vec<&'static str>, &'static str> {
                    assert_ne!(std::thread::current().id(), worker_thread);
                    b2.wait();
                    Ok(vec!["qwen-model"])
                },
                move || {
                    assert_ne!(std::thread::current().id(), worker_thread);
                    b3.wait();
                    "installed"
                },
                move || {
                    assert_ne!(std::thread::current().id(), worker_thread);
                    b4.wait();
                    vec!["llama-model"]
                },
                async { vec!["Vulkan0".to_owned()] },
                async { vec!["DirectML0".to_owned()] },
            ),
        )
        .await
        .expect("catalog probes should execute concurrently without deadlocking")
        .expect("catalog probes should succeed");

        assert_eq!(audio, vec!["mic"]);
        assert_eq!(qwen, vec!["qwen-model"]);
        assert_eq!(translation, "installed");
        assert_eq!(custom, vec!["llama-model"]);
        assert_eq!(qwen_gpus, vec!["Vulkan0"]);
        assert_eq!(directml_gpus, vec!["DirectML0"]);
    }

    #[tokio::test]
    async fn catalog_probes_preserve_error_and_panic_fallbacks() {
        // Audio and Qwen Err values fall back to empty vectors; Qwen panic also falls back to empty.
        let (audio, qwen, translation, custom, _, _) = collect_catalog_probes(
            || -> Result<Vec<&'static str>, &'static str> { Err("audio unavailable") },
            || -> Result<Vec<&'static str>, &'static str> { panic!("qwen panic") },
            || "not_downloaded",
            || vec!["custom"],
            async { Vec::<String>::new() },
            async { Vec::<String>::new() },
        )
        .await
        .expect("recoverable audio/qwen failures should fall back cleanly");
        assert!(audio.is_empty());
        assert!(qwen.is_empty());
        assert_eq!(translation, "not_downloaded");
        assert_eq!(custom, vec!["custom"]);

        // Audio blocking task panic returns mcp.internal_error.
        let audio_panic = collect_catalog_probes(
            || -> Result<Vec<&'static str>, &'static str> { panic!("audio panic") },
            || -> Result<Vec<&'static str>, &'static str> { Ok(vec![]) },
            || "ok",
            Vec::<&'static str>::new,
            async { Vec::<String>::new() },
            async { Vec::<String>::new() },
        )
        .await
        .expect_err("audio panic should return mcp.internal_error");
        assert_eq!(audio_panic.code, "mcp.internal_error");

        // Local translation status blocking task panic returns mcp.internal_error.
        let trans_panic = collect_catalog_probes(
            || -> Result<Vec<&'static str>, &'static str> { Ok(vec![]) },
            || -> Result<Vec<&'static str>, &'static str> { Ok(vec![]) },
            || -> &'static str { panic!("translation panic") },
            Vec::<&'static str>::new,
            async { Vec::<String>::new() },
            async { Vec::<String>::new() },
        )
        .await
        .expect_err("translation panic should return mcp.internal_error");
        assert_eq!(trans_panic.code, "mcp.internal_error");

        // Custom local models blocking task panic returns mcp.internal_error.
        let custom_panic = collect_catalog_probes(
            || -> Result<Vec<&'static str>, &'static str> { Ok(vec![]) },
            || -> Result<Vec<&'static str>, &'static str> { Ok(vec![]) },
            || "ok",
            || -> Vec<&'static str> { panic!("custom models panic") },
            async { Vec::<String>::new() },
            async { Vec::<String>::new() },
        )
        .await
        .expect_err("custom models panic should return mcp.internal_error");
        assert_eq!(custom_panic.code, "mcp.internal_error");
    }
}
