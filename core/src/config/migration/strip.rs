use super::legacy_v1_v10::preferred_languages_from_legacy;
use crate::config::QWEN_MANAGED_BACKEND;

pub(in crate::config) const LEGACY_WRIST_MENU_FIELDS: [&str; 3] =
    ["wrap_angle_deg", "axial_offset_m", "radius_m"];

pub(super) fn strip_legacy_pre_schema_fields(
    version: u64,
    normalized: &mut serde_json::Value,
) -> Result<(), String> {
    normalize_translation_default(normalized)?;
    normalize_removed_whisper(normalized)?;
    if version >= 4 {
        normalize_asr_preferred_languages(normalized);
    }
    if let Some(features) = normalized
        .get_mut("features")
        .and_then(serde_json::Value::as_object_mut)
    {
        let osc_disabled = features.remove("osc_chatbox") == Some(false.into());
        if osc_disabled
            && let Some(osc) = normalized
                .get_mut("osc")
                .and_then(serde_json::Value::as_object_mut)
        {
            osc.insert("enabled".into(), false.into());
        }
    }
    Ok(())
}

pub(super) fn strip_unconditional_legacy_fields(normalized: &mut serde_json::Value) {
    if let Some(features) = normalized
        .get_mut("features")
        .and_then(serde_json::Value::as_object_mut)
    {
        features.remove("microphone_speaker_filter");
    }
    if let Some(microphone) = normalized
        .get_mut("audio")
        .and_then(|audio| audio.get_mut("microphone"))
        .and_then(serde_json::Value::as_object_mut)
    {
        microphone.remove("speaker_filter_enabled");
    }
    if let Some(player_audio) = normalized
        .get_mut("audio")
        .and_then(|audio| audio.get_mut("output"))
        .and_then(|output| output.get_mut("player_audio"))
        .and_then(serde_json::Value::as_object_mut)
    {
        player_audio.remove("selected_tracks");
    }
    let legacy_ocr = normalized
        .get_mut("vr_overlay")
        .and_then(serde_json::Value::as_object_mut)
        .and_then(|overlay| overlay.remove("ocr"));
    if let Some(ocr) = legacy_ocr {
        normalized
            .as_object_mut()
            .unwrap()
            .entry("ocr")
            .or_insert(ocr);
    }
    if let Some(ocr) = normalized
        .get_mut("ocr")
        .and_then(serde_json::Value::as_object_mut)
    {
        ocr.remove("backend");
    }
    if let Some(vision) = normalized
        .get_mut("vision")
        .and_then(serde_json::Value::as_object_mut)
    {
        vision.remove("asr");
    }
    if let Some(overlay) = normalized.get_mut("vr_overlay") {
        for surface in ["headset", "wrist"] {
            if let Some(settings) = overlay
                .get_mut(surface)
                .and_then(serde_json::Value::as_object_mut)
            {
                settings.remove("content_mode");
            }
        }
        if let Some(wrist_menu) = overlay
            .get_mut("wrist_menu")
            .and_then(serde_json::Value::as_object_mut)
        {
            for field in LEGACY_WRIST_MENU_FIELDS {
                wrist_menu.remove(field);
            }
        }
    }
}

fn normalize_removed_whisper(value: &mut serde_json::Value) -> Result<(), String> {
    let object = value
        .as_object_mut()
        .ok_or("Configuration root must be an object")?;
    let storage = object
        .entry("storage")
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or("Configuration storage must be an object")?;
    storage
        .entry("model_directory")
        .or_insert_with(|| serde_json::json!("models/whisper"));
    if let Some(asr) = object
        .get_mut("asr")
        .and_then(serde_json::Value::as_object_mut)
    {
        if asr.get("backend").and_then(serde_json::Value::as_str) == Some("local_whisper") {
            if !asr.contains_key("managed_qwen") {
                let device = asr
                    .get("local")
                    .and_then(|local| local.get("device"))
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("auto");
                asr.insert(
                    "managed_qwen".into(),
                    serde_json::json!({
                        "package_id": "qwen3-asr-0.6b-q8_0",
                        "device": if device == "cpu" { "cpu" } else { "auto" }
                    }),
                );
            }
            asr.insert("backend".into(), serde_json::json!(QWEN_MANAGED_BACKEND));
            asr.insert("active_profile_id".into(), serde_json::Value::Null);
        }
        asr.remove("local");
        asr.remove("cloud_failure_policy");
    }
    Ok(())
}

fn normalize_translation_default(value: &mut serde_json::Value) -> Result<(), String> {
    let Some(defaults) = value
        .get_mut("model_defaults")
        .and_then(serde_json::Value::as_object_mut)
    else {
        return Ok(());
    };
    if !defaults.contains_key("translation")
        && let Some(text) = defaults.get("text").cloned()
    {
        defaults.insert("translation".into(), text);
    }
    Ok(())
}

fn legacy_or_list_languages(
    object: &mut serde_json::Map<String, serde_json::Value>,
    list_key: &str,
    legacy_key: &str,
) -> Option<serde_json::Value> {
    if let Some(list) = object.remove(list_key)
        && list.is_array()
    {
        return Some(list);
    }
    object
        .remove(legacy_key)
        .and_then(|value| value.as_str().map(preferred_languages_from_legacy))
        .map(|list| serde_json::json!(list))
}

fn fill_missing_language_pair(
    object: &mut serde_json::Map<String, serde_json::Value>,
    speaker_key: &str,
    microphone_key: &str,
    list_key: &str,
    legacy_key: &str,
) {
    let Some(languages) = legacy_or_list_languages(object, list_key, legacy_key) else {
        return;
    };
    if !object.contains_key(speaker_key) {
        object.insert(speaker_key.into(), languages.clone());
    }
    if !object.contains_key(microphone_key) {
        object.insert(microphone_key.into(), languages);
    }
}

fn normalize_asr_preferred_languages(value: &mut serde_json::Value) {
    if let Some(asr) = value
        .get_mut("asr")
        .and_then(serde_json::Value::as_object_mut)
    {
        fill_missing_language_pair(
            asr,
            "speaker_languages",
            "microphone_languages",
            "preferred_languages",
            "language",
        );
    }
    if let Some(presets) = value
        .get_mut("language_presets")
        .and_then(serde_json::Value::as_array_mut)
    {
        for preset in presets {
            if let Some(object) = preset.as_object_mut() {
                fill_missing_language_pair(
                    object,
                    "speaker_recognition_languages",
                    "microphone_recognition_languages",
                    "recognition_languages",
                    "recognition_language",
                );
            }
        }
    }
}
