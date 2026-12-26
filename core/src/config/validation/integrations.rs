use crate::config::{
    AnkiConfig, ChatboxMessageFormat, ChatboxOverflowPolicy, FeatureConfig,
    MAX_CUSTOM_FORMAT_LENGTH, OscConfig, UniTextConfig, validate_custom_format,
};

pub(super) fn validate_osc(
    osc: &OscConfig,
    unitext: &UniTextConfig,
    features: &FeatureConfig,
) -> Result<(), String> {
    if osc.port == 0 {
        return Err("OSC port must be between 1 and 65535".into());
    }
    if osc.inbound.port == 0 {
        return Err("OSC inbound port must be between 1 and 65535".into());
    }
    let inbound_effective = features.osc_inbound && osc.inbound.enabled;
    let unitext_effective = features.unitext && unitext.enabled;
    if inbound_effective {
        if osc.inbound.port == osc.port {
            return Err("OSC inbound port cannot match the VRChat OSC output port".into());
        }
        if unitext_effective && osc.inbound.port == unitext.port {
            return Err("OSC inbound port cannot match the UniText OSC port".into());
        }
        if unitext_effective && osc.inbound.port == 9001 {
            return Err("OSC inbound port 9001 conflicts with the UniText OSC receive port".into());
        }
    }
    if !["preferred_only", "round_robin", "all_languages"]
        .contains(&osc.translation_strategy.as_str())
    {
        return Err(format!(
            "Unsupported OSC translation strategy: {}",
            osc.translation_strategy
        ));
    }
    if osc.message_format == ChatboxMessageFormat::Custom {
        validate_custom_format(osc.custom_format.as_deref().unwrap_or_default())?;
    } else if let Some(custom) = osc.custom_format.as_deref()
        && custom.chars().count() > MAX_CUSTOM_FORMAT_LENGTH
    {
        return Err(format!(
            "OSC custom format cannot exceed {} characters",
            MAX_CUSTOM_FORMAT_LENGTH
        ));
    }
    if osc.overflow_policy == ChatboxOverflowPolicy::Block {
        return Err("OSC overflow_policy must be smart_truncate or split".into());
    }
    if !(2..=60).contains(&osc.chunk_interval_seconds) {
        return Err("OSC chunk_interval_seconds must be between 2 and 60".into());
    }
    Ok(())
}

pub(super) fn validate_unitext(unitext: &UniTextConfig) -> Result<(), String> {
    if unitext.port == 0 {
        return Err("UniText OSC port must be between 1 and 65535".into());
    }
    if !["auto", "lite", "compact", "balanced", "standard", "turbo"]
        .contains(&unitext.tier.as_str())
    {
        return Err(format!("Unsupported UniText tier: {}", unitext.tier));
    }
    if !(80..=500).contains(&unitext.interval_ms) {
        return Err("UniText interval_ms must be between 80 and 500".into());
    }
    if unitext.clear_after_seconds > 300 {
        return Err("UniText clear_after_seconds must be between 0 and 300".into());
    }
    Ok(())
}

pub(super) fn validate_anki(anki: &AnkiConfig) -> Result<(), String> {
    if anki.port == 0 {
        return Err("AnkiConnect port must be between 1 and 65535".into());
    }
    for (label, value) in [
        ("deck", &anki.deck),
        ("note type", &anki.model),
        ("front field", &anki.front_field),
        ("back field", &anki.back_field),
    ] {
        if value.chars().count() > 100 || value.chars().any(char::is_control) {
            return Err(format!(
                "Anki {label} name cannot exceed 100 characters or contain control characters"
            ));
        }
    }
    if !anki.front_field.trim().is_empty()
        && !anki.back_field.trim().is_empty()
        && anki.front_field == anki.back_field
    {
        return Err("Anki front and back fields cannot map to the same field".into());
    }
    Ok(())
}
