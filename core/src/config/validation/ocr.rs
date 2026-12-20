use std::collections::HashSet;

use super::SettingsValidationError;
use super::shared::{
    WristGeometry, WristGeometrySpec, WristHandError, contains_control, validate_range,
    validate_wrist_geometry,
};
use super::translation::validate_translation_targets;
use crate::config::{AppConfig, TranslationTargetConfig};
use crate::providers;

pub(super) fn validate_ocr(config: &AppConfig) -> Result<(), SettingsValidationError> {
    let ocr = &config.ocr;
    if !(5..=120).contains(&ocr.timeout_seconds)
        || !ocr.minimum_confidence.is_finite()
        || !(0.0..=1.0).contains(&ocr.minimum_confidence)
        || !ocr.region_fraction.is_finite()
        || !(0.1..=1.0).contains(&ocr.region_fraction)
        || !ocr.display_seconds.is_finite()
        || !(1.0..=120.0).contains(&ocr.display_seconds)
        || !ocr.background_opacity.is_finite()
        || !(0.0..=1.0).contains(&ocr.background_opacity)
    {
        return Err("OCR settings are outside the supported bounds".into());
    }
    if ocr.shortcut.trim().is_empty() || ocr.shortcut.len() > 64 {
        return Err("OCR shortcut must contain 1 to 64 characters".into());
    }
    if ocr.use_vision_model {
        validate_ocr_vision_targets(&ocr.targets)?;
    } else {
        validate_translation_targets(
            "ocr",
            &ocr.targets,
            &config.asr.api_profiles,
            false,
            config.ocr.model_selection.use_default_model,
            "",
        )?;
    }
    validate_ocr_vision(config)?;
    if let Some(wrist) = &ocr.wrist {
        validate_wrist_geometry(
            WristGeometry::from(wrist),
            WristGeometrySpec {
                field_prefix: "OCR wrist ",
                hand_error: WristHandError::Detailed("OCR wrist"),
            },
        )?;
    }
    Ok(())
}

fn validate_ocr_vision_targets(targets: &[TranslationTargetConfig]) -> Result<(), String> {
    if targets.len() > 3 {
        return Err("OCR vision targets cannot exceed 3 entries".into());
    }
    let mut languages = HashSet::new();
    for target in targets {
        if !languages.insert(target.target_language.to_ascii_lowercase()) {
            return Err("OCR vision target languages must be unique".into());
        }
        if !providers::is_valid_translation_language(&target.target_language) {
            return Err(format!(
                "Invalid ocr translation target language: {}",
                target.target_language
            ));
        }
    }
    Ok(())
}

fn validate_ocr_vision(config: &AppConfig) -> Result<(), String> {
    let ocr = &config.ocr;
    let vm = &ocr.vision_model;
    if let Some(control) = &vm.reasoning_control {
        control.validate()?;
    }
    if vm.model.len() > 256 || contains_control(&vm.model) {
        return Err(
            "ocr.vision_model.model must not exceed 256 characters or contain control characters"
                .into(),
        );
    }
    if let Some(id) = vm
        .profile_id
        .as_ref()
        .filter(|_| ocr.use_vision_model || !vm.use_default_model)
    {
        let profile = providers::find_profile(&config.asr.api_profiles, id)
            .ok_or_else(|| format!("Unknown ocr.vision_model.profile_id: {id}"))?;
        providers::resolve_profile_capability(
            profile.as_ref(),
            providers::CAPABILITY_IMAGE_UNDERSTANDING,
        )
        .map_err(|detail| {
            format!("ocr.vision_model.profile_id requires image_understanding: {detail}")
        })?;
    }
    if ocr.use_vision_model
        && ocr.master_enabled
        && (ocr.enabled || ocr.desktop_enabled)
        && (vm
            .profile_id
            .as_deref()
            .is_none_or(|id| id.trim().is_empty())
            || vm.model.trim().is_empty())
    {
        return Err("Select an image understanding profile and model for OCR vision mode".into());
    }
    Ok(())
}

pub(super) fn validate_vision(config: &AppConfig) -> Result<(), String> {
    let vision = &config.vision;
    if let Some(control) = &vision.reasoning_control {
        control.validate()?;
    }
    if vision.desktop_shortcut.trim().is_empty() || vision.desktop_shortcut.len() > 64 {
        return Err("Vision desktop shortcut must contain 1 to 64 characters".into());
    }
    for (field, value, min, max) in [
        (
            "max_capture_seconds",
            vision.max_capture_seconds as u64,
            1,
            120,
        ),
        (
            "asr_finalize_timeout_ms",
            vision.asr_finalize_timeout_ms,
            100,
            120_000,
        ),
        (
            "request_timeout_seconds",
            vision.request_timeout_seconds as u64,
            1,
            600,
        ),
        (
            "max_output_tokens",
            vision.max_output_tokens as u64,
            0,
            32_768,
        ),
        ("image_max_edge", vision.image_max_edge as u64, 64, 8192),
        (
            "image_max_bytes",
            vision.image_max_bytes as u64,
            1024,
            20_971_520,
        ),
    ] {
        if !(min..=max).contains(&value) {
            return Err(format!("vision.{field} must be between {min} and {max}"));
        }
    }
    validate_range("vision.display_seconds", vision.display_seconds, 1.0, 120.0)?;
    if vision.answer_language.trim().is_empty()
        || vision.answer_language.len() > 64
        || contains_control(&vision.answer_language)
    {
        return Err(
            "vision.answer_language must contain 1 to 64 characters without control characters"
                .into(),
        );
    }
    if vision.system_prompt.trim().is_empty() || vision.system_prompt.chars().count() > 20_000 {
        return Err("vision.system_prompt must contain 1 to 20000 characters".into());
    }
    if vision.model.len() > 256 || contains_control(&vision.model) {
        return Err(
            "vision.model must not exceed 256 characters or contain control characters".into(),
        );
    }
    if let Some(id) = vision
        .profile_id
        .as_ref()
        .filter(|_| vision.enabled || !vision.use_default_model)
    {
        let profile = providers::find_profile(&config.asr.api_profiles, id)
            .ok_or_else(|| format!("Unknown vision.profile_id: {id}"))?;
        providers::resolve_profile_capability(
            profile.as_ref(),
            providers::CAPABILITY_IMAGE_UNDERSTANDING,
        )
        .map_err(|detail| format!("vision.profile_id requires image_understanding: {detail}"))?;
    }
    if let Some(wrist) = &vision.wrist {
        validate_wrist_geometry(
            WristGeometry::from(wrist),
            WristGeometrySpec {
                field_prefix: "vision.wrist.",
                hand_error: WristHandError::Combined("Unsupported vision wrist hand"),
            },
        )?;
    }
    Ok(())
}
