//! Provider-neutral LLM client facade.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::config::{ApiAuthMode, ApiProfile, ReasoningSetting};
use crate::providers::{
    self, CAPABILITY_IMAGE_UNDERSTANDING, CAPABILITY_TEXT_GENERATION, OpenAiProtocolBehavior,
    ServiceAdapter,
};

mod alibaba;
mod gemini;
pub mod gguf;
mod http;
pub(crate) mod llama_server;
pub mod local_models;
pub mod local_runtime;
pub use crate::providers::model_catalog;
pub mod models_dev;
mod openai;
mod openai_compatible;
pub(crate) use openai_compatible::SamplingOverrides;
pub mod openrouter;
mod reasoning;
pub(crate) mod structured;
pub(crate) mod text_ai;

pub(crate) use text_ai::{
    TextAiError, TextAiErrorKind, TextAiRequest, TextAiResolveOptions, TextAiService,
};

#[derive(Debug, Clone)]
pub struct LlmRequest<'a> {
    pub model: &'a str,
    pub instructions: &'a str,
    pub input: &'a str,
    pub max_output_tokens: Option<u32>,
    pub thinking_enabled: bool,
    pub reasoning_control: Option<ReasoningSetting>,
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct LlmCacheHints<'a> {
    pub static_prefix_len: usize,
    pub prompt_cache_key: Option<&'a str>,
}

pub type LlmProgress = dyn Fn(&str) + Send + Sync;

#[derive(Debug, Clone, PartialEq)]
pub struct LlmError {
    pub code: &'static str,
    pub detail: String,
    pub retryable: bool,
    pub retry_after: Option<std::time::Duration>,
}

#[derive(Clone)]
pub struct LlmClient {
    http: reqwest::Client,
    openrouter_catalog: openrouter::CatalogCache,
    local_llama: Option<Arc<local_runtime::LocalLlamaRuntime>>,
}

impl LlmClient {
    #[cfg(test)]
    pub fn new(http: reqwest::Client) -> Self {
        Self {
            http,
            openrouter_catalog: Default::default(),
            local_llama: None,
        }
    }

    pub fn with_local_llama(
        http: reqwest::Client,
        local_llama: Arc<local_runtime::LocalLlamaRuntime>,
    ) -> Self {
        Self {
            http,
            openrouter_catalog: Default::default(),
            local_llama: Some(local_llama),
        }
    }

    pub fn local_llama_timeout_ms(&self, model_id: &str) -> Option<u64> {
        self.local_llama
            .as_ref()
            .and_then(|runtime| runtime.models().get(model_id))
            .map(|record| record.options.request_timeout_ms)
    }

    pub(crate) fn local_llama_runtime(&self) -> Option<&Arc<local_runtime::LocalLlamaRuntime>> {
        self.local_llama.as_ref()
    }

    pub(crate) fn local_llama_model(
        &self,
        model_id: &str,
    ) -> Option<local_models::CustomLocalModelRecord> {
        self.local_llama
            .as_ref()
            .and_then(|runtime| runtime.models().get(model_id))
    }

    pub(crate) async fn generate_managed_llama_with_sampling(
        &self,
        capability: &str,
        request: LlmRequest<'_>,
        sampling: Option<SamplingOverrides>,
        on_progress: Option<&LlmProgress>,
    ) -> Result<String, LlmError> {
        self.generate_managed_llama_inner(capability, request, None, sampling, on_progress)
            .await
    }

    pub async fn openrouter_models(
        &self,
        profile: &ApiProfile,
        api_key: &str,
    ) -> Result<std::sync::Arc<openrouter::ModelCatalog>, LlmError> {
        self.openrouter_catalog
            .get(&self.http, profile, api_key)
            .await
    }

    pub async fn openrouter_model_details(
        &self,
        profile: &ApiProfile,
        api_key: &str,
        model: &str,
    ) -> Option<openrouter::ModelDetails> {
        if profile.provider != providers::OPENROUTER_PROVIDER {
            return None;
        }
        match self.openrouter_models(profile, api_key).await {
            Ok(catalog) => catalog.model_details.get(model).cloned(),
            Err(error) => {
                tracing::debug!(
                    error_code = error.code,
                    "OpenRouter model metadata unavailable"
                );
                models_dev::model_details(profile, model)
            }
        }
    }

    pub async fn generate(
        &self,
        profile: &ApiProfile,
        api_key: &str,
        request: LlmRequest<'_>,
        on_progress: Option<&LlmProgress>,
    ) -> Result<String, LlmError> {
        self.generate_for_capability(
            profile,
            api_key,
            CAPABILITY_TEXT_GENERATION,
            request,
            on_progress,
        )
        .await
    }

    /// Generates a text answer from text and PNG bytes.
    /// The caller validates the image. Adapters enforce known encoded request limits.
    /// `max_output_tokens`, when `Some`, is a hard total generation limit, including thinking;
    /// when `None`, the provider output limit parameter is omitted.
    pub async fn generate_with_image(
        &self,
        profile: &ApiProfile,
        api_key: &str,
        request: LlmRequest<'_>,
        image: &[u8],
    ) -> Result<String, LlmError> {
        self.generate_with_image_with_progress(profile, api_key, request, image, None)
            .await
    }

    pub async fn generate_with_image_with_progress(
        &self,
        profile: &ApiProfile,
        api_key: &str,
        request: LlmRequest<'_>,
        image: &[u8],
        on_progress: Option<&LlmProgress>,
    ) -> Result<String, LlmError> {
        let resolved =
            providers::resolve_profile_capability(profile, CAPABILITY_IMAGE_UNDERSTANDING)
                .map_err(|detail| LlmError {
                    code: "llm.unsupported_provider",
                    detail,
                    retryable: false,
                    retry_after: None,
                })?;
        if image.is_empty() {
            return Err(LlmError {
                code: "llm.request_failed",
                detail: "Image input must not be empty".into(),
                retryable: false,
                retry_after: None,
            });
        }
        let openrouter_details = self
            .openrouter_model_details(profile, api_key, request.model)
            .await;
        let models_dev_details = if openrouter_details.is_none() {
            models_dev::model_details(profile, request.model)
        } else {
            None
        };
        if openrouter_details
            .as_ref()
            .or(models_dev_details.as_ref())
            .is_some_and(|details| {
                details
                    .field_sources
                    .get("input_modalities")
                    .is_some_and(|source| source == "provider_api")
                    && !details.input_modalities.is_empty()
                    && !details
                        .input_modalities
                        .iter()
                        .any(|modality| modality == "image")
            })
        {
            return Err(LlmError {
                code: "llm.request_failed",
                detail: format!(
                    "The selected {} model does not accept image input",
                    resolved.provider.display_name
                ),
                retryable: false,
                retry_after: None,
            });
        }
        let started = Instant::now();
        let model = request.model;
        let max_output_tokens = request.max_output_tokens;
        let result = match resolved.service.adapter {
            ServiceAdapter::OpenAiResponses => {
                openai::generate_with_image(
                    &self.http,
                    profile,
                    api_key,
                    request,
                    image,
                    on_progress,
                )
                .await
            }
            ServiceAdapter::GeminiGenerateContent => {
                gemini::generate_with_image(
                    &self.http,
                    profile,
                    api_key,
                    request,
                    image,
                    on_progress,
                )
                .await
            }
            ServiceAdapter::OpenAiChatCompletions { behavior } => {
                openai_compatible::generate_with_image(
                    &self.http,
                    profile,
                    api_key,
                    request,
                    image,
                    resolved.provider.display_name,
                    behavior,
                    openrouter_details.as_ref(),
                    on_progress,
                )
                .await
            }
            ServiceAdapter::AlibabaChatCompletions => {
                openai_compatible::generate_with_image(
                    &self.http,
                    profile,
                    api_key,
                    request,
                    image,
                    resolved.provider.display_name,
                    OpenAiProtocolBehavior::Alibaba,
                    None,
                    on_progress,
                )
                .await
            }
            ServiceAdapter::ManagedLlamaChatCompletions => {
                self.generate_managed_llama(
                    CAPABILITY_IMAGE_UNDERSTANDING,
                    request,
                    Some(image),
                    on_progress,
                )
                .await
            }
            ServiceAdapter::VrcsLanChatCompletions => {
                crate::lan_server::client::chat_completion(
                    profile,
                    api_key,
                    CAPABILITY_IMAGE_UNDERSTANDING,
                    request,
                    Some(image),
                    on_progress,
                )
                .await
            }
            adapter => Err(unsupported_adapter(adapter)),
        };
        tracing::info!(
            provider = profile.provider,
            model,
            capability = CAPABILITY_IMAGE_UNDERSTANDING,
            latency_ms = started.elapsed().as_millis() as u64,
            max_output_tokens,
            streamed = on_progress.is_some(),
            success = result.is_ok(),
            error_code = result.as_ref().err().map(|error| error.code),
            retryable = result.as_ref().err().map(|error| error.retryable),
            "LLM image request completed"
        );
        result
    }

    pub(crate) async fn generate_for_capability(
        &self,
        profile: &ApiProfile,
        api_key: &str,
        capability: &str,
        request: LlmRequest<'_>,
        on_progress: Option<&LlmProgress>,
    ) -> Result<String, LlmError> {
        self.generate_for_capability_with_cache(
            profile,
            api_key,
            capability,
            request,
            LlmCacheHints::default(),
            on_progress,
        )
        .await
    }

    pub(crate) async fn generate_for_capability_with_cache(
        &self,
        profile: &ApiProfile,
        api_key: &str,
        capability: &str,
        request: LlmRequest<'_>,
        cache_hints: LlmCacheHints<'_>,
        on_progress: Option<&LlmProgress>,
    ) -> Result<String, LlmError> {
        let started = Instant::now();
        let model = request.model.to_owned();
        let input_chars = request.input.chars().count();
        let thinking_enabled = request.thinking_enabled;
        let max_output_tokens = request.max_output_tokens;
        let details = self
            .openrouter_model_details(profile, api_key, request.model)
            .await;
        let result = match providers::resolve_profile_capability(profile, capability) {
            Ok(resolved) => match resolved.service.adapter {
                ServiceAdapter::OpenAiResponses => {
                    openai::generate_with_cache(
                        &self.http,
                        profile,
                        api_key,
                        request,
                        cache_hints,
                        on_progress,
                    )
                    .await
                }
                ServiceAdapter::OpenAiChatCompletions { behavior } => {
                    openai_compatible::generate_with_cache(
                        &self.http,
                        profile,
                        api_key,
                        request,
                        resolved.provider.display_name,
                        behavior,
                        details.as_ref(),
                        cache_hints,
                        on_progress,
                    )
                    .await
                }
                ServiceAdapter::AlibabaChatCompletions => {
                    alibaba::generate_with_cache(
                        &self.http,
                        profile,
                        api_key,
                        request,
                        cache_hints,
                        on_progress,
                    )
                    .await
                }
                ServiceAdapter::GeminiGenerateContent => {
                    gemini::generate(&self.http, profile, api_key, request, on_progress).await
                }
                ServiceAdapter::ManagedLlamaChatCompletions => {
                    self.generate_managed_llama(capability, request, None, on_progress)
                        .await
                }
                ServiceAdapter::VrcsLanChatCompletions => {
                    crate::lan_server::client::chat_completion(
                        profile,
                        api_key,
                        capability,
                        request,
                        None,
                        on_progress,
                    )
                    .await
                }
                adapter => Err(unsupported_adapter(adapter)),
            },
            Err(detail) => Err(LlmError {
                code: "llm.unsupported_provider",
                detail,
                retryable: false,
                retry_after: None,
            }),
        };
        tracing::info!(
            provider = profile.provider,
            capability,
            model,
            latency_ms = started.elapsed().as_millis() as u64,
            input_chars,
            output_chars = result.as_ref().map_or(0, |text| text.chars().count()),
            thinking_enabled,
            streamed = on_progress.is_some(),
            success = result.is_ok(),
            max_output_tokens,
            error_code = result.as_ref().err().map(|error| error.code),
            retryable = result.as_ref().err().map(|error| error.retryable),
            retry_after_ms = result
                .as_ref()
                .err()
                .and_then(|error| error.retry_after)
                .map(|delay| delay.as_millis() as u64),
            "LLM request completed"
        );
        result
    }

    pub async fn list_provider_models(
        &self,
        profile: &ApiProfile,
        api_key: &str,
    ) -> Result<Vec<String>, LlmError> {
        let provider = providers::definition(&profile.provider).ok_or_else(|| LlmError {
            code: "llm.models_unsupported",
            detail: format!("Unsupported API provider: {}", profile.provider),
            retryable: false,
            retry_after: None,
        })?;
        let adapter = provider
            .services
            .iter()
            .find(|service| {
                service.supports_model_listing
                    && matches!(
                        service.adapter,
                        ServiceAdapter::AlibabaChatCompletions
                            | ServiceAdapter::OpenAiResponses
                            | ServiceAdapter::OpenAiChatCompletions { .. }
                            | ServiceAdapter::ManagedLlamaChatCompletions
                            | ServiceAdapter::VrcsLanChatCompletions
                            | ServiceAdapter::GeminiGenerateContent
                    )
            })
            .map(|service| service.adapter)
            .ok_or_else(|| LlmError {
                code: "llm.models_unsupported",
                detail: format!(
                    "Provider {} does not expose a model catalog",
                    profile.provider
                ),
                retryable: false,
                retry_after: None,
            })?;
        self.list_models_with_adapter(profile, api_key, adapter)
            .await
    }

    pub async fn list_model_catalog(
        &self,
        profile: &ApiProfile,
        api_key: &str,
    ) -> Result<model_catalog::ModelCatalog, LlmError> {
        if profile.provider == providers::LOCAL_LLAMA_PROVIDER {
            let Some(runtime) = &self.local_llama else {
                return Ok(model_catalog::ModelCatalog::default());
            };
            let models = Arc::clone(runtime.models());
            return tokio::task::spawn_blocking(move || models.model_catalog())
                .await
                .map_err(|error| LlmError {
                    code: "llm.request_failed",
                    detail: format!("Failed to inspect local llama model catalog: {error}"),
                    retryable: false,
                    retry_after: None,
                });
        }
        if profile.provider == providers::VRCS_LAN_PROVIDER {
            return crate::lan_server::client::fetch_model_catalog(profile, api_key).await;
        }
        if profile.provider == providers::OPENROUTER_PROVIDER {
            return self
                .openrouter_models(profile, api_key)
                .await
                .map(|catalog| catalog.as_ref().clone());
        }
        let mut catalog = match profile.provider.as_str() {
            providers::GEMINI_PROVIDER => {
                gemini::list_model_catalog(&self.http, profile, api_key).await?
            }
            providers::OPENAI_PROVIDER => {
                openai::list_model_catalog(&self.http, profile, api_key).await?
            }
            provider if providers::llm_hooks(provider).uses_native_model_catalog => {
                openai_compatible::list_model_catalog(&self.http, profile, api_key).await?
            }
            _ => model_catalog::ModelCatalog {
                models: self.list_provider_models(profile, api_key).await?,
                ..Default::default()
            },
        };
        models_dev::supplement(profile, &mut catalog);
        for (model, details) in &mut catalog.model_details {
            reasoning::add_builtin_options(details, &profile.provider, model);
        }
        Ok(catalog)
    }

    async fn list_models_with_adapter(
        &self,
        profile: &ApiProfile,
        api_key: &str,
        adapter: ServiceAdapter,
    ) -> Result<Vec<String>, LlmError> {
        if profile.provider == providers::LOCAL_LLAMA_PROVIDER {
            return Ok(self
                .local_llama
                .as_ref()
                .map(|runtime| runtime.models().model_ids())
                .unwrap_or_default());
        }
        if profile.provider == providers::VRCS_LAN_PROVIDER {
            return crate::lan_server::client::fetch_model_catalog(profile, api_key)
                .await
                .map(|catalog| catalog.models);
        }
        if profile.provider == providers::OPENROUTER_PROVIDER {
            return self
                .openrouter_models(profile, api_key)
                .await
                .map(|catalog| catalog.models.clone());
        }
        match adapter {
            ServiceAdapter::OpenAiResponses => {
                openai::list_models(&self.http, profile, api_key).await
            }
            ServiceAdapter::OpenAiChatCompletions { .. } => {
                openai_compatible::list_models(&self.http, profile, api_key).await
            }
            ServiceAdapter::AlibabaChatCompletions => {
                alibaba::list_models(&self.http, profile, api_key).await
            }
            ServiceAdapter::GeminiGenerateContent => {
                gemini::list_models(&self.http, profile, api_key).await
            }
            adapter => Err(unsupported_adapter(adapter)),
        }
    }

    pub async fn test_openai_compatible_streaming(
        &self,
        profile: &ApiProfile,
        api_key: &str,
        request: LlmRequest<'_>,
        on_progress: &LlmProgress,
    ) -> Result<String, LlmError> {
        let resolved = providers::resolve_profile_capability(profile, CAPABILITY_TEXT_GENERATION)
            .map_err(|detail| LlmError {
            code: "llm.models_unsupported",
            detail,
            retryable: false,
            retry_after: None,
        })?;
        if resolved.service.adapter == ServiceAdapter::ManagedLlamaChatCompletions {
            let runtime = self
                .local_llama
                .as_ref()
                .ok_or_else(|| unsupported_adapter(ServiceAdapter::ManagedLlamaChatCompletions))?;
            let (conn, record, _lease) = runtime
                .ensure_ready_leased(request.model, CAPABILITY_TEXT_GENERATION, false)
                .await?;
            let _permit = runtime
                .acquire_slot(
                    record.options.parallel,
                    Duration::from_millis(record.options.request_timeout_ms),
                )
                .await?;
            let ephemeral = ephemeral_llama_profile(
                &conn.origin,
                CAPABILITY_TEXT_GENERATION,
                record.options.request_timeout_ms,
            );
            let result = openai_compatible::test_streaming(
                runtime.http(),
                &ephemeral,
                &conn.token,
                request,
                "Local llama.cpp",
                OpenAiProtocolBehavior::LlamaCpp,
                None,
                on_progress,
            )
            .await;
            runtime.schedule_idle_unload(record.options.idle_unload_seconds, conn.generation);
            return result;
        }
        if resolved.service.adapter == ServiceAdapter::VrcsLanChatCompletions {
            return crate::lan_server::client::chat_completion(
                profile,
                api_key,
                CAPABILITY_TEXT_GENERATION,
                request,
                None,
                Some(on_progress),
            )
            .await;
        }
        let ServiceAdapter::OpenAiChatCompletions { behavior } = resolved.service.adapter else {
            return Err(LlmError {
                code: "llm.models_unsupported",
                detail: "Strict streaming diagnostics require an OpenAI-compatible adapter".into(),
                retryable: false,
                retry_after: None,
            });
        };
        let details = self
            .openrouter_model_details(profile, api_key, request.model)
            .await;
        openai_compatible::test_streaming(
            &self.http,
            profile,
            api_key,
            request,
            resolved.provider.display_name,
            behavior,
            details.as_ref(),
            on_progress,
        )
        .await
    }

    async fn generate_managed_llama(
        &self,
        capability: &str,
        request: LlmRequest<'_>,
        image: Option<&[u8]>,
        on_progress: Option<&LlmProgress>,
    ) -> Result<String, LlmError> {
        self.generate_managed_llama_inner(capability, request, image, None, on_progress)
            .await
    }

    async fn generate_managed_llama_inner(
        &self,
        capability: &str,
        request: LlmRequest<'_>,
        image: Option<&[u8]>,
        sampling: Option<SamplingOverrides>,
        on_progress: Option<&LlmProgress>,
    ) -> Result<String, LlmError> {
        let runtime = self.local_llama.as_ref().ok_or_else(|| LlmError {
            code: "llm.unsupported_provider",
            detail: "Local llama.cpp runtime is unavailable in this context".into(),
            retryable: false,
            retry_after: None,
        })?;
        let (conn, record, _lease) = runtime
            .ensure_ready_leased(request.model, capability, image.is_some())
            .await?;
        let _permit = runtime
            .acquire_slot(
                record.options.parallel,
                Duration::from_millis(record.options.request_timeout_ms),
            )
            .await?;
        let ephemeral =
            ephemeral_llama_profile(&conn.origin, capability, record.options.request_timeout_ms);
        let result = match image {
            Some(bytes) => {
                openai_compatible::generate_with_image(
                    runtime.http(),
                    &ephemeral,
                    &conn.token,
                    request,
                    bytes,
                    "Local llama.cpp",
                    OpenAiProtocolBehavior::LlamaCpp,
                    None,
                    on_progress,
                )
                .await
            }
            None => {
                openai_compatible::generate_with_sampling(
                    runtime.http(),
                    &ephemeral,
                    &conn.token,
                    request,
                    "Local llama.cpp",
                    OpenAiProtocolBehavior::LlamaCpp,
                    None,
                    sampling,
                    on_progress,
                )
                .await
            }
        };
        runtime.schedule_idle_unload(record.options.idle_unload_seconds, conn.generation);
        result
    }
}

fn ephemeral_llama_profile(origin: &str, capability: &str, timeout_ms: u64) -> ApiProfile {
    ApiProfile {
        id: providers::MANAGED_LLAMA_PROFILE_ID.into(),
        name: "Local Models (llama.cpp)".into(),
        provider: providers::OPENAI_COMPATIBLE_PROVIDER.into(),
        base_url: Some(format!("{origin}/v1")),
        enabled_capabilities: vec![capability.into()],
        auth_mode: ApiAuthMode::Bearer,
        is_local: true,
        timeout_ms,
        ..ApiProfile::default()
    }
}

fn unsupported_adapter(adapter: ServiceAdapter) -> LlmError {
    LlmError {
        code: "llm.unsupported_provider",
        detail: format!("Unsupported LLM service adapter: {adapter:?}"),
        retryable: false,
        retry_after: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{ApiAuthMode, HttpHeaderConfig};
    use axum::{Json, Router, http::HeaderMap, routing::post};
    use serde_json::{Value, json};

    fn request() -> LlmRequest<'static> {
        LlmRequest {
            model: "vision-model",
            instructions: "Answer briefly",
            input: "What is visible?",
            max_output_tokens: Some(256),
            thinking_enabled: false,
            reasoning_control: None,
        }
    }

    #[tokio::test]
    async fn native_provider_image_constraints_apply_only_to_direct_facts() {
        let gemini = ApiProfile {
            id: "native-gemini-prefix-fixture".into(),
            provider: providers::GEMINI_PROVIDER.into(),
            ..Default::default()
        };
        let mut catalog = model_catalog::ModelCatalog {
            models: vec!["prefix-fixture".into()],
            model_details: [(
                "prefix-fixture".into(),
                model_catalog::ModelDetails::from_native(
                    &json!({"outputTokenLimit": 256}),
                    "gemini",
                ),
            )]
            .into(),
        };
        models_dev::supplement(&gemini, &mut catalog);
        assert_eq!(
            models_dev::model_details(&gemini, " models/prefix-fixture ")
                .unwrap()
                .max_output_tokens,
            Some(256)
        );
        let profile = ApiProfile {
            id: "native-image-constraint-fixture".into(),
            provider: providers::DEEPSEEK_PROVIDER.into(),
            enabled_capabilities: vec![CAPABILITY_IMAGE_UNDERSTANDING.into()],
            ..Default::default()
        };
        let mut catalog = model_catalog::ModelCatalog {
            models: vec!["vision-model".into()],
            model_details: [(
                "vision-model".into(),
                model_catalog::ModelDetails::from_native(
                    &json!({"input_modalities": ["text"]}),
                    "deepseek",
                ),
            )]
            .into(),
        };
        models_dev::supplement(&profile, &mut catalog);
        // A local closed proxy prevents any external API request if validation regresses.
        let http = crate::http_client_builder()
            .proxy(reqwest::Proxy::all("http://127.0.0.1:9").unwrap())
            .build()
            .unwrap();
        let client = LlmClient::new(http);
        let error = client
            .generate_with_image(&profile, "fixture", request(), b"image")
            .await
            .unwrap_err();
        assert_eq!(error.code, "llm.request_failed");
        assert!(error.detail.contains("does not accept image input"));
        let mut public = profile.clone();
        public.id = "public-image-constraint-fixture".into();
        catalog
            .model_details
            .get_mut("vision-model")
            .unwrap()
            .field_sources
            .insert("input_modalities".into(), "models_dev".into());
        models_dev::supplement(&public, &mut catalog);
        let error = client
            .generate_with_image(&public, "fixture", request(), b"image")
            .await
            .unwrap_err();
        assert!(!error.detail.contains("does not accept image input"));
    }

    #[tokio::test]
    async fn image_and_text_requests_preserve_profile_connection_and_text_behavior() {
        for auth_mode in [ApiAuthMode::Bearer, ApiAuthMode::None] {
            for with_image in [true, false] {
                let (sender, receiver) = tokio::sync::oneshot::channel();
                let sender = std::sync::Arc::new(std::sync::Mutex::new(Some(sender)));
                let app = Router::new().route(
                    "/custom/v1/chat/completions",
                    post(
                        move |headers: HeaderMap, Json(body): Json<Value>| async move {
                            sender
                                .lock()
                                .unwrap()
                                .take()
                                .unwrap()
                                .send((headers, body))
                                .unwrap();
                            Json(json!({"choices": [{"message": {"content": "Visible answer"}}]}))
                        },
                    ),
                );
                let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
                    .await
                    .unwrap();
                let address = listener.local_addr().unwrap();
                let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
                let profile = ApiProfile {
                    provider: providers::OPENAI_COMPATIBLE_PROVIDER.into(),
                    enabled_capabilities: vec![if with_image {
                        CAPABILITY_IMAGE_UNDERSTANDING.into()
                    } else {
                        CAPABILITY_TEXT_GENERATION.into()
                    }],
                    base_url: Some(format!("http://{address}/custom/v1/chat/completions")),
                    auth_mode,
                    timeout_ms: 1000,
                    headers: vec![HttpHeaderConfig {
                        name: "X-Test-Client".into(),
                        value: "VRCS".into(),
                    }],
                    ..ApiProfile::default()
                };
                let client = LlmClient::new(crate::http_client());
                let output = if with_image {
                    client
                        .generate_with_image(&profile, "test-key", request(), b"\x89PNG\r\n\x1a\n")
                        .await
                } else {
                    client.generate(&profile, "test-key", request(), None).await
                }
                .unwrap();
                let (headers, body) = receiver.await.unwrap();
                server.abort();
                assert_eq!(output, "Visible answer");
                assert_eq!(headers["x-test-client"], "VRCS");
                if auth_mode == ApiAuthMode::Bearer {
                    assert_eq!(headers["authorization"], "Bearer test-key");
                } else {
                    assert!(!headers.contains_key("authorization"));
                }
                assert_eq!(body["model"], "vision-model");
                assert_eq!(body["max_tokens"], 256);
                assert_eq!(body["stream"], false);
                assert_eq!(
                    body["messages"][0],
                    json!({"role": "system", "content": "Answer briefly"})
                );
                assert_eq!(body["messages"][1]["role"], "user");
                if with_image {
                    assert_eq!(
                        body["messages"][1]["content"],
                        json!([
                            {"type": "text", "text": "What is visible?"},
                            {"type": "image_url", "image_url": {"url": "data:image/png;base64,iVBORw0KGgo="}}
                        ])
                    );
                } else {
                    assert_eq!(body["messages"][1]["content"], "What is visible?");
                }
            }
        }
    }

    #[tokio::test]
    async fn rejects_disabled_unsupported_and_empty_image_inputs_before_http() {
        let client = LlmClient::new(crate::http_client());
        let mut profile = ApiProfile {
            provider: providers::OPENAI_COMPATIBLE_PROVIDER.into(),
            enabled_capabilities: vec![CAPABILITY_TEXT_GENERATION.into()],
            ..ApiProfile::default()
        };
        let error = client
            .generate_with_image(&profile, "", request(), b"png")
            .await
            .unwrap_err();
        assert_eq!(error.code, "llm.unsupported_provider");
        assert!(!error.retryable);
        profile.enabled_capabilities = vec![CAPABILITY_IMAGE_UNDERSTANDING.into()];
        for provider in providers::catalog() {
            if provider.capabilities.supports_image_understanding {
                continue;
            }
            profile.provider = provider.id.into();
            let error = client
                .generate_with_image(&profile, "", request(), b"png")
                .await
                .unwrap_err();
            assert_eq!(error.code, "llm.unsupported_provider");
            assert!(!error.retryable);
        }
        for provider in providers::catalog() {
            if !provider.capabilities.supports_image_understanding {
                continue;
            }
            profile.provider = provider.id.into();
            let error = client
                .generate_with_image(&profile, "", request(), &[])
                .await
                .unwrap_err();
            assert_eq!(error.code, "llm.request_failed", "{}", provider.id);
            assert!(!error.retryable);
        }
    }

    #[tokio::test]
    async fn image_only_profile_can_list_models() {
        let app = Router::new().route(
            "/v1/models",
            axum::routing::get(|| async { Json(json!({"data": [{"id": "vision-model"}]})) }),
        );
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let profile = ApiProfile {
            provider: providers::OPENAI_COMPATIBLE_PROVIDER.into(),
            enabled_capabilities: vec![CAPABILITY_IMAGE_UNDERSTANDING.into()],
            base_url: Some(format!("http://{address}/v1")),
            auth_mode: ApiAuthMode::None,
            ..ApiProfile::default()
        };
        let models = LlmClient::new(crate::http_client())
            .list_model_catalog(&profile, "")
            .await
            .unwrap()
            .models;
        server.abort();
        assert_eq!(models, ["vision-model"]);
    }

    #[tokio::test]
    async fn local_llama_catalog_and_model_ids_handle_ready_and_missing_files() {
        let dir = tempfile::tempdir().unwrap();
        let model = dir.path().join("local-test.gguf");
        let mut gguf = Vec::new();
        gguf.extend_from_slice(b"GGUF");
        gguf.extend_from_slice(&3u32.to_le_bytes());
        gguf.extend_from_slice(&0u64.to_le_bytes());
        gguf.extend_from_slice(&2u64.to_le_bytes());
        for (k, v) in [("general.architecture", "llama"), ("general.name", "Local")] {
            gguf.extend_from_slice(&(k.len() as u64).to_le_bytes());
            gguf.extend_from_slice(k.as_bytes());
            gguf.extend_from_slice(&8u32.to_le_bytes());
            gguf.extend_from_slice(&(v.len() as u64).to_le_bytes());
            gguf.extend_from_slice(v.as_bytes());
        }
        std::fs::write(&model, gguf).unwrap();

        let models = Arc::new(
            local_models::CustomLocalModels::load(dir.path().join("custom-local-models.json"))
                .unwrap(),
        );
        let imported = models
            .import(local_models::ImportLocalModelInput {
                model_path: model.to_string_lossy().into_owned(),
                mmproj_path: None,
                name: None,
                capabilities: None,
                options: None,
            })
            .unwrap();
        let runtime = Arc::new(local_runtime::LocalLlamaRuntime::new(
            dir.path().to_path_buf(),
            Arc::clone(&models),
        ));
        let client = LlmClient::with_local_llama(crate::http_client(), runtime);
        let profile = providers::managed_llama_profile();

        let catalog = client.list_model_catalog(&profile, "").await.unwrap();
        assert_eq!(catalog.models, vec![imported.record.id.clone()]);
        assert_eq!(
            catalog.model_details[&imported.record.id].status.as_deref(),
            Some("ready")
        );

        std::fs::remove_file(&model).unwrap();

        let ids = client.list_provider_models(&profile, "").await.unwrap();
        assert_eq!(ids, vec![imported.record.id.clone()]);

        let missing_catalog = client.list_model_catalog(&profile, "").await.unwrap();
        assert_eq!(
            missing_catalog.model_details[&imported.record.id]
                .status
                .as_deref(),
            Some("missing")
        );
    }
}
