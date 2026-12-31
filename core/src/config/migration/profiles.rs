use crate::providers::{
    self, CAPABILITY_SPEECH_TO_TEXT, CAPABILITY_TEXT_GENERATION, CAPABILITY_TEXT_TRANSLATION,
    DEEPSEEK_PROVIDER, GROQ_PROVIDER, LM_STUDIO_PROVIDER, OLLAMA_PROVIDER,
    OPENAI_COMPATIBLE_PROVIDER, OPENROUTER_PROVIDER,
};

pub(super) fn normalize_profiles(
    asr: &mut serde_json::Map<String, serde_json::Value>,
) -> Result<(), String> {
    let profiles = asr
        .entry("api_profiles")
        .or_insert_with(|| serde_json::json!([]))
        .as_array_mut()
        .ok_or_else(|| "Configuration asr.api_profiles must be an array".to_string())?;
    for profile in profiles {
        let profile = profile
            .as_object_mut()
            .ok_or_else(|| "Configuration API profiles must be objects".to_string())?;
        let legacy_purpose = profile
            .remove("purpose")
            .and_then(|value| value.as_str().map(str::to_owned));
        extract_branded_provider(profile);
        normalize_profile_capabilities(profile, legacy_purpose.as_deref());
    }
    Ok(())
}

fn extract_branded_provider(profile: &mut serde_json::Map<String, serde_json::Value>) {
    let provider = profile
        .get("provider")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    let explicit_brand = match provider {
        GROQ_PROVIDER => Some(GROQ_PROVIDER),
        OPENROUTER_PROVIDER => Some(OPENROUTER_PROVIDER),
        DEEPSEEK_PROVIDER => Some(DEEPSEEK_PROVIDER),
        LM_STUDIO_PROVIDER => Some(LM_STUDIO_PROVIDER),
        OLLAMA_PROVIDER => Some(OLLAMA_PROVIDER),
        _ => None,
    };
    let preset = profile.get("preset_id").and_then(serde_json::Value::as_str);
    let base_url = profile.get("base_url").and_then(serde_json::Value::as_str);
    let brand = explicit_brand.or_else(|| {
        matches!(provider, OPENAI_COMPATIBLE_PROVIDER | "openai")
            .then(|| infer_branded_provider(preset, base_url))
            .flatten()
    });
    let Some(brand) = brand else {
        if provider == "openai" && base_url.is_some_and(|value| !value.trim().is_empty()) {
            profile.insert(
                "provider".into(),
                serde_json::json!(OPENAI_COMPATIBLE_PROVIDER),
            );
        }
        return;
    };
    profile.insert("provider".into(), serde_json::json!(brand));
    match brand {
        LM_STUDIO_PROVIDER | OLLAMA_PROVIDER => {
            profile.insert("auth_mode".into(), serde_json::json!("none"));
            profile.insert("is_local".into(), serde_json::json!(true));
        }
        _ => {
            profile.remove("base_url");
            profile.insert("auth_mode".into(), serde_json::json!("bearer"));
            profile.insert("is_local".into(), serde_json::json!(false));
        }
    }
}

fn normalize_profile_capabilities(
    profile: &mut serde_json::Map<String, serde_json::Value>,
    legacy_purpose: Option<&str>,
) {
    if profile.contains_key("enabled_capabilities") {
        return;
    }
    let provider = profile
        .get("provider")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    let supported = providers::provider_capability_ids(provider).unwrap_or_default();
    let include = |capability: &&str| match legacy_purpose {
        Some("asr") => *capability == CAPABILITY_SPEECH_TO_TEXT,
        Some("llm") => matches!(
            *capability,
            CAPABILITY_TEXT_GENERATION | CAPABILITY_TEXT_TRANSLATION
        ),
        // Legacy purposes predate image input; keep it opt-in.
        Some("shared") | None => *capability != providers::CAPABILITY_IMAGE_UNDERSTANDING,
        Some(_) => false,
    };
    let capabilities = supported
        .into_iter()
        .filter(include)
        .map(serde_json::Value::from)
        .collect();
    profile.insert(
        "enabled_capabilities".into(),
        serde_json::Value::Array(capabilities),
    );
}

pub(super) fn backfill_compatible_preset(object: &mut serde_json::Map<String, serde_json::Value>) {
    let Some(profiles) = object
        .get_mut("asr")
        .and_then(|asr| asr.get_mut("api_profiles"))
        .and_then(|profiles| profiles.as_array_mut())
    else {
        return;
    };
    for profile in profiles {
        let Some(profile) = profile.as_object_mut() else {
            continue;
        };
        let is_compatible =
            profile.get("provider").and_then(|value| value.as_str()) == Some("openai_compatible");
        let has_preset = profile
            .get("preset_id")
            .and_then(|value| value.as_str())
            .is_some_and(|value| !value.trim().is_empty());
        if !is_compatible || has_preset {
            continue;
        }
        let Some(preset) = profile
            .get("base_url")
            .and_then(|value| value.as_str())
            .and_then(infer_compatible_preset)
        else {
            continue;
        };
        profile.insert("preset_id".into(), serde_json::json!(preset));
        if matches!(preset, "lm_studio" | "ollama") {
            profile.insert("auth_mode".into(), serde_json::json!("none"));
            profile.insert("is_local".into(), serde_json::json!(true));
        }
    }
}

fn infer_compatible_preset(value: &str) -> Option<&'static str> {
    infer_branded_provider(None, Some(value))
}

fn infer_branded_provider(preset: Option<&str>, base_url: Option<&str>) -> Option<&'static str> {
    if let Some(provider) = match preset.map(str::trim) {
        Some("groq") => Some(GROQ_PROVIDER),
        Some("openrouter") => Some(OPENROUTER_PROVIDER),
        Some("deepseek") => Some(DEEPSEEK_PROVIDER),
        Some("lm_studio") => Some(LM_STUDIO_PROVIDER),
        Some("ollama") => Some(OLLAMA_PROVIDER),
        _ => None,
    } {
        return Some(provider);
    }
    let value = base_url?;
    if is_official_provider_base_url(
        value,
        "api.deepseek.com",
        &["", "/v1", "/v1/chat/completions"],
    ) {
        return Some(DEEPSEEK_PROVIDER);
    }
    if is_official_provider_base_url(
        value,
        "api.groq.com",
        &["", "/openai/v1", "/openai/v1/chat/completions"],
    ) {
        return Some(GROQ_PROVIDER);
    }
    if is_official_provider_base_url(
        value,
        "openrouter.ai",
        &["/api/v1", "/api/v1/chat/completions"],
    ) {
        return Some(OPENROUTER_PROVIDER);
    }
    let url = reqwest::Url::parse(value.trim()).ok()?;
    let host = url.host_str()?;
    let is_loopback = host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|address| address.is_loopback());
    let path = url.path().trim_end_matches('/');
    if url.scheme() != "http"
        || !is_loopback
        || url.query().is_some()
        || url.fragment().is_some()
        || !matches!(
            path,
            "" | "/v1" | "/v1/chat/completions" | "/v1/audio/transcriptions"
        )
    {
        return None;
    }
    match url.port() {
        Some(1234) => Some(LM_STUDIO_PROVIDER),
        Some(11434) => Some(OLLAMA_PROVIDER),
        _ => None,
    }
}

fn is_official_provider_base_url(value: &str, host: &str, paths: &[&str]) -> bool {
    let Ok(url) = reqwest::Url::parse(value.trim()) else {
        return false;
    };
    let path = url.path().trim_end_matches('/');
    url.scheme() == "https"
        && url
            .host_str()
            .is_some_and(|value| value.eq_ignore_ascii_case(host))
        && url.port_or_known_default() == Some(443)
        && url.query().is_none()
        && url.fragment().is_none()
        && paths.contains(&path)
}
