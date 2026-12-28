//! Subtitle translation orchestration. Dedicated translation APIs are adapted here; general LLM calls are delegated to the `llm` module.

use std::sync::Arc;
use std::time::Duration;

use crate::config::{
    ApiProfile, TranslationBackend, TranslationPromptConfig, TranslationTargetConfig,
};
use crate::glossary::ResolvedGlossaryRule;
use crate::llm::{LlmClient, LlmError, LlmProgress};
use crate::models::{SubtitleTranslation, now_iso8601};
use crate::providers::ServiceAdapter;

pub(crate) mod context;
mod deepl;
mod dispatcher;
mod language;
mod local_adapters;
mod local_models;
mod local_plamo;
mod managed_llama;
mod microsoft;
mod ocr_batch;
pub(crate) mod plamo;
mod plamo_runtime;
mod prompt;
mod remote;

pub use crate::language_tags::same_translation_language;
pub use dispatcher::TranslationDispatcher;
pub(crate) use local_models::LocalTranslationModels;
#[cfg(test)]
pub(crate) use local_models::official_asset_urls as plamo_official_asset_urls;
pub(crate) use local_plamo::{LocalTranslation, capture_requires_local_runtime};
pub(crate) use plamo::{
    MODEL_ID, MODEL_REVISION, PROMPT_VERSION, SUPPORTED_LANGUAGE_CODES,
    build_prompt_with_room_context as build_plamo_prompt_with_room_context,
    supports_language as plamo_supports_language,
};
pub(crate) use plamo_runtime::PlamoRuntime;
pub(crate) use prompt::{RoomSpeakerRef, RoomTranslationContext, traditional_chinese_guidance};
pub use prompt::{TranslationContextEntry, TranslationPromptBuilder};
use remote::{http_error, invalid, invalid_response, network_error};

#[derive(Debug, Clone, PartialEq)]
pub struct TranslationError {
    pub code: &'static str,
    pub detail: String,
    pub retryable: bool,
    pub retry_after: Option<std::time::Duration>,
}

impl From<LlmError> for TranslationError {
    fn from(err: LlmError) -> Self {
        Self {
            code: err.code,
            detail: err.detail,
            retryable: err.retryable,
            retry_after: err.retry_after,
        }
    }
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
    pub(super) fn new(
        text: String,
        source_language: Option<&str>,
        target_language: &str,
        provider: impl Into<String>,
        model: Option<String>,
    ) -> Self {
        Self {
            text,
            source_language: source_language.map(str::to_owned),
            target_language: target_language.to_owned(),
            provider: provider.into(),
            model,
        }
    }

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

#[derive(Clone, Copy)]
pub(crate) struct TranslationRequest<'a> {
    pub(crate) target_config: &'a TranslationTargetConfig,
    pub(crate) prompt: &'a TranslationPromptConfig,
    pub(crate) profiles: &'a [ApiProfile],
    pub(crate) text: &'a str,
    pub(crate) source_language: Option<&'a str>,
    pub(crate) context: &'a [TranslationContextEntry],
    pub(crate) room_context: Option<&'a RoomTranslationContext>,
    pub(crate) on_progress: Option<&'a LlmProgress>,
    pub(crate) skip_same_language_check: bool,
}

#[derive(Clone)]
pub struct TranslationService {
    http: reqwest::Client,
    llm: LlmClient,
    glossary: Option<Arc<crate::glossary::GlossaryStore>>,
    local: Option<Arc<LocalTranslation>>,
}

impl TranslationService {
    #[cfg(test)]
    pub(crate) fn with_local_llama(
        mut self,
        local_llama: Arc<crate::llm::local_runtime::LocalLlamaRuntime>,
    ) -> Self {
        self.llm = LlmClient::with_local_llama(crate::http_client(), local_llama);
        self
    }

    #[cfg(test)]
    pub fn new() -> Result<Self, String> {
        Self::build(None, None, LlmClient::new(crate::http_client()))
    }

    #[cfg(test)]
    pub fn with_glossary(glossary: Arc<crate::glossary::GlossaryStore>) -> Result<Self, String> {
        Self::build(Some(glossary), None, LlmClient::new(crate::http_client()))
    }

    pub(crate) fn with_local_translation(
        glossary: Arc<crate::glossary::GlossaryStore>,
        runtime: Arc<PlamoRuntime>,
        models: Arc<LocalTranslationModels>,
        llm: LlmClient,
    ) -> Result<Self, String> {
        Self::build(
            Some(glossary),
            Some(Arc::new(LocalTranslation { runtime, models })),
            llm,
        )
    }

    fn build(
        glossary: Option<Arc<crate::glossary::GlossaryStore>>,
        local: Option<Arc<LocalTranslation>>,
        llm: LlmClient,
    ) -> Result<Self, String> {
        let http = crate::http_client_builder()
            .timeout(Duration::from_secs(8))
            .build()
            .map_err(|error| format!("Failed to create translation HTTP client: {error}"))?;
        Ok(Self {
            llm,
            http,
            glossary,
            local,
        })
    }

    #[cfg(test)]
    pub(crate) fn llm_client(&self) -> &LlmClient {
        &self.llm
    }

    pub(super) fn glossary_rules(
        &self,
        source_language: Option<&str>,
        target_language: &str,
    ) -> Vec<ResolvedGlossaryRule> {
        self.glossary
            .as_ref()
            .map(|store| store.rules_for_translation(source_language, target_language))
            .unwrap_or_default()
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
        self.translate_request(TranslationRequest {
            target_config,
            prompt,
            profiles,
            text,
            source_language,
            context,
            room_context: None,
            on_progress: None,
            skip_same_language_check: false,
        })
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
        self.translate_request(TranslationRequest {
            target_config,
            prompt,
            profiles,
            text,
            source_language,
            context,
            room_context: None,
            on_progress: None,
            skip_same_language_check: true,
        })
        .await
    }

    pub(crate) async fn translate_request(
        &self,
        request: TranslationRequest<'_>,
    ) -> Result<TranslationResult, TranslationError> {
        let text = language::validate_and_trim_text(request.text)?;
        let target = &request.target_config.target_language;
        language::validate_target_language(target)?;
        if !request.skip_same_language_check
            && request
                .source_language
                .is_some_and(|source| same_translation_language(source, target))
        {
            return Ok(TranslationResult::new(
                text.to_owned(),
                request.source_language,
                target,
                "local",
                None,
            ));
        }
        let request = TranslationRequest { text, ..request };
        if request.target_config.backend == TranslationBackend::PlamoLocal {
            return self.translate_local(&request).await;
        }
        let (profile, api_key, adapter) = self
            .resolve_remote_profile(request.target_config, request.profiles)
            .await?;
        match adapter {
            ServiceAdapter::ManagedLlamaChatCompletions => {
                self.translate_managed_llama(profile.as_ref(), &request)
                    .await
            }
            adapter => {
                self.translate_remote(profile.as_ref(), &api_key, adapter, &request)
                    .await
            }
        }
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
