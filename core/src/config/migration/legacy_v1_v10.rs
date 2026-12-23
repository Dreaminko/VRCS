use serde::Deserialize;

use super::finalize::fix_colliding_ports;
use super::legacy_v11_v25::{backfill_glossary_sources, normalize_v24};
use super::profiles::backfill_compatible_preset;
use crate::config::recognition::{default_device, default_language};
use crate::config::{
    AppConfig, AsrConfig, AudioConfig, ManagedQwenConfig, MicrophoneConfig, OutputConfig,
    QWEN_MANAGED_BACKEND, SCHEMA_VERSION, ServerConfig, StorageConfig,
};

#[derive(Debug, Clone, Deserialize)]
struct LegacyAsrConfig {
    #[serde(default = "default_language")]
    language: String,
    #[serde(default = "default_device")]
    device: String,
}

impl Default for LegacyAsrConfig {
    fn default() -> Self {
        Self {
            language: default_language(),
            device: default_device(),
        }
    }
}

pub(super) fn migrate_v1(raw: &serde_json::Value) -> AppConfig {
    let defaults = AppConfig::default();
    let microphone_device_id = raw
        .get("microphone_device_id")
        .and_then(|value| value.as_i64());
    let vrchat_only = raw
        .get("vrchat_only")
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    let legacy_asr: LegacyAsrConfig = serde_json::from_value(
        raw.get("asr")
            .cloned()
            .unwrap_or_else(|| serde_json::json!({})),
    )
    .unwrap_or_default();

    let mut config = AppConfig {
        server: ServerConfig {
            host: raw
                .get("host")
                .and_then(|value| value.as_str())
                .map(str::to_owned)
                .unwrap_or_else(|| defaults.server.host.clone()),
            port: raw
                .get("port")
                .and_then(|value| value.as_u64())
                .map(|value| value as u16)
                .unwrap_or(defaults.server.port),
        },
        storage: StorageConfig {
            database_path: raw
                .get("database_path")
                .and_then(|value| value.as_str())
                .map(str::to_owned)
                .unwrap_or_else(|| defaults.storage.database_path.clone()),
            model_directory: raw
                .get("model_directory")
                .and_then(|value| value.as_str())
                .map(str::to_owned)
                .unwrap_or_else(|| "models/whisper".into()),
            subtitle_history_max_bytes: defaults.storage.subtitle_history_max_bytes,
            model_download_source: defaults.storage.model_download_source,
        },
        audio: AudioConfig {
            sample_rate: raw
                .get("sample_rate")
                .and_then(|value| value.as_u64())
                .map(|value| value as u32)
                .unwrap_or(defaults.audio.sample_rate),
            output: OutputConfig {
                mode: if vrchat_only {
                    "vrchat".into()
                } else {
                    "system".into()
                },
                device_id: if vrchat_only {
                    None
                } else {
                    raw.get("audio_device_id").and_then(|value| value.as_i64())
                },
                ..OutputConfig::default()
            },
            microphone: MicrophoneConfig {
                mode: if microphone_device_id.is_some() {
                    "device".into()
                } else {
                    "disabled".into()
                },
                device_id: microphone_device_id,
                ..MicrophoneConfig::default()
            },
        },
        asr: asr_from_legacy(legacy_asr),
        ..AppConfig::default()
    };
    fix_colliding_ports(&mut config);
    config
}

pub(super) fn preferred_languages_from_legacy(language: &str) -> Vec<String> {
    let trimmed = language.trim();
    if trimmed.is_empty() || trimmed == "auto" {
        Vec::new()
    } else {
        vec![trimmed.to_owned()]
    }
}

fn asr_from_legacy(legacy: LegacyAsrConfig) -> AsrConfig {
    let languages = preferred_languages_from_legacy(&legacy.language);
    AsrConfig {
        backend: QWEN_MANAGED_BACKEND.into(),
        speaker_languages: languages.clone(),
        microphone_languages: languages,
        managed_qwen: ManagedQwenConfig {
            device: if legacy.device == "cpu" {
                "cpu"
            } else {
                "auto"
            }
            .into(),
            ..ManagedQwenConfig::default()
        },
        ..AsrConfig::default()
    }
}

pub(super) fn migrate_v2_or_v3_value(raw: &serde_json::Value) -> Result<serde_json::Value, String> {
    let legacy: LegacyAsrConfig = serde_json::from_value(
        raw.get("asr")
            .cloned()
            .unwrap_or_else(|| serde_json::json!({})),
    )
    .map_err(|error| error.to_string())?;
    let mut value = raw.clone();
    let object = value
        .as_object_mut()
        .ok_or_else(|| "Configuration root must be an object".to_string())?;
    object.insert("schema_version".into(), serde_json::json!(SCHEMA_VERSION));
    object.insert(
        "asr".into(),
        serde_json::to_value(asr_from_legacy(legacy)).map_err(|error| error.to_string())?,
    );
    backfill_glossary_sources(object)?;
    normalize_v24(&mut value)?;
    Ok(value)
}

pub(super) fn migrate_v4_or_v5_value(raw: &serde_json::Value) -> Result<serde_json::Value, String> {
    let mut value = raw.clone();
    let object = value
        .as_object_mut()
        .ok_or_else(|| "Configuration root must be an object".to_string())?;
    object.insert("schema_version".into(), serde_json::json!(SCHEMA_VERSION));
    let asr = object
        .entry("asr")
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or_else(|| "Configuration asr must be an object".to_string())?;
    let qwen = asr
        .entry("qwen")
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or_else(|| "Configuration asr.qwen must be an object".to_string())?;
    let region = qwen
        .remove("region")
        .unwrap_or_else(|| serde_json::json!("china_beijing"));
    let workspace_id = qwen
        .remove("workspace_id")
        .unwrap_or_else(|| serde_json::json!(""));
    asr.insert(
        "api_profiles".into(),
        serde_json::json!([
            {
                "id": "legacy-alibaba-cloud",
                "name": "Alibaba Cloud",
                "provider": "alibaba_cloud",
                "region": region,
                "workspace_id": workspace_id
            },
            {
                "id": "legacy-openai",
                "name": "OpenAI",
                "provider": "openai"
            }
        ]),
    );
    asr.insert(
        "active_api_profiles".into(),
        serde_json::json!({
            "alibaba_cloud": "legacy-alibaba-cloud",
            "openai": "legacy-openai"
        }),
    );
    backfill_glossary_sources(object)?;
    normalize_v24(&mut value)?;
    Ok(value)
}

pub(super) fn migrate_v6_to_v10_value(
    raw: &serde_json::Value,
) -> Result<serde_json::Value, String> {
    let mut value = raw.clone();
    let object = value
        .as_object_mut()
        .ok_or_else(|| "Configuration root must be an object".to_string())?;
    let translation = object
        .entry("translation")
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or_else(|| "Configuration translation must be an object".to_string())?;
    let microphone_target = translation
        .get("target_language")
        .cloned()
        .unwrap_or_else(|| serde_json::json!("zh-Hans"));
    translation
        .entry("microphone_target_language")
        .or_insert(microphone_target);
    if let Some(profiles) = object
        .get_mut("asr")
        .and_then(|asr| asr.get_mut("api_profiles"))
        .and_then(|profiles| profiles.as_array_mut())
    {
        for profile in profiles {
            let Some(profile) = profile.as_object_mut() else {
                continue;
            };
            let is_compatible = profile.get("provider").and_then(|value| value.as_str())
                == Some("openai")
                && profile
                    .get("base_url")
                    .and_then(|value| value.as_str())
                    .is_some_and(|value| !value.trim().is_empty());
            if is_compatible {
                profile.insert("provider".into(), serde_json::json!("openai_compatible"));
                profile.insert("purpose".into(), serde_json::json!("llm"));
            }
        }
    }
    backfill_compatible_preset(object);
    backfill_glossary_sources(object)?;
    object.insert("schema_version".into(), serde_json::json!(SCHEMA_VERSION));
    normalize_v24(&mut value)?;
    Ok(value)
}
