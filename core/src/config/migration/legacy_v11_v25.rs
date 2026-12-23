use super::profiles::{backfill_compatible_preset, normalize_profiles};
use crate::config::{SCHEMA_VERSION, VrOverlayConfig, default_service_settings};
use crate::providers::{SERVICE_FUN_ASR_REALTIME, SERVICE_OPENAI_REALTIME, SERVICE_QWEN_REALTIME};

pub(super) fn migrate_v11_to_v25(
    version: u64,
    normalized: &mut serde_json::Value,
) -> Result<(), String> {
    match version {
        23..=25 => {
            normalize_v24(normalized)?;
        }
        22 => {
            let object = normalized
                .as_object_mut()
                .ok_or_else(|| "Configuration root must be an object".to_string())?;
            object.insert("schema_version".into(), serde_json::json!(SCHEMA_VERSION));
            normalize_v24(normalized)?;
        }
        21 => {
            let object = normalized
                .as_object_mut()
                .ok_or_else(|| "Configuration root must be an object".to_string())?;
            object.insert(
                "vr_overlay".into(),
                serde_json::to_value(VrOverlayConfig::default())
                    .map_err(|error| error.to_string())?,
            );
            object.insert("schema_version".into(), serde_json::json!(SCHEMA_VERSION));
            normalize_v24(normalized)?;
        }
        20 => {
            let object = normalized
                .as_object_mut()
                .ok_or_else(|| "Configuration root must be an object".to_string())?;
            if let Some(translation) = object
                .get_mut("translation")
                .and_then(serde_json::Value::as_object_mut)
            {
                translation.remove("translate_microphone");
            }
            object.insert("schema_version".into(), serde_json::json!(SCHEMA_VERSION));
            normalize_v24(normalized)?;
        }
        19 => {
            let object = normalized
                .as_object_mut()
                .ok_or_else(|| "Configuration root must be an object".to_string())?;
            object.insert("schema_version".into(), serde_json::json!(SCHEMA_VERSION));
            normalize_v24(normalized)?;
        }
        18 => {
            let object = normalized
                .as_object_mut()
                .ok_or_else(|| "Configuration root must be an object".to_string())?;
            migrate_storage_quota(object)?;
            object.insert("schema_version".into(), serde_json::json!(SCHEMA_VERSION));
            normalize_v24(normalized)?;
        }
        11..=17 => {
            let object = normalized
                .as_object_mut()
                .ok_or_else(|| "Configuration root must be an object".to_string())?;
            backfill_compatible_preset(object);
            backfill_glossary_sources(object)?;
            migrate_storage_quota(object)?;
            object.insert("schema_version".into(), serde_json::json!(SCHEMA_VERSION));
            normalize_v24(normalized)?;
        }
        other => return Err(format!("Unsupported configuration schema v{other}")),
    }
    Ok(())
}

pub(super) fn normalize_v24(value: &mut serde_json::Value) -> Result<(), String> {
    let object = value
        .as_object_mut()
        .ok_or_else(|| "Configuration root must be an object".to_string())?;
    promote_glossary_sources(object)?;
    normalize_translation_targets(object)?;
    let asr = object
        .entry("asr")
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or_else(|| "Configuration asr must be an object".to_string())?;

    normalize_profiles(asr)?;
    normalize_recognition_settings(asr)?;
    object.insert("schema_version".into(), serde_json::json!(SCHEMA_VERSION));
    Ok(())
}

fn normalize_translation_targets(
    object: &mut serde_json::Map<String, serde_json::Value>,
) -> Result<(), String> {
    let translation = object
        .entry("translation")
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or_else(|| "Configuration translation must be an object".to_string())?;
    if translation.contains_key("speaker_targets") {
        return Ok(());
    }

    let target_language = translation
        .remove("target_language")
        .unwrap_or_else(|| serde_json::json!("zh-Hans"));
    let microphone_target_language = translation
        .remove("microphone_target_language")
        .unwrap_or_else(|| target_language.clone());
    let profile_id = translation
        .remove("profile_id")
        .unwrap_or(serde_json::Value::Null);
    let model = translation
        .remove("model")
        .unwrap_or_else(|| serde_json::json!(""));
    let thinking_enabled = translation
        .remove("thinking_enabled")
        .unwrap_or(serde_json::Value::Bool(false));
    let route = |language: serde_json::Value| {
        serde_json::json!({
            "target_language": language,
            "profile_id": profile_id.clone(),
            "model": model.clone(),
            "thinking_enabled": thinking_enabled.clone()
        })
    };
    translation.insert(
        "speaker_targets".into(),
        serde_json::Value::Array(vec![route(target_language)]),
    );
    translation.insert(
        "microphone_targets".into(),
        serde_json::Value::Array(vec![route(microphone_target_language)]),
    );
    Ok(())
}

fn normalize_recognition_settings(
    asr: &mut serde_json::Map<String, serde_json::Value>,
) -> Result<(), String> {
    let backend = asr
        .get("backend")
        .and_then(serde_json::Value::as_str)
        .unwrap_or(SERVICE_QWEN_REALTIME)
        .to_owned();
    if !asr.contains_key("active_profile_id") {
        let active_id = asr
            .get("active_api_profiles")
            .and_then(serde_json::Value::as_object)
            .and_then(|active| match backend.as_str() {
                SERVICE_QWEN_REALTIME | SERVICE_FUN_ASR_REALTIME => active.get("alibaba_cloud"),
                SERVICE_OPENAI_REALTIME => active.get("openai"),
                _ => None,
            })
            .cloned()
            .unwrap_or(serde_json::Value::Null);
        asr.insert("active_profile_id".into(), active_id);
    }

    let mut settings = serde_json::to_value(default_service_settings())
        .map_err(|error| error.to_string())?
        .as_object()
        .cloned()
        .expect("default recognition settings serialize as an object");
    if let Some(existing) = asr
        .get("service_settings")
        .and_then(serde_json::Value::as_object)
    {
        for (service, value) in existing {
            settings.insert(service.clone(), value.clone());
        }
    }
    for (legacy, service) in [
        ("qwen", SERVICE_QWEN_REALTIME),
        ("fun_asr", SERVICE_FUN_ASR_REALTIME),
        ("openai", SERVICE_OPENAI_REALTIME),
    ] {
        if let Some(legacy_value) = asr.get(legacy).and_then(serde_json::Value::as_object) {
            let target = settings
                .entry(service.to_string())
                .or_insert_with(|| serde_json::json!({}))
                .as_object_mut()
                .expect("default recognition service settings are objects");
            if let Some(model) = legacy_value.get("model") {
                target.insert("model".into(), model.clone());
            }
            if let Some(context) = legacy_value.get("context") {
                target.insert("context".into(), context.clone());
            }
        }
    }
    asr.insert(
        "service_settings".into(),
        serde_json::Value::Object(settings),
    );
    asr.remove("active_api_profiles");
    asr.remove("qwen");
    asr.remove("fun_asr");
    asr.remove("openai");
    Ok(())
}

pub(super) fn migrate_storage_quota(
    object: &mut serde_json::Map<String, serde_json::Value>,
) -> Result<(), String> {
    let storage = object
        .entry("storage")
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or_else(|| "Configuration storage must be an object".to_string())?;
    storage.remove("subtitle_history_limit");
    storage
        .entry("subtitle_history_max_bytes")
        .or_insert_with(|| serde_json::json!(crate::config::runtime::DEFAULT_HISTORY_MAX_BYTES));
    Ok(())
}

pub(super) fn backfill_glossary_sources(
    object: &mut serde_json::Map<String, serde_json::Value>,
) -> Result<(), String> {
    let translation = object
        .entry("translation")
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or_else(|| "Configuration translation must be an object".to_string())?;
    let prompt = translation
        .entry("prompt")
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or_else(|| "Configuration translation.prompt must be an object".to_string())?;
    let glossary = prompt.remove("glossary");
    let subscription_url = prompt.remove("glossary_source_url");
    let existing_sources = prompt
        .remove("glossary_sources")
        .unwrap_or_else(|| serde_json::json!([]))
        .as_array()
        .cloned()
        .ok_or_else(|| {
            "Configuration translation.prompt.glossary_sources must be an array".to_string()
        })?;
    let mut sources = Vec::new();
    if let Some(entries) = glossary
        && !entries.as_array().is_some_and(Vec::is_empty)
    {
        sources.push(serde_json::json!({
            "id": "legacy-local",
            "type": "local",
            "name": "Local glossary",
            "enabled": true,
            "entries": entries
        }));
    }
    if let Some(url) = subscription_url.filter(|value| !value.is_null()) {
        sources.push(serde_json::json!({
            "id": "legacy-subscription",
            "type": "subscription",
            "url": url,
            "display_name": null,
            "enabled": true
        }));
    }
    sources.extend(existing_sources);
    prompt.insert("glossary_sources".into(), serde_json::Value::Array(sources));
    Ok(())
}

fn promote_glossary_sources(
    object: &mut serde_json::Map<String, serde_json::Value>,
) -> Result<(), String> {
    let sources = object
        .get_mut("translation")
        .and_then(serde_json::Value::as_object_mut)
        .and_then(|translation| translation.get_mut("prompt"))
        .and_then(serde_json::Value::as_object_mut)
        .and_then(|prompt| prompt.remove("glossary_sources"));
    if sources.as_ref().is_some_and(|sources| !sources.is_array()) {
        return Err("Configuration translation.prompt.glossary_sources must be an array".into());
    }
    let glossary = object
        .entry("glossary")
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or_else(|| "Configuration glossary must be an object".to_string())?;
    let existing_sources = glossary
        .entry("sources")
        .or_insert_with(|| serde_json::json!([]))
        .as_array_mut()
        .ok_or_else(|| "Configuration glossary.sources must be an array".to_string())?;
    if let Some(sources) = sources {
        existing_sources.extend(
            sources
                .as_array()
                .expect("validated glossary sources")
                .iter()
                .cloned(),
        );
    }
    Ok(())
}
