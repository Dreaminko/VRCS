//! Subtitle translation orchestration. Dedicated translation APIs are adapted here; general LLM calls are delegated to the `llm` module.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use crate::config::{
    ApiProfile, AppConfig, TranslationBackend, TranslationPromptConfig, TranslationTargetConfig,
};
use crate::credentials;
use crate::llm::{LlmClient, LlmProgress, LlmRequest};
use crate::models::{SubtitleTranslation, now_iso8601};
use crate::providers::{self, CAPABILITY_TEXT_TRANSLATION, OPENAI_PROVIDER, ServiceAdapter};

pub(crate) mod context;
mod deepl;
mod dispatcher;
mod local_models;
mod microsoft;
mod plamo;
mod plamo_runtime;
mod prompt;

pub use dispatcher::TranslationDispatcher;
pub(crate) use local_models::LocalTranslationModels;
pub(crate) use plamo::{
    MODEL_ID, MODEL_REVISION, PROMPT_VERSION, SUPPORTED_LANGUAGE_CODES,
    build_prompt_with_room_context as build_plamo_prompt_with_room_context,
    supports_language as plamo_supports_language,
};
pub(crate) use plamo_runtime::PlamoRuntime;
pub(crate) use prompt::RoomTranslationContext;
pub use prompt::{TranslationContextEntry, TranslationPromptBuilder};

#[derive(Debug, Clone, PartialEq)]
pub struct TranslationError {
    pub code: &'static str,
    pub detail: String,
    pub retryable: bool,
    pub retry_after: Option<std::time::Duration>,
}

#[derive(Debug, Clone)]
pub struct TranslationResult {
    pub text: String,
    pub source_language: Option<String>,
    pub target_language: String,
    pub provider: String,
    pub model: Option<String>,
}

impl TranslationResult {
    pub fn into_record(self) -> SubtitleTranslation {
        SubtitleTranslation {
            source_group: None,
            text: self.text,
            source_language: self.source_language,
            target_language: self.target_language,
            provider: self.provider,
            model: self.model,
            created_at: now_iso8601(),
        }
    }
}

#[derive(Clone)]
pub struct TranslationService {
    http: reqwest::Client,
    llm: LlmClient,
    glossary: Option<Arc<crate::glossary::GlossaryStore>>,
    local: Option<Arc<LocalTranslation>>,
}

#[derive(Clone)]
pub(crate) struct LocalTranslation {
    pub(crate) runtime: Arc<PlamoRuntime>,
    pub(crate) models: Arc<LocalTranslationModels>,
}

impl TranslationService {
    pub(crate) async fn prepare_capture_runtime(
        &self,
        config: &AppConfig,
    ) -> Result<(), TranslationError> {
        if !capture_requires_local_runtime(config) {
            return Ok(());
        }
        let (local, model_path, _lifecycle) = self.checked_local_model().await?;
        local.runtime.ensure_started(&model_path).await
    }

    pub(crate) async fn stop_capture_runtime(&self) -> Result<(), String> {
        match self.local.as_ref() {
            Some(local) => local.runtime.stop().await,
            None => Ok(()),
        }
    }

    pub(crate) fn ocr_glossary_text(&self, prompt: &TranslationPromptConfig) -> String {
        match self.glossary.as_ref().map(|store| store.llm_snapshot()) {
            Some(snapshot) => snapshot.formatted().to_owned(),
            None => crate::glossary::format_llm_glossary(&prompt.glossary),
        }
    }

    pub(crate) fn ocr_glossary_fingerprint(&self, prompt: &TranslationPromptConfig) -> [u8; 32] {
        use sha2::{Digest, Sha256};
        Sha256::digest(self.ocr_glossary_text(prompt).as_bytes()).into()
    }

    #[cfg(test)]
    pub fn new() -> Result<Self, String> {
        Self::build(None, None)
    }

    #[cfg(test)]
    pub fn with_glossary(glossary: Arc<crate::glossary::GlossaryStore>) -> Result<Self, String> {
        Self::build(Some(glossary), None)
    }

    pub(crate) fn with_local_translation(
        glossary: Arc<crate::glossary::GlossaryStore>,
        runtime: Arc<PlamoRuntime>,
        models: Arc<LocalTranslationModels>,
    ) -> Result<Self, String> {
        Self::build(
            Some(glossary),
            Some(Arc::new(LocalTranslation { runtime, models })),
        )
    }

    fn build(
        glossary: Option<Arc<crate::glossary::GlossaryStore>>,
        local: Option<Arc<LocalTranslation>>,
    ) -> Result<Self, String> {
        let http = crate::http_client_builder()
            .timeout(Duration::from_secs(8))
            .build()
            .map_err(|error| format!("Failed to create translation HTTP client: {error}"))?;
        Ok(Self {
            llm: LlmClient::new(http.clone()),
            http,
            glossary,
            local,
        })
    }

    pub async fn translate(
        &self,
        target_config: &TranslationTargetConfig,
        prompt: &TranslationPromptConfig,
        profiles: &[ApiProfile],
        text: &str,
        source_language: Option<&str>,
        context: &[TranslationContextEntry],
    ) -> Result<TranslationResult, TranslationError> {
        self.translate_with_progress_and_room_context(
            target_config,
            prompt,
            profiles,
            text,
            source_language,
            context,
            None,
            None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn translate_with_room_context(
        &self,
        target_config: &TranslationTargetConfig,
        prompt: &TranslationPromptConfig,
        profiles: &[ApiProfile],
        text: &str,
        source_language: Option<&str>,
        context: &[TranslationContextEntry],
        room_context: Option<&RoomTranslationContext>,
    ) -> Result<TranslationResult, TranslationError> {
        self.translate_with_progress_and_room_context(
            target_config,
            prompt,
            profiles,
            text,
            source_language,
            context,
            room_context,
            None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn translate_with_progress_and_room_context(
        &self,
        target_config: &TranslationTargetConfig,
        prompt: &TranslationPromptConfig,
        profiles: &[ApiProfile],
        text: &str,
        source_language: Option<&str>,
        context: &[TranslationContextEntry],
        room_context: Option<&RoomTranslationContext>,
        on_progress: Option<&LlmProgress>,
    ) -> Result<TranslationResult, TranslationError> {
        let text = text.trim();
        if text.is_empty() || text.chars().count() > 5_000 {
            return Err(error(
                "translation.invalid_text",
                "Translation text must contain between 1 and 5000 characters",
                false,
            ));
        }
        let target = &target_config.target_language;
        if !providers::is_valid_translation_language(target) {
            return Err(error(
                "translation.invalid_target_language",
                format!("Invalid translation target language: {target}"),
                false,
            ));
        }
        if source_language.is_some_and(|source| same_translation_language(source, target)) {
            return Ok(TranslationResult {
                text: text.to_owned(),
                source_language: source_language.map(str::to_owned),
                target_language: target.to_owned(),
                provider: "local".into(),
                model: None,
            });
        }
        if target_config.backend == TranslationBackend::PlamoLocal {
            return self
                .translate_local(
                    target_config,
                    prompt,
                    text,
                    source_language,
                    context,
                    room_context,
                    on_progress,
                )
                .await;
        }
        let (profile, api_key, adapter) =
            self.resolve_remote_profile(target_config, profiles).await?;
        match adapter {
            ServiceAdapter::DeepLTextTranslation => {
                deepl::translate(&self.http, profile, &api_key, text, source_language, target).await
            }
            ServiceAdapter::MicrosoftTextTranslation => {
                microsoft::translate(&self.http, profile, &api_key, text, source_language, target)
                    .await
            }
            ServiceAdapter::OpenAiResponses
            | ServiceAdapter::OpenAiChatCompletions { .. }
            | ServiceAdapter::AlibabaChatCompletions
            | ServiceAdapter::GeminiGenerateContent => {
                self.llm(
                    profile,
                    &api_key,
                    &target_config.model,
                    target_config.thinking_enabled,
                    target_config.reasoning_control.as_ref(),
                    text,
                    source_language,
                    target,
                    prompt,
                    context,
                    room_context,
                    on_progress,
                )
                .await
            }
            adapter => Err(error(
                "translation.unsupported_provider",
                format!("Unsupported translation service adapter: {adapter:?}"),
                false,
            )),
        }
    }

    pub(crate) fn supports_ocr_batch(
        target_config: &TranslationTargetConfig,
        profiles: &[ApiProfile],
    ) -> bool {
        if target_config.backend == TranslationBackend::PlamoLocal {
            return false;
        }
        let Some(profile_id) = target_config.profile_id.as_deref() else {
            return false;
        };
        let Some(profile) = profiles.iter().find(|profile| profile.id == profile_id) else {
            return false;
        };
        let Ok(resolved) =
            providers::resolve_profile_capability(profile, CAPABILITY_TEXT_TRANSLATION)
        else {
            return false;
        };
        matches!(
            resolved.service.adapter,
            ServiceAdapter::OpenAiResponses
                | ServiceAdapter::OpenAiChatCompletions { .. }
                | ServiceAdapter::AlibabaChatCompletions
                | ServiceAdapter::GeminiGenerateContent
        )
    }

    pub(crate) async fn translate_ocr_batch(
        &self,
        target_config: &TranslationTargetConfig,
        prompt_config: &TranslationPromptConfig,
        profiles: &[ApiProfile],
        texts: &[&str],
    ) -> Result<Vec<String>, TranslationError> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let target = &target_config.target_language;
        if !providers::is_valid_translation_language(target) {
            return Err(error(
                "translation.invalid_target_language",
                format!("Invalid translation target language: {target}"),
                false,
            ));
        }
        let (profile, api_key, adapter) =
            self.resolve_remote_profile(target_config, profiles).await?;
        if !matches!(
            adapter,
            ServiceAdapter::OpenAiResponses
                | ServiceAdapter::OpenAiChatCompletions { .. }
                | ServiceAdapter::AlibabaChatCompletions
                | ServiceAdapter::GeminiGenerateContent
        ) {
            return Err(error(
                "translation.unsupported_provider",
                "OCR batch translation requires an LLM provider",
                false,
            ));
        }
        let glossary = self
            .glossary
            .as_ref()
            .map(|glossary| glossary.llm_snapshot());
        let builder = TranslationPromptBuilder::new(prompt_config);
        let builder = match glossary.as_ref() {
            Some(glossary) => builder.with_formatted_glossary(glossary.formatted()),
            None => builder,
        };
        let mut prompt = builder.build(None, target, &[], "");
        let target_label = providers::translation_language_name(target)
            .map(|name| format!("{name} [{target}]"))
            .unwrap_or_else(|| target.to_owned());
        prompt.instructions = format!(
            "{}\n\nTranslate each string in the input JSON array into {target_label}. \
Return ONLY a valid JSON array of translated strings in the exact same order and length ({} items), with no markdown fences or extra text.",
            prompt.instructions,
            texts.len()
        );
        let input = serde_json::to_string(texts).map_err(|detail| {
            error(
                "translation.invalid_text",
                format!("Could not serialize batch texts: {detail}"),
                false,
            )
        })?;
        let model = target_config.model.as_str();
        let details = self
            .llm
            .openrouter_model_details(profile, &api_key, model)
            .await;
        let needs_reasoning = profile.provider == providers::OPENROUTER_PROVIDER
            && crate::llm::openrouter::needs_reasoning_budget(
                details.as_ref(),
                target_config.thinking_enabled,
                model,
            );
        let raw = self
            .llm
            .generate_for_capability(
                profile,
                &api_key,
                CAPABILITY_TEXT_TRANSLATION,
                LlmRequest {
                    model,
                    instructions: &prompt.instructions,
                    input: &input,
                    max_output_tokens: translation_output_token_limit(
                        &input,
                        &profile.provider,
                        target_config.thinking_enabled || needs_reasoning,
                    ),
                    thinking_enabled: target_config.thinking_enabled,
                    reasoning_control: target_config.reasoning_control.clone(),
                },
                None,
            )
            .await
            .map_err(|err| TranslationError {
                code: err.code,
                detail: err.detail,
                retryable: err.retryable,
                retry_after: err.retry_after,
            })?;
        parse_batch_translations(&raw, texts.len()).ok_or_else(|| {
            error(
                "translation.batch_parse_failed",
                "Batch LLM output did not match requested JSON array length",
                false,
            )
        })
    }

    async fn resolve_remote_profile<'a>(
        &self,
        target_config: &TranslationTargetConfig,
        profiles: &'a [ApiProfile],
    ) -> Result<(&'a ApiProfile, String, ServiceAdapter), TranslationError> {
        let target = &target_config.target_language;
        let profile_id = target_config.profile_id.as_deref().ok_or_else(|| {
            error(
                "translation.not_configured",
                "No translation API profile is selected",
                false,
            )
        })?;
        let profile = profiles
            .iter()
            .find(|profile| profile.id == profile_id)
            .ok_or_else(|| {
                error(
                    "translation.not_configured",
                    "The selected translation API profile does not exist",
                    false,
                )
            })?;
        if !providers::supports_translation_language(profile, target) {
            return Err(error(
                "translation.invalid_target_language",
                format!(
                    "The selected translation provider does not support target language: {target}"
                ),
                false,
            ));
        }
        let api_key = if profile.requires_api_key() {
            credentials::read_credential_async(&profile.id, &profile.provider)
                .await
                .map_err(|detail| error("translation.credential_failed", detail, false))?
                .ok_or_else(|| {
                    error(
                        "translation.credential_missing",
                        "The selected translation API profile has no API key",
                        false,
                    )
                })?
        } else {
            String::new()
        };
        let resolved = providers::resolve_profile_capability(profile, CAPABILITY_TEXT_TRANSLATION)
            .map_err(|detail| error("translation.unsupported_provider", detail, false))?;
        Ok((profile, api_key, resolved.service.adapter))
    }

    #[allow(clippy::too_many_arguments)]
    async fn translate_local(
        &self,
        target_config: &TranslationTargetConfig,
        prompt: &TranslationPromptConfig,
        text: &str,
        source_language: Option<&str>,
        context: &[TranslationContextEntry],
        room_context: Option<&RoomTranslationContext>,
        on_progress: Option<&LlmProgress>,
    ) -> Result<TranslationResult, TranslationError> {
        let (local, model_path, lifecycle) = self.checked_local_model().await?;
        if !plamo_supports_language(&target_config.target_language) {
            return Err(error(
                "translation.invalid_target_language",
                format!(
                    "PLaMo does not support target language: {}",
                    target_config.target_language
                ),
                false,
            ));
        }
        local.runtime.ensure_started(&model_path).await?;
        let glossary = self
            .glossary
            .as_ref()
            .map(|glossary| glossary.entries_for_llm())
            .unwrap_or_else(|| prompt.glossary.clone());
        let translated = local
            .runtime
            .translate(
                plamo::CompletionRequest {
                    text,
                    source: source_language,
                    target: &target_config.target_language,
                    context,
                    glossary: &glossary,
                    max_chars: prompt.max_chars as usize,
                    room_context,
                },
                on_progress,
            )
            .await?;
        drop(lifecycle);
        Ok(TranslationResult {
            text: translated,
            source_language: source_language.map(str::to_owned),
            target_language: target_config.target_language.clone(),
            provider: "plamo_local".into(),
            model: Some(MODEL_ID.into()),
        })
    }

    async fn checked_local_model(
        &self,
    ) -> Result<
        (
            Arc<LocalTranslation>,
            std::path::PathBuf,
            tokio::sync::OwnedRwLockReadGuard<()>,
        ),
        TranslationError,
    > {
        crate::platform_capabilities::require_local_translation().map_err(|code| {
            error(
                code,
                "Local PLaMo translation is not implemented for this platform",
                false,
            )
        })?;
        let local = self.local.as_ref().cloned().ok_or_else(|| {
            error(
                "translation.local_runtime_unavailable",
                "Local PLaMo translation is not available in this process",
                false,
            )
        })?;
        let lifecycle = local.models.lock_shared().await;
        let models = Arc::clone(&local.models);
        let model_path = tokio::task::spawn_blocking(move || models.verified_model_path())
            .await
            .map_err(|join_error| {
                error(
                    "translation.local_model_missing",
                    format!("Local PLaMo verification task failed: {join_error}"),
                    true,
                )
            })?
            .map_err(|detail| error("translation.local_model_missing", detail, false))?;
        Ok((local, model_path, lifecycle))
    }

    #[allow(clippy::too_many_arguments)]
    async fn llm(
        &self,
        profile: &ApiProfile,
        api_key: &str,
        model: &str,
        thinking_enabled: bool,
        reasoning_control: Option<&crate::config::ReasoningSetting>,
        text: &str,
        source: Option<&str>,
        target: &str,
        prompt_config: &crate::config::TranslationPromptConfig,
        context: &[TranslationContextEntry],
        room_context: Option<&RoomTranslationContext>,
        on_progress: Option<&LlmProgress>,
    ) -> Result<TranslationResult, TranslationError> {
        let glossary = self
            .glossary
            .as_ref()
            .map(|glossary| glossary.llm_snapshot());
        let builder = TranslationPromptBuilder::new(prompt_config);
        let builder = match glossary.as_ref() {
            Some(glossary) => builder.with_formatted_glossary(glossary.formatted()),
            None => builder,
        };
        let builder = match room_context {
            Some(room) => builder.with_room_context(room),
            None => builder,
        };
        let prompt = builder.build(source, target, context, text);
        let details = self
            .llm
            .openrouter_model_details(profile, api_key, model)
            .await;
        let needs_reasoning = profile.provider == providers::OPENROUTER_PROVIDER
            && crate::llm::openrouter::needs_reasoning_budget(
                details.as_ref(),
                thinking_enabled,
                model,
            );
        let translated = self
            .llm
            .generate_for_capability(
                profile,
                api_key,
                CAPABILITY_TEXT_TRANSLATION,
                LlmRequest {
                    model,
                    instructions: &prompt.instructions,
                    input: &prompt.input,
                    max_output_tokens: translation_output_token_limit(
                        text,
                        &profile.provider,
                        thinking_enabled || needs_reasoning,
                    ),
                    thinking_enabled,
                    reasoning_control: reasoning_control.cloned(),
                },
                on_progress,
            )
            .await
            .map_err(|error| TranslationError {
                code: error.code,
                detail: error.detail,
                retryable: error.retryable,
                retry_after: error.retry_after,
            })?;
        Ok(TranslationResult {
            text: translated,
            source_language: source.map(str::to_owned),
            target_language: target.to_owned(),
            provider: profile.provider.clone(),
            model: Some(model.to_owned()),
        })
    }
}

pub(crate) fn capture_requires_local_runtime(config: &AppConfig) -> bool {
    if config.translation.mode != "automatic" {
        return false;
    }
    let native_live_translation = providers::is_live_translation(&config.asr.backend);
    let uses_local = |targets: &[TranslationTargetConfig], skip_live_target: bool| {
        targets
            .iter()
            .skip(usize::from(native_live_translation && skip_live_target))
            .any(|target| target.backend == TranslationBackend::PlamoLocal)
    };
    let speaker_active = config.audio.output.mode != "disabled"
        && (config.audio.output.mode != "vrchat_players"
            || config.audio.output.player_audio.enabled);
    (speaker_active && uses_local(&config.translation.speaker_targets, true))
        || (config.audio.microphone.mode != "disabled"
            && uses_local(&config.translation.microphone_targets, true))
        || (config.vrchat_chatbox.enabled && uses_local(&config.translation.speaker_targets, false))
        || (config.vrchat_chatbox.enabled
            && !config.vrchat_player_id.trim().is_empty()
            && uses_local(&config.translation.microphone_targets, false))
}

fn parse_batch_translations(raw: &str, expected: usize) -> Option<Vec<String>> {
    let trimmed = raw.trim();
    let candidate = trimmed
        .strip_prefix("```")
        .and_then(|rest| {
            let body = rest
                .strip_prefix("json")
                .or_else(|| rest.strip_prefix("JSON"))
                .unwrap_or(rest);
            body.trim_start().strip_suffix("```")
        })
        .unwrap_or(trimmed)
        .trim();
    let items: Vec<String> = serde_json::from_str(candidate).ok()?;
    if items.len() != expected || items.iter().any(|item| item.trim().is_empty()) {
        return None;
    }
    Some(items)
}

fn translation_output_token_limit(text: &str, provider: &str, thinking_enabled: bool) -> u32 {
    let estimated = text.chars().count().saturating_mul(2).saturating_add(64);
    let visible = estimated.clamp(128, 8_192) as u32;
    let openai = provider == OPENAI_PROVIDER;
    let alibaba = matches!(
        provider,
        providers::ALIBABA_PROVIDER
            | providers::QWEN_AI_PROVIDER
            | providers::QWEN_CLOUD_PROVIDER
            | providers::ALIBABA_TOKEN_PLAN_PROVIDER
    );
    let openrouter = provider == providers::OPENROUTER_PROVIDER;
    if !(openai || (alibaba || openrouter) && thinking_enabled) {
        return visible;
    }
    let (minimum, reasoning_reserve) = if thinking_enabled {
        (4_096, 2_048)
    } else {
        (1_024, 512)
    };
    visible
        .saturating_add(reasoning_reserve)
        .max(minimum)
        .min(16_384)
}

pub fn same_translation_language(source: &str, target: &str) -> bool {
    let source = canonical_translation_language(source);
    let target = canonical_translation_language(target);
    if source == target {
        return true;
    }
    if !target.contains('-') {
        return source.split('-').next() == Some(target.as_str());
    }
    false
}

fn canonical_translation_language(language: &str) -> String {
    let language = language.replace('_', "-").to_ascii_lowercase();
    match language.as_str() {
        "zh-cn" | "zh-sg" | "zh-hans" => "zh-hans".into(),
        "zh-tw" | "zh-hk" | "zh-mo" | "zh-hant" => "zh-hant".into(),
        _ => language,
    }
}

pub(super) fn error(
    code: &'static str,
    detail: impl Into<String>,
    retryable: bool,
) -> TranslationError {
    TranslationError {
        code,
        detail: detail.into(),
        retryable,
        retry_after: None,
    }
}

pub(super) fn invalid(detail: impl Into<String>) -> TranslationError {
    error("translation.invalid_response", detail, false)
}

pub(super) fn network_error(source: reqwest::Error) -> TranslationError {
    error(
        if source.is_timeout() {
            "translation.timeout"
        } else {
            "translation.network_failed"
        },
        source.to_string(),
        true,
    )
}

pub(super) fn invalid_response(error: reqwest::Error) -> TranslationError {
    invalid(error.to_string())
}

pub(super) fn http_error(status: reqwest::StatusCode, value: &Value) -> TranslationError {
    let detail = value
        .pointer("/error/message")
        .or_else(|| value.get("message"))
        .and_then(Value::as_str)
        .unwrap_or("Translation request failed")
        .to_owned();
    match status.as_u16() {
        401 | 403 => error("translation.authentication_failed", detail, false),
        408 => error("translation.timeout", detail, true),
        429 => error("translation.rate_limited", detail, true),
        456 => error("translation.quota_exceeded", detail, false),
        500..=599 => error("translation.provider_unavailable", detail, true),
        _ => error("translation.request_failed", detail, false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{AppConfig, TranslationBackend};

    fn local_target() -> TranslationTargetConfig {
        let mut target = TranslationTargetConfig::new("ja");
        target.backend = TranslationBackend::PlamoLocal;
        target
    }

    #[test]
    fn automatic_capture_requires_local_runtime_for_active_audio() {
        let mut config = AppConfig::default();
        config.translation.mode = "automatic".into();
        config.translation.speaker_targets = vec![local_target()];
        assert!(capture_requires_local_runtime(&config));

        config.audio.output.mode = "disabled".into();
        config.audio.microphone.mode = "disabled".into();
        config.vrchat_chatbox.enabled = false;
        assert!(!capture_requires_local_runtime(&config));

        config.audio.microphone.mode = "device".into();
        config.translation.microphone_targets = vec![local_target()];
        assert!(capture_requires_local_runtime(&config));
    }

    #[test]
    fn chatbox_uses_local_runtime_even_without_voice_sources() {
        let mut config = AppConfig::default();
        config.translation.mode = "automatic".into();
        config.translation.speaker_targets = vec![local_target()];
        config.audio.output.mode = "disabled".into();
        config.audio.microphone.mode = "disabled".into();
        config.vrchat_chatbox.enabled = true;

        assert!(capture_requires_local_runtime(&config));
    }

    #[test]
    fn self_chatbox_uses_local_runtime_when_player_id_and_mic_local_target_configured() {
        let mut config = AppConfig::default();
        config.translation.mode = "automatic".into();
        config.audio.output.mode = "disabled".into();
        config.audio.microphone.mode = "disabled".into();
        config.vrchat_chatbox.enabled = true;
        config.translation.speaker_targets = vec![TranslationTargetConfig::new("ja")];
        config.translation.microphone_targets = vec![local_target()];

        config.vrchat_player_id = "   ".into();
        assert!(!capture_requires_local_runtime(&config));

        config.vrchat_player_id = "Dreaminko".into();
        assert!(capture_requires_local_runtime(&config));
    }

    #[test]
    fn native_live_translation_skips_its_first_local_target() {
        let mut config = AppConfig::default();
        config.translation.mode = "automatic".into();
        config.asr.backend = providers::SERVICE_OPENAI_REALTIME_TRANSLATE.into();
        config.audio.output.mode = "system".into();
        config.audio.microphone.mode = "disabled".into();
        config.vrchat_chatbox.enabled = false;
        config.translation.speaker_targets = vec![local_target()];

        assert!(!capture_requires_local_runtime(&config));

        config.translation.speaker_targets.push(local_target());
        assert!(capture_requires_local_runtime(&config));
    }

    #[test]
    fn manual_or_api_translation_does_not_preload_local_runtime() {
        let mut config = AppConfig::default();
        config.translation.mode = "manual".into();
        config.translation.speaker_targets = vec![local_target()];
        config.translation.microphone_targets = vec![local_target()];
        assert!(!capture_requires_local_runtime(&config));

        config.translation.mode = "automatic".into();
        config.translation.speaker_targets = vec![TranslationTargetConfig::new("ja")];
        config.translation.microphone_targets = vec![TranslationTargetConfig::new("ja")];
        assert!(!capture_requires_local_runtime(&config));
    }

    #[tokio::test]
    async fn capture_preparation_skips_api_only_configuration() {
        TranslationService::new()
            .unwrap()
            .prepare_capture_runtime(&AppConfig::default())
            .await
            .unwrap();
    }

    #[test]
    fn compares_language_codes_by_script_and_base_language() {
        assert!(same_translation_language("zh", "zh"));
        assert!(!same_translation_language("zh", "zh-Hans"));
        assert!(same_translation_language("zh_SG", "zh-Hans"));
        assert!(!same_translation_language("zh", "zh-Hant"));
        assert!(same_translation_language("zh-CN", "zh-Hans"));
        assert!(same_translation_language("zh-HK", "zh-Hant"));
        assert!(!same_translation_language("ja", "en"));
        assert!(same_translation_language("en-US", "en"));
        assert!(!same_translation_language("en-US", "en-GB"));
        assert!(!same_translation_language("pt-BR", "pt-PT"));
    }

    #[tokio::test]
    async fn matching_languages_do_not_require_a_translation_profile() {
        let result = TranslationService::new()
            .unwrap()
            .translate(
                &TranslationTargetConfig::new("zh-Hans"),
                &TranslationPromptConfig::default(),
                &[],
                "你好",
                Some("zh-CN"),
                &[],
            )
            .await
            .unwrap();

        assert_eq!(result.text, "你好");
        assert_eq!(result.provider, "local");
    }

    #[tokio::test]
    async fn ambiguous_chinese_source_does_not_skip_an_explicit_script_target() {
        let error = TranslationService::new()
            .unwrap()
            .translate(
                &TranslationTargetConfig::new("zh-Hans"),
                &TranslationPromptConfig::default(),
                &[],
                "漢字",
                Some("zh"),
                &[],
            )
            .await
            .unwrap_err();

        assert_eq!(error.code, "translation.not_configured");
    }

    #[test]
    fn translation_output_limit_scales_without_unbounded_generation() {
        assert_eq!(
            translation_output_token_limit("こんにちは", providers::OPENROUTER_PROVIDER, true),
            4096
        );
        assert_eq!(
            translation_output_token_limit("こんにちは", providers::OPENROUTER_PROVIDER, false),
            128
        );
        assert_eq!(
            translation_output_token_limit("hello", providers::DEEPSEEK_PROVIDER, false),
            128
        );
        assert_eq!(
            translation_output_token_limit(&"あ".repeat(200), providers::DEEPSEEK_PROVIDER, false),
            464
        );
        assert_eq!(
            translation_output_token_limit(
                &"あ".repeat(5_000),
                providers::DEEPSEEK_PROVIDER,
                false
            ),
            8_192
        );
        assert_eq!(
            translation_output_token_limit("hello", OPENAI_PROVIDER, false),
            1_024
        );
        assert_eq!(
            translation_output_token_limit("hello", OPENAI_PROVIDER, true),
            4_096
        );
        assert_eq!(
            translation_output_token_limit(&"あ".repeat(5_000), OPENAI_PROVIDER, true),
            10_240
        );
    }

    #[test]
    fn alibaba_thinking_translation_has_a_bounded_reasoning_reserve() {
        for provider in [
            providers::ALIBABA_PROVIDER,
            providers::QWEN_AI_PROVIDER,
            providers::QWEN_CLOUD_PROVIDER,
            providers::ALIBABA_TOKEN_PLAN_PROVIDER,
        ] {
            assert_eq!(
                translation_output_token_limit("hello", provider, true),
                4_096
            );
            assert_eq!(
                translation_output_token_limit(&"a".repeat(5_000), provider, true),
                10_240
            );
            assert_eq!(
                translation_output_token_limit("hello", provider, false),
                128
            );
        }
        assert_eq!(
            translation_output_token_limit("hello", providers::GROQ_PROVIDER, true),
            128
        );
    }
}
