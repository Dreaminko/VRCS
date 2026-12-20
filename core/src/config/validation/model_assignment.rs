use super::shared::contains_control;
use crate::config::{AppConfig, ModelSelection, TranslationBackend};

pub(super) fn validate_model_assignments(config: &AppConfig) -> Result<(), String> {
    for (name, backend, profile_id, model) in [
        (
            "model_defaults.text",
            config.model_defaults.text.backend,
            &config.model_defaults.text.profile_id,
            &config.model_defaults.text.model,
        ),
        (
            "model_defaults.translation",
            config.model_defaults.translation.backend,
            &config.model_defaults.translation.profile_id,
            &config.model_defaults.translation.model,
        ),
        (
            "model_defaults.vision",
            config.model_defaults.vision.backend,
            &config.model_defaults.vision.profile_id,
            &config.model_defaults.vision.model,
        ),
        (
            "translation.model_selection",
            config.translation.model_selection.backend,
            &config.translation.model_selection.profile_id,
            &config.translation.model_selection.model,
        ),
        (
            "ocr.model_selection",
            config.ocr.model_selection.backend,
            &config.ocr.model_selection.profile_id,
            &config.ocr.model_selection.model,
        ),
        (
            "learning_ai",
            TranslationBackend::Api,
            &config.learning_ai.profile_id,
            &config.learning_ai.model,
        ),
    ] {
        if name.starts_with("model_defaults.")
            && name != "model_defaults.translation"
            && backend != TranslationBackend::Api
        {
            return Err(format!("{name} does not support the local PLaMo backend"));
        }
        if profile_id
            .as_ref()
            .is_some_and(|id| id.is_empty() || id.len() > 64 || contains_control(id))
        {
            return Err(format!("Invalid {name}.profile_id"));
        }
        if model.len() > 200 || contains_control(model) || model.trim() != model {
            return Err(format!(
                "{name}.model must be a single-line identifier of at most 200 bytes"
            ));
        }
    }
    if config.model_defaults.translation.backend == TranslationBackend::PlamoLocal {
        if config.model_defaults.translation.profile_id.is_some() {
            return Err(
                "model_defaults.translation cannot select an API profile for local PLaMo translation"
                    .into(),
            );
        }
        if config.model_defaults.translation.model != crate::translation::MODEL_ID {
            return Err(format!(
                "model_defaults.translation.model must be {}",
                crate::translation::MODEL_ID
            ));
        }
    }
    if let Some(control) = &config.learning_ai.reasoning_control {
        control.validate()?;
    }
    crate::gpu::validate_gpu_preference(&config.local_inference.gpu_preference)?;
    if !matches!(
        config.local_translation.device.as_str(),
        "cpu" | "auto" | "gpu"
    ) {
        return Err("Local translation device must be cpu, auto, or gpu".into());
    }
    if let Some(gpu_device) = &config.local_translation.gpu_device {
        crate::gpu::validate_gpu_preference(gpu_device)?;
    }
    if let Some(gpu_device) = &config.ocr.gpu_device {
        crate::gpu::validate_gpu_preference(gpu_device)?;
    }
    validate_translation_selection(
        "translation.model_selection",
        &config.translation.model_selection,
    )?;
    validate_translation_selection("ocr.model_selection", &config.ocr.model_selection)?;
    Ok(())
}

fn validate_translation_selection(name: &str, selection: &ModelSelection) -> Result<(), String> {
    if selection.use_default_model || selection.backend == TranslationBackend::Api {
        return Ok(());
    }
    if selection.profile_id.is_some() {
        return Err(format!(
            "{name} cannot select an API profile for local PLaMo translation"
        ));
    }
    if selection.model != crate::translation::MODEL_ID {
        return Err(format!(
            "{name}.model must be {}",
            crate::translation::MODEL_ID
        ));
    }
    Ok(())
}
