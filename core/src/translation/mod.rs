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
use crate::providers::{self, CAPABILITY_TEXT_TRANSLATION, ServiceAdapter};

pub(crate) mod context;
mod deepl;
mod dispatcher;
mod local_adapters;
mod local_models;
mod microsoft;
pub(crate) mod plamo;
mod plamo_runtime;
mod prompt;

pub use dispatcher::TranslationDispatcher;
pub(crate) use local_models::LocalTranslationModels;
#[cfg(test)]
pub(crate) use local_models::official_asset_urls as plamo_official_asset_urls;
pub(crate) use plamo::{
    MODEL_ID, MODEL_REVISION, PROMPT_VERSION, SUPPORTED_LANGUAGE_CODES,
    build_prompt_with_room_context as build_plamo_prompt_with_room_context,
    supports_language as plamo_supports_language,
};
pub(crate) use plamo_runtime::PlamoRuntime;
pub(crate) use prompt::{RoomSpeakerRef, RoomTranslationContext, traditional_chinese_guidance};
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

    pub(crate) fn with_local_llama(
        mut self,
        local_llama: Arc<crate::llm::local_runtime::LocalLlamaRuntime>,
    ) -> Self {
        self.llm = LlmClient::with_local_llama(self.http.clone(), local_llama);
        self
    }

    pub(crate) fn ocr_glossary_text(&self, target_languages: &[&str]) -> String {
        let Some(store) = self.glossary.as_ref() else {
            return String::new();
        };
        if target_languages.is_empty() {
            return String::new();
        }
        if target_languages.len() == 1 {
            return store
                .llm_snapshot_for(None, target_languages[0])
                .formatted()
                .to_owned();
        }
        let mut sections = Vec::new();
        for lang in target_languages {
            let formatted = store.llm_snapshot_for(None, lang).formatted().to_owned();
            if !formatted.trim().is_empty() {
                sections.push(format!("[target: {lang}]\n{}", formatted.trim()));
            }
        }
        sections.join("\n")
    }

    pub(crate) fn ocr_glossary_fingerprint(&self, target_languages: &[&str]) -> [u8; 32] {
        use sha2::{Digest, Sha256};
        Sha256::digest(self.ocr_glossary_text(target_languages).as_bytes()).into()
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
        self.translate_inner(
            target_config,
            prompt,
            profiles,
            text,
            source_language,
            context,
            None,
            None,
            false,
        )
        .await
    }

    pub async fn translate_forced(
        &self,
        target_config: &TranslationTargetConfig,
        prompt: &TranslationPromptConfig,
        profiles: &[ApiProfile],
        text: &str,
        source_language: Option<&str>,
        context: &[TranslationContextEntry],
    ) -> Result<TranslationResult, TranslationError> {
        self.translate_inner(
            target_config,
            prompt,
            profiles,
            text,
            source_language,
            context,
            None,
            None,
            true,
        )
        .await
    }

    pub(crate) async fn has_verified_local_model(&self) -> bool {
        self.checked_local_model().await.is_ok()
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
        self.translate_inner(
            target_config,
            prompt,
            profiles,
            text,
            source_language,
            context,
            room_context,
            on_progress,
            false,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn translate_inner(
        &self,
        target_config: &TranslationTargetConfig,
        prompt: &TranslationPromptConfig,
        profiles: &[ApiProfile],
        text: &str,
        source_language: Option<&str>,
        context: &[TranslationContextEntry],
        room_context: Option<&RoomTranslationContext>,
        on_progress: Option<&LlmProgress>,
        skip_same_language_check: bool,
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
        if !skip_same_language_check
            && source_language.is_some_and(|source| same_translation_language(source, target))
        {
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
                deepl::translate(
                    &self.http,
                    profile.as_ref(),
                    &api_key,
                    text,
                    source_language,
                    target,
                )
                .await
            }
            ServiceAdapter::MicrosoftTextTranslation => {
                microsoft::translate(
                    &self.http,
                    profile.as_ref(),
                    &api_key,
                    text,
                    source_language,
                    target,
                )
                .await
            }
            ServiceAdapter::ManagedLlamaChatCompletions => {
                self.translate_managed_llama(
                    profile.as_ref(),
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
            ServiceAdapter::VrcsLanChatCompletions => {
                if target_config.model == providers::VRCS_LAN_PLAMO_MODEL_ID {
                    if !plamo_supports_language(target) {
                        return Err(error(
                            "translation.invalid_target_language",
                            format!("PLaMo does not support target language: {target}"),
                            false,
                        ));
                    }
                    let glossary = self
                        .glossary
                        .as_ref()
                        .map(|store| store.rules_for_translation(source_language, target))
                        .unwrap_or_default();
                    let translated = crate::lan_server::client::translate_plamo(
                        profile.as_ref(),
                        &api_key,
                        text,
                        source_language,
                        target,
                        context,
                        &glossary,
                        prompt.max_chars as usize,
                        room_context,
                        on_progress,
                    )
                    .await?;
                    Ok(TranslationResult {
                        text: translated,
                        source_language: source_language.map(str::to_owned),
                        target_language: target.to_owned(),
                        provider: profile.provider.clone(),
                        model: Some(providers::VRCS_LAN_PLAMO_MODEL_ID.to_owned()),
                    })
                } else {
                    self.llm(
                        profile.as_ref(),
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
            }
            ServiceAdapter::OpenAiResponses
            | ServiceAdapter::OpenAiChatCompletions { .. }
            | ServiceAdapter::AlibabaChatCompletions
            | ServiceAdapter::GeminiGenerateContent => {
                if profile.provider == providers::INDEX_TRANSLATE_PROVIDER {
                    self.translate_index_cloud(
                        profile.as_ref(),
                        &api_key,
                        &target_config.model,
                        text,
                        source_language,
                        target,
                        prompt,
                        context,
                        room_context,
                        on_progress,
                    )
                    .await
                } else {
                    self.llm(
                        profile.as_ref(),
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
            }
            adapter => Err(error(
                "translation.unsupported_provider",
                format!("Unsupported translation service adapter: {adapter:?}"),
                false,
            )),
        }
    }

    pub(crate) fn supports_ocr_batch(
        &self,
        target_config: &TranslationTargetConfig,
        profiles: &[ApiProfile],
    ) -> bool {
        if target_config.backend == TranslationBackend::PlamoLocal {
            return false;
        }
        let Some(profile_id) = target_config.profile_id.as_deref() else {
            return false;
        };
        let Some(profile) = providers::find_profile(profiles, profile_id) else {
            return false;
        };
        if profile.provider == providers::INDEX_TRANSLATE_PROVIDER {
            return false;
        }
        let Ok(resolved) =
            providers::resolve_profile_capability(profile.as_ref(), CAPABILITY_TEXT_TRANSLATION)
        else {
            return false;
        };
        if resolved.service.adapter == ServiceAdapter::ManagedLlamaChatCompletions
            && self
                .llm
                .local_llama_model(&target_config.model)
                .is_some_and(|record| record.resolved_translation_protocol().is_dedicated())
        {
            return false;
        }
        if resolved.service.adapter == ServiceAdapter::VrcsLanChatCompletions
            && target_config.model == providers::VRCS_LAN_PLAMO_MODEL_ID
        {
            return false;
        }
        matches!(
            resolved.service.adapter,
            ServiceAdapter::OpenAiResponses
                | ServiceAdapter::OpenAiChatCompletions { .. }
                | ServiceAdapter::ManagedLlamaChatCompletions
                | ServiceAdapter::VrcsLanChatCompletions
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
                | ServiceAdapter::ManagedLlamaChatCompletions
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
            .map(|glossary| glossary.llm_snapshot_for(None, target));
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
        let raw = self
            .llm
            .generate_for_capability(
                profile.as_ref(),
                &api_key,
                CAPABILITY_TEXT_TRANSLATION,
                LlmRequest {
                    model,
                    instructions: &prompt.instructions,
                    input: &input,
                    max_output_tokens: None,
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
    ) -> Result<(std::borrow::Cow<'a, ApiProfile>, String, ServiceAdapter), TranslationError> {
        let target = &target_config.target_language;
        let profile_id = target_config.profile_id.as_deref().ok_or_else(|| {
            error(
                "translation.not_configured",
                "No translation API profile is selected",
                false,
            )
        })?;
        let profile = providers::find_profile(profiles, profile_id).ok_or_else(|| {
            error(
                "translation.not_configured",
                "The selected translation API profile does not exist",
                false,
            )
        })?;
        if !providers::supports_translation_language(profile.as_ref(), target) {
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
        let resolved =
            providers::resolve_profile_capability(profile.as_ref(), CAPABILITY_TEXT_TRANSLATION)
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
            .map(|glossary| {
                glossary.rules_for_translation(source_language, &target_config.target_language)
            })
            .unwrap_or_default();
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
    async fn translate_managed_llama(
        &self,
        profile: &ApiProfile,
        model: &str,
        thinking_enabled: bool,
        reasoning_control: Option<&crate::config::ReasoningSetting>,
        text: &str,
        source: Option<&str>,
        target: &str,
        prompt_config: &TranslationPromptConfig,
        context: &[TranslationContextEntry],
        room_context: Option<&RoomTranslationContext>,
        on_progress: Option<&LlmProgress>,
    ) -> Result<TranslationResult, TranslationError> {
        use crate::llm::local_models::LocalTranslationProtocol;
        let protocol = self
            .llm
            .local_llama_model(model)
            .map(|record| record.resolved_translation_protocol())
            .unwrap_or(LocalTranslationProtocol::StandardChat);
        match protocol {
            LocalTranslationProtocol::StandardChat => {
                self.llm(
                    profile,
                    "",
                    model,
                    thinking_enabled,
                    reasoning_control,
                    text,
                    source,
                    target,
                    prompt_config,
                    context,
                    room_context,
                    on_progress,
                )
                .await
            }
            LocalTranslationProtocol::PlamoPfml3 => {
                if !plamo_supports_language(target) {
                    return Err(error(
                        "translation.invalid_target_language",
                        format!("PLaMo does not support target language: {target}"),
                        false,
                    ));
                }
                let runtime = self.llm.local_llama_runtime().ok_or_else(|| {
                    error(
                        "translation.local_runtime_unavailable",
                        "Local llama.cpp runtime is unavailable in this context",
                        false,
                    )
                })?;
                let (conn, record, _lease) = runtime
                    .ensure_ready_leased(model, CAPABILITY_TEXT_TRANSLATION, false)
                    .await
                    .map_err(|err| TranslationError {
                        code: err.code,
                        detail: err.detail,
                        retryable: err.retryable,
                        retry_after: err.retry_after,
                    })?;
                let timeout = Duration::from_millis(record.options.request_timeout_ms);
                let _permit = runtime
                    .acquire_slot(record.options.parallel, timeout)
                    .await
                    .map_err(|err| TranslationError {
                        code: err.code,
                        detail: err.detail,
                        retryable: err.retryable,
                        retry_after: err.retry_after,
                    })?;
                let glossary = self
                    .glossary
                    .as_ref()
                    .map(|store| store.rules_for_translation(source, target))
                    .unwrap_or_default();
                let max_prompt_tokens = (record.options.ctx_size as usize)
                    .saturating_sub(1_024)
                    .max(512);
                let result = plamo::translate_with_limits(
                    runtime.http(),
                    &conn.origin,
                    &conn.token,
                    plamo::CompletionRequest {
                        text,
                        source,
                        target,
                        context,
                        glossary: &glossary,
                        max_chars: prompt_config.max_chars as usize,
                        room_context,
                    },
                    max_prompt_tokens,
                    timeout,
                    on_progress,
                )
                .await;
                runtime.schedule_idle_unload(record.options.idle_unload_seconds, conn.generation);
                Ok(TranslationResult {
                    text: result?,
                    source_language: source.map(str::to_owned),
                    target_language: target.to_owned(),
                    provider: profile.provider.clone(),
                    model: Some(model.to_owned()),
                })
            }
            LocalTranslationProtocol::TranslateGemma => {
                let runtime = self.llm.local_llama_runtime().ok_or_else(|| {
                    error(
                        "translation.local_runtime_unavailable",
                        "Local llama.cpp runtime is unavailable in this context",
                        false,
                    )
                })?;
                let (conn, record, _lease) = runtime
                    .ensure_ready_leased(model, CAPABILITY_TEXT_TRANSLATION, false)
                    .await
                    .map_err(|err| TranslationError {
                        code: err.code,
                        detail: err.detail,
                        retryable: err.retryable,
                        retry_after: err.retry_after,
                    })?;
                let timeout = Duration::from_millis(record.options.request_timeout_ms);
                let _permit = runtime
                    .acquire_slot(record.options.parallel, timeout)
                    .await
                    .map_err(|err| TranslationError {
                        code: err.code,
                        detail: err.detail,
                        retryable: err.retryable,
                        retry_after: err.retry_after,
                    })?;
                let result = local_adapters::translate_gemma(
                    runtime.http(),
                    &conn.origin,
                    &conn.token,
                    text,
                    source,
                    target,
                    timeout,
                    on_progress,
                )
                .await;
                runtime.schedule_idle_unload(record.options.idle_unload_seconds, conn.generation);
                Ok(TranslationResult {
                    text: result?,
                    source_language: source.map(str::to_owned),
                    target_language: target.to_owned(),
                    provider: profile.provider.clone(),
                    model: Some(model.to_owned()),
                })
            }
            LocalTranslationProtocol::IndexTranslate => {
                let glossary = self
                    .glossary
                    .as_ref()
                    .map(|store| store.rules_for_translation(source, target))
                    .unwrap_or_default();
                let input = local_adapters::build_index_translate_prompt(
                    text,
                    source,
                    target,
                    context,
                    &glossary,
                    room_context,
                    prompt_config.max_chars as usize,
                );
                let translated = self
                    .llm
                    .generate_managed_llama_with_sampling(
                        CAPABILITY_TEXT_TRANSLATION,
                        LlmRequest {
                            model,
                            instructions: "",
                            input: &input,
                            max_output_tokens: None,
                            thinking_enabled: false,
                            reasoning_control: None,
                        },
                        Some(crate::llm::SamplingOverrides::greedy()),
                        on_progress,
                    )
                    .await
                    .map_err(|err| TranslationError {
                        code: err.code,
                        detail: err.detail,
                        retryable: err.retryable,
                        retry_after: err.retry_after,
                    })?;
                Ok(TranslationResult {
                    text: translated,
                    source_language: source.map(str::to_owned),
                    target_language: target.to_owned(),
                    provider: profile.provider.clone(),
                    model: Some(model.to_owned()),
                })
            }
            LocalTranslationProtocol::HunyuanMt => {
                let glossary = self
                    .glossary
                    .as_ref()
                    .map(|store| store.rules_for_translation(source, target))
                    .unwrap_or_default();
                let input = local_adapters::build_hunyuan_mt_prompt(
                    text,
                    source,
                    target,
                    context,
                    &glossary,
                    room_context,
                    prompt_config.max_chars as usize,
                );
                let translated = self
                    .llm
                    .generate_managed_llama_with_sampling(
                        CAPABILITY_TEXT_TRANSLATION,
                        LlmRequest {
                            model,
                            instructions: "",
                            input: &input,
                            max_output_tokens: None,
                            thinking_enabled: false,
                            reasoning_control: None,
                        },
                        Some(crate::llm::SamplingOverrides::hunyuan_mt()),
                        on_progress,
                    )
                    .await
                    .map_err(|err| TranslationError {
                        code: err.code,
                        detail: err.detail,
                        retryable: err.retryable,
                        retry_after: err.retry_after,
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
    }

    #[allow(clippy::too_many_arguments)]
    async fn translate_index_cloud(
        &self,
        profile: &ApiProfile,
        api_key: &str,
        model: &str,
        text: &str,
        source: Option<&str>,
        target: &str,
        prompt_config: &TranslationPromptConfig,
        context: &[TranslationContextEntry],
        room_context: Option<&RoomTranslationContext>,
        on_progress: Option<&LlmProgress>,
    ) -> Result<TranslationResult, TranslationError> {
        let glossary = self
            .glossary
            .as_ref()
            .map(|store| store.rules_for_translation(source, target))
            .unwrap_or_default();
        let input = local_adapters::build_index_translate_prompt(
            text,
            source,
            target,
            context,
            &glossary,
            room_context,
            prompt_config.max_chars as usize,
        );
        let translated = self
            .llm
            .generate_for_capability(
                profile,
                api_key,
                CAPABILITY_TEXT_TRANSLATION,
                LlmRequest {
                    model,
                    instructions: "",
                    input: &input,
                    max_output_tokens: None,
                    thinking_enabled: false,
                    reasoning_control: None,
                },
                on_progress,
            )
            .await
            .map_err(|err| TranslationError {
                code: err.code,
                detail: err.detail,
                retryable: err.retryable,
                retry_after: err.retry_after,
            })?;
        Ok(TranslationResult {
            text: translated,
            source_language: source.map(str::to_owned),
            target_language: target.to_owned(),
            provider: profile.provider.clone(),
            model: Some(model.to_owned()),
        })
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
            .map(|glossary| glossary.llm_snapshot_for(source, target));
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
                    max_output_tokens: None,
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

pub fn same_translation_language(source: &str, target: &str) -> bool {
    let (source_base, source_variant) = canonical_translation_language(source);
    let (target_base, target_variant) = canonical_translation_language(target);
    if source_base.is_empty() || source_base != target_base {
        return false;
    }
    match (source_variant, target_variant) {
        (Some(source), Some(target)) => source == target,
        _ => true,
    }
}

pub(crate) fn canonical_translation_language(language: &str) -> (String, Option<String>) {
    let normalized = language.trim().replace('_', "-").to_ascii_lowercase();
    let mut parts = normalized.split('-').filter(|part| !part.is_empty());
    let Some(raw_base) = parts.next() else {
        return (String::new(), None);
    };
    let base = match raw_base {
        "cmn" => "zh",
        "tl" => "fil",
        "in" => "id",
        "iw" => "he",
        other => other,
    };
    let subtags: Vec<&str> = parts.collect();
    let variant = if base == "zh" {
        subtags.iter().find_map(|tag| match *tag {
            "hans" | "cn" | "sg" => Some("hans".to_owned()),
            "hant" | "tw" | "hk" | "mo" => Some("hant".to_owned()),
            _ => None,
        })
    } else if subtags.is_empty() {
        None
    } else {
        Some(subtags.join("-"))
    };
    (base.to_owned(), variant)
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
        source.without_url().to_string(),
        true,
    )
}

pub(super) fn invalid_response(error: reqwest::Error) -> TranslationError {
    invalid(error.without_url().to_string())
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
        assert!(same_translation_language("zh", "zh-Hans"));
        assert!(same_translation_language("zh", "zh-Hant"));
        assert!(same_translation_language("cmn-Hans-CN", "zh-Hans"));
        assert!(same_translation_language("zh_SG", "zh-Hans"));
        assert!(same_translation_language("zh-CN", "zh-Hans"));
        assert!(same_translation_language("zh-HK", "zh-Hant"));
        assert!(same_translation_language("yue", "yue-Hant"));
        assert!(same_translation_language("pt", "pt-BR"));
        assert!(same_translation_language("tl", "fil"));
        assert!(same_translation_language("en-US", "en"));
        assert!(!same_translation_language("zh-Hans", "zh-Hant"));
        assert!(!same_translation_language("zh-CN", "zh-Hant"));
        assert!(!same_translation_language("ja", "en"));
        assert!(!same_translation_language("en-US", "en-GB"));
        assert!(!same_translation_language("pt-BR", "pt-PT"));
    }

    #[tokio::test]
    async fn matching_languages_do_not_require_a_translation_profile() {
        for source in ["zh", "zh-CN"] {
            let result = TranslationService::new()
                .unwrap()
                .translate(
                    &TranslationTargetConfig::new("zh-Hans"),
                    &TranslationPromptConfig::default(),
                    &[],
                    "你好",
                    Some(source),
                    &[],
                )
                .await
                .unwrap();

            assert_eq!(result.text, "你好");
            assert_eq!(result.provider, "local");
        }
    }

    #[tokio::test]
    async fn explicit_chinese_script_mismatch_still_requires_a_translation_profile() {
        let error = TranslationService::new()
            .unwrap()
            .translate(
                &TranslationTargetConfig::new("zh-Hans"),
                &TranslationPromptConfig::default(),
                &[],
                "漢字",
                Some("zh-Hant"),
                &[],
            )
            .await
            .unwrap_err();

        assert_eq!(error.code, "translation.not_configured");
    }

    #[tokio::test]
    async fn cloud_index_translate_uses_single_user_official_prompt_and_disables_ocr_batch() {
        use axum::{Json, Router, routing::post};
        let captured = Arc::new(std::sync::Mutex::new(None::<serde_json::Value>));
        let captured_post = Arc::clone(&captured);
        let app = Router::new().route(
            "/chat/completions",
            post(move |Json(body): Json<serde_json::Value>| {
                let captured_post = Arc::clone(&captured_post);
                async move {
                    *captured_post.lock().unwrap() = Some(body);
                    Json(serde_json::json!({
                        "choices": [{
                            "finish_reason": "stop",
                            "message": { "content": "안녕하세요" }
                        }]
                    }))
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let index_profile = ApiProfile {
            id: "index-test".into(),
            provider: providers::INDEX_TRANSLATE_PROVIDER.into(),
            enabled_capabilities: vec![CAPABILITY_TEXT_TRANSLATION.into()],
            auth_mode: crate::config::ApiAuthMode::None,
            ..ApiProfile::default()
        };
        let mut target = TranslationTargetConfig::new("ko");
        target.profile_id = Some(index_profile.id.clone());
        target.model = "Index-Translate-2B".into();

        let service = TranslationService::new().unwrap();
        assert!(!service.supports_ocr_batch(&target, &[index_profile]));

        // Because INDEX_TRANSLATE_PROVIDER enforces a fixed base URL, route the
        // cloud Index-Translate helper against a loopback mock profile.
        let mock_profile = ApiProfile {
            id: "index-mock".into(),
            provider: providers::OPENAI_COMPATIBLE_PROVIDER.into(),
            base_url: Some(origin),
            enabled_capabilities: vec![CAPABILITY_TEXT_TRANSLATION.into()],
            auth_mode: crate::config::ApiAuthMode::None,
            is_local: true,
            ..ApiProfile::default()
        };
        let result = service
            .translate_index_cloud(
                &mock_profile,
                "",
                "Index-Translate-2B",
                "Hello",
                Some("en"),
                "ko",
                &TranslationPromptConfig::default(),
                &[],
                None,
                None,
            )
            .await
            .unwrap();
        server.abort();
        assert_eq!(result.text, "안녕하세요");
        let body = captured.lock().unwrap().take().unwrap();
        let messages = body["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0]["role"], "user");
        assert_eq!(
            messages[0]["content"],
            "请将以下英语文本翻译为韩语，直接输出翻译结果，不要进行任何解释。\nHello"
        );
    }

    #[test]
    fn ocr_batch_disabled_for_dedicated_local_gguf_and_enabled_for_standard_chat() {
        use crate::llm::local_models::{CustomLocalModels, ImportLocalModelInput};
        let dir = tempfile::tempdir().unwrap();
        let write_gguf = |name: &str, arch: &str, model_name: &str| {
            let path = dir.path().join(name);
            let mut out = Vec::new();
            out.extend_from_slice(b"GGUF");
            out.extend_from_slice(&3u32.to_le_bytes());
            out.extend_from_slice(&0u64.to_le_bytes());
            out.extend_from_slice(&2u64.to_le_bytes());
            for (k, v) in [("general.architecture", arch), ("general.name", model_name)] {
                out.extend_from_slice(&(k.len() as u64).to_le_bytes());
                out.extend_from_slice(k.as_bytes());
                out.extend_from_slice(&8u32.to_le_bytes());
                out.extend_from_slice(&(v.len() as u64).to_le_bytes());
                out.extend_from_slice(v.as_bytes());
            }
            std::fs::write(&path, out).unwrap();
            path
        };
        let plamo = write_gguf(
            "plamo-3-translate-2b.gguf",
            "plamo3",
            "PLaMo 3 Translate 2B",
        );
        let gemma = write_gguf("translategemma-4b.gguf", "gemma3", "TranslateGemma 4B");
        let idx = write_gguf("Index-Translate-2B.gguf", "qwen3", "Index-Translate-2B");
        let hymt = write_gguf("HY-MT1.5-1.8B.gguf", "hunyuan", "HY-MT1.5-1.8B");
        let qwen = write_gguf("qwen3-4b.gguf", "qwen3", "Qwen3 4B");

        let models = Arc::new(CustomLocalModels::load(dir.path().join("reg.json")).unwrap());
        let import = |path: std::path::PathBuf| {
            models
                .import(ImportLocalModelInput {
                    model_path: path.to_string_lossy().into_owned(),
                    mmproj_path: None,
                    name: None,
                    capabilities: None,
                    options: None,
                })
                .unwrap()
                .record
                .id
        };
        let dedicated_ids = [import(plamo), import(gemma), import(idx), import(hymt)];
        let standard_id = import(qwen);
        let runtime = Arc::new(crate::llm::local_runtime::LocalLlamaRuntime::new(
            dir.path().to_path_buf(),
            models,
        ));
        let service = TranslationService::new().unwrap().with_local_llama(runtime);

        for id in dedicated_ids {
            let mut target = TranslationTargetConfig::new("ja");
            target.profile_id = Some(providers::MANAGED_LLAMA_PROFILE_ID.into());
            target.model = id;
            assert!(!service.supports_ocr_batch(&target, &[]));
        }
        let mut standard = TranslationTargetConfig::new("ja");
        standard.profile_id = Some(providers::MANAGED_LLAMA_PROFILE_ID.into());
        standard.model = standard_id;
        assert!(service.supports_ocr_batch(&standard, &[]));
    }

    #[tokio::test]
    async fn raw_completion_runner_supports_translategemma_and_plamo_limits() {
        use axum::{
            Json, Router,
            body::Body,
            http::{StatusCode, header},
            response::Response,
            routing::post,
        };
        use futures_util::stream;
        use std::convert::Infallible;

        let captured = Arc::new(std::sync::Mutex::new(Vec::<serde_json::Value>::new()));
        let captured_post = Arc::clone(&captured);
        let app = Router::new()
            .route(
                "/tokenize",
                post(|| async { Json(serde_json::json!({ "tokens": [1, 2, 3] })) }),
            )
            .route(
                "/v1/completions",
                post(move |Json(body): Json<serde_json::Value>| {
                    let captured_post = Arc::clone(&captured_post);
                    async move {
                        captured_post.lock().unwrap().push(body);
                        let sse = "data: {\"choices\":[{\"text\":\"こんにちは\",\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
                        Response::builder()
                            .status(StatusCode::OK)
                            .header(header::CONTENT_TYPE, "text/event-stream")
                            .body(Body::from_stream(stream::iter([Ok::<_, Infallible>(
                                axum::body::Bytes::from_static(sse.as_bytes()),
                            )])))
                            .unwrap()
                    }
                }),
            );
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let http = crate::http_client_builder().no_proxy().build().unwrap();

        let plamo_out = plamo::translate_with_limits(
            &http,
            &origin,
            "tok",
            plamo::CompletionRequest {
                text: "Hello",
                source: Some("en"),
                target: "ja",
                context: &[],
                glossary: &[],
                max_chars: 1_000,
                room_context: None,
            },
            2_048,
            Duration::from_secs(15),
            None,
        )
        .await
        .unwrap();
        assert_eq!(plamo_out, "こんにちは");

        let gemma_out = local_adapters::translate_gemma(
            &http,
            &origin,
            "tok",
            "Hello",
            Some("en"),
            "ja",
            Duration::from_secs(15),
            None,
        )
        .await
        .unwrap();
        server.abort();
        assert_eq!(gemma_out, "こんにちは");

        let reqs = captured.lock().unwrap();
        assert_eq!(reqs.len(), 2);
        assert_eq!(
            reqs[0]["stop"],
            serde_json::json!(["<|plamo:tag|>", "<|plamo:bos|>"])
        );
        assert!(
            reqs[0]["prompt"]
                .as_str()
                .unwrap()
                .contains("<|plamo:tag|>dataset")
        );
        assert_eq!(
            reqs[1]["stop"],
            serde_json::json!(["<end_of_turn>", "<eos>"])
        );
        assert!(
            reqs[1]["prompt"]
                .as_str()
                .unwrap()
                .starts_with("<start_of_turn>user\n")
        );
        assert!(!reqs[1]["prompt"].as_str().unwrap().contains("<bos>"));
    }
}
