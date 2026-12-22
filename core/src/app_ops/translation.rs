use crate::runtime::ServiceContext;
use crate::translation::TranslationError;

pub(crate) async fn translate_chatbox_text(
    state: &ServiceContext,
    text: &str,
    source_language: Option<&str>,
    target_language: Option<&str>,
) -> Result<crate::translation::TranslationResult, TranslationError> {
    let global = state.config.config.read().expect("config lock").clone();
    let config = state
        .config
        .language_session
        .read()
        .expect("language session lock")
        .apply_to(&global);
    let prompt_config = config.translation.prompt.clone();
    let vrchat_context = config.vrchat_context.clone();
    let include_vrcx =
        config.features.vrcx && config.vrcx.enabled && config.vrcx.include_in_llm_context;
    let room_snapshot = state.content.room_context.snapshot();
    let vrcx = state.integrations.vrcx.clone();
    let (context, room_context) = state
        .content
        .db_read_call(move |db| {
            Ok(crate::translation::context::load_translation_context(
                db,
                &prompt_config,
                None,
                &vrcx,
                include_vrcx,
                &vrchat_context,
                &room_snapshot,
                None,
            ))
        })
        .await
        .map_err(|error| TranslationError {
            code: "translation.context_load_failed",
            detail: error.to_string(),
            retryable: false,
            retry_after: None,
        })?;
    let mut target = config
        .translation
        .microphone_targets
        .first()
        .cloned()
        .ok_or_else(|| TranslationError {
            code: "translation.not_configured",
            detail: "No microphone translation target is configured".into(),
            retryable: false,
            retry_after: None,
        })?;
    if let Some(language) = target_language {
        target.target_language = language.to_owned();
    }
    state
        .content
        .translation_service
        .translate_request(crate::translation::TranslationRequest {
            target_config: &target,
            prompt: &config.translation.prompt,
            profiles: &config.asr.api_profiles,
            text,
            source_language,
            context: &context,
            room_context: room_context.as_ref(),
            on_progress: None,
            skip_same_language_check: false,
        })
        .await
}
