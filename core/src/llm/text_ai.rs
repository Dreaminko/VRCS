//! Shared high-level Text AI service for in-app AI features (automation authoring,
//! natural-language command routing, etc.).
//!
//! Centralizes default Text AI model resolution, credential loading, long-lived
//! `LlmClient` reuse (preserving model metadata caches), request timeouts,
//! structured error classification, and single-pass JSON self-repair.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use crate::config::{ApiProfile, AppConfig, ReasoningSetting};
use crate::credentials;
use crate::providers::{
    CAPABILITY_TEXT_GENERATION, LOCAL_LLAMA_PROVIDER, find_profile, resolve_profile_capability,
};

use super::local_runtime::LocalLlamaRuntime;
use super::structured::extract_json_object;
use super::{LlmClient, LlmError, LlmProgress, LlmRequest};

const DEFAULT_REMOTE_TIMEOUT_MS: u64 = 60_000;
const MIN_LOCAL_LLAMA_TIMEOUT_MS: u64 = 90_000;

/// Resolved Text AI target (profile, model ID, and reasoning defaults).
#[derive(Debug, Clone)]
pub(crate) struct ResolvedTextAi {
    pub profile: ApiProfile,
    pub model: String,
    pub thinking_enabled: bool,
    pub reasoning_control: Option<ReasoningSetting>,
}

/// Resolved Text AI target paired with its loaded credential.
#[derive(Debug, Clone)]
pub(crate) struct AuthorizedTextAi {
    pub target: ResolvedTextAi,
    pub api_key: String,
}

/// Semantic error categories for HTTP/IPC status mapping across Text AI callers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TextAiErrorKind {
    InvalidInput,
    NotConfigured,
    AuthenticationFailed,
    RateLimited,
    Timeout,
    ProviderUnavailable,
    UpstreamFailed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TextAiError {
    pub kind: TextAiErrorKind,
    pub code: &'static str,
    pub detail: String,
    pub retryable: bool,
}

impl TextAiError {
    pub(crate) fn invalid_input(code: &'static str, detail: impl Into<String>) -> Self {
        Self {
            kind: TextAiErrorKind::InvalidInput,
            code,
            detail: detail.into(),
            retryable: false,
        }
    }

    pub(crate) fn not_configured(code: &'static str, detail: impl Into<String>) -> Self {
        Self {
            kind: TextAiErrorKind::NotConfigured,
            code,
            detail: detail.into(),
            retryable: false,
        }
    }

    pub(crate) fn credential_failed(detail: impl Into<String>) -> Self {
        Self {
            kind: TextAiErrorKind::UpstreamFailed,
            code: "profile.credential_failed",
            detail: detail.into(),
            retryable: false,
        }
    }

    pub(crate) fn timeout(detail: impl Into<String>) -> Self {
        Self {
            kind: TextAiErrorKind::Timeout,
            code: "llm.timeout",
            detail: detail.into(),
            retryable: true,
        }
    }

    pub(crate) fn invalid_response(code: &'static str, detail: impl Into<String>) -> Self {
        Self {
            kind: TextAiErrorKind::UpstreamFailed,
            code,
            detail: detail.into(),
            retryable: false,
        }
    }

    pub(crate) fn from_llm_error(error: LlmError) -> Self {
        let kind = match error.code {
            "llm.authentication_failed" => TextAiErrorKind::AuthenticationFailed,
            "llm.rate_limited" => TextAiErrorKind::RateLimited,
            "llm.timeout" => TextAiErrorKind::Timeout,
            "llm.provider_unavailable" => TextAiErrorKind::ProviderUnavailable,
            "llm.unsupported_provider"
            | "llm.invalid_profile"
            | "llm.reasoning_unsupported"
            | "llm.reasoning_budget_invalid"
            | "llm.reasoning_capability_unavailable" => TextAiErrorKind::InvalidInput,
            _ => TextAiErrorKind::UpstreamFailed,
        };
        Self {
            kind,
            code: error.code,
            detail: error.detail,
            retryable: error.retryable,
        }
    }
}

/// Domain-specific messaging when resolving the default Text AI binding.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TextAiResolveOptions {
    pub not_configured_code: &'static str,
    pub not_configured_detail: &'static str,
    pub missing_key_detail: &'static str,
}

impl Default for TextAiResolveOptions {
    fn default() -> Self {
        Self {
            not_configured_code: "text_ai.not_configured",
            not_configured_detail: "No Text AI model is configured. Configure a default Text AI model in Settings -> Model Assignments.",
            missing_key_detail: "Configure an API key for the Text AI profile before using AI features.",
        }
    }
}

/// Parameters for a single Text AI generation call.
#[derive(Debug, Clone)]
pub(crate) struct TextAiRequest<'a> {
    pub instructions: &'a str,
    pub input: &'a str,
    pub max_output_tokens: Option<u32>,
    /// `None` uses the resolved target's default; `Some(v)` overrides it.
    pub thinking_override: Option<bool>,
    /// `None` uses the resolved target's default; `Some(v)` overrides it.
    pub reasoning_override: Option<Option<ReasoningSetting>>,
}

impl<'a> TextAiRequest<'a> {
    pub(crate) fn new(instructions: &'a str, input: &'a str) -> Self {
        Self {
            instructions,
            input,
            max_output_tokens: None,
            thinking_override: None,
            reasoning_override: None,
        }
    }

    pub(crate) fn with_max_output_tokens(mut self, max_output_tokens: u32) -> Self {
        self.max_output_tokens = Some(max_output_tokens);
        self
    }

    /// Forces thinking and explicit reasoning controls off (useful for repair
    /// passes and low-latency command routing).
    pub(crate) fn without_thinking(mut self) -> Self {
        self.thinking_override = Some(false);
        self.reasoning_override = Some(None);
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TextAiResponse {
    pub text: String,
    pub model: String,
    pub provider: String,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub(crate) struct StructuredJsonOutcome<T> {
    pub value: T,
    pub raw_text: String,
    pub model: String,
    pub provider: String,
    pub repaired: bool,
}

fn try_resolve_binding(
    config: &AppConfig,
    profile_id: Option<&str>,
    model: &str,
    thinking_enabled: bool,
    reasoning_control: Option<ReasoningSetting>,
) -> Option<ResolvedTextAi> {
    let model = model.trim();
    if model.is_empty() || model.len() > 256 || model.chars().any(char::is_control) {
        return None;
    }
    let profile = profile_id
        .and_then(|id| find_profile(&config.asr.api_profiles, id))
        .filter(|profile| {
            resolve_profile_capability(profile.as_ref(), CAPABILITY_TEXT_GENERATION).is_ok()
        })?;
    Some(ResolvedTextAi {
        profile: profile.into_owned(),
        model: model.to_owned(),
        thinking_enabled,
        reasoning_control,
    })
}

/// Resolves the best available text-generation AI binding from `AppConfig`.
///
/// Priority order:
/// 1. `model_defaults.text`
/// 2. `learning_ai` (carrying its thinking/reasoning controls)
/// 3. `conversation_titles`
/// 4. `model_defaults.translation`
pub(crate) fn resolve_default_text_ai(config: &AppConfig) -> Option<ResolvedTextAi> {
    let mut effective = config.clone();
    effective.resolve_model_assignments();

    try_resolve_binding(
        &effective,
        effective.model_defaults.text.profile_id.as_deref(),
        &effective.model_defaults.text.model,
        false,
        None,
    )
    .or_else(|| {
        try_resolve_binding(
            &effective,
            effective.learning_ai.profile_id.as_deref(),
            &effective.learning_ai.model,
            effective.learning_ai.thinking_enabled,
            effective.learning_ai.reasoning_control.clone(),
        )
    })
    .or_else(|| {
        try_resolve_binding(
            &effective,
            effective.conversation_titles.profile_id.as_deref(),
            &effective.conversation_titles.model,
            false,
            None,
        )
    })
    .or_else(|| {
        try_resolve_binding(
            &effective,
            effective.model_defaults.translation.profile_id.as_deref(),
            &effective.model_defaults.translation.model,
            false,
            None,
        )
    })
}

async fn read_profile_api_key(
    profile: &ApiProfile,
    options: TextAiResolveOptions,
) -> Result<String, TextAiError> {
    if !profile.requires_api_key() {
        return Ok(String::new());
    }
    credentials::read_credential_for_use_async(&profile.id, &profile.provider)
        .await
        .map_err(|err| TextAiError::credential_failed(err.to_string()))?
        .ok_or_else(|| {
            TextAiError::not_configured(options.not_configured_code, options.missing_key_detail)
        })
}

/// Long-lived shared Text AI service backed by a reusable [`LlmClient`].
#[derive(Clone)]
pub(crate) struct TextAiService {
    llm: LlmClient,
}

impl TextAiService {
    #[cfg(test)]
    pub(crate) fn new(http: reqwest::Client) -> Self {
        Self {
            llm: LlmClient::new(http),
        }
    }

    pub(crate) fn with_local_llama(
        http: reqwest::Client,
        local_llama: Arc<LocalLlamaRuntime>,
    ) -> Self {
        Self {
            llm: LlmClient::with_local_llama(http, local_llama),
        }
    }

    pub(crate) fn request_timeout(&self, profile: &ApiProfile, model: &str) -> Duration {
        let timeout_ms = if profile.provider == LOCAL_LLAMA_PROVIDER {
            self.llm
                .local_llama_timeout_ms(model)
                .unwrap_or(profile.timeout_ms)
                .max(MIN_LOCAL_LLAMA_TIMEOUT_MS)
        } else if profile.timeout_ms == 0 {
            DEFAULT_REMOTE_TIMEOUT_MS
        } else {
            profile.timeout_ms
        };
        Duration::from_millis(timeout_ms)
    }

    /// Resolves the default Text AI target from `config` and loads its API key.
    pub(crate) async fn resolve_and_authorize(
        &self,
        config: &AppConfig,
        options: TextAiResolveOptions,
    ) -> Result<AuthorizedTextAi, TextAiError> {
        let target = resolve_default_text_ai(config).ok_or_else(|| {
            TextAiError::not_configured(options.not_configured_code, options.not_configured_detail)
        })?;
        let api_key = read_profile_api_key(&target.profile, options).await?;
        Ok(AuthorizedTextAi { target, api_key })
    }

    /// Generates text using an already-resolved and authorized Text AI target.
    pub(crate) async fn generate_with_target(
        &self,
        authorized: &AuthorizedTextAi,
        request: TextAiRequest<'_>,
        on_progress: Option<&LlmProgress>,
    ) -> Result<TextAiResponse, TextAiError> {
        let target = &authorized.target;
        let thinking_enabled = request.thinking_override.unwrap_or(target.thinking_enabled);
        let reasoning_control = match request.reasoning_override {
            Some(override_val) => override_val,
            None => target.reasoning_control.clone(),
        };
        let timeout = self.request_timeout(&target.profile, &target.model);
        let future = self.llm.generate(
            &target.profile,
            &authorized.api_key,
            LlmRequest {
                model: &target.model,
                instructions: request.instructions,
                input: request.input,
                max_output_tokens: request.max_output_tokens,
                thinking_enabled,
                reasoning_control,
            },
            on_progress,
        );
        let text = tokio::time::timeout(timeout, future)
            .await
            .map_err(|_| TextAiError::timeout("The Text AI request timed out"))?
            .map_err(TextAiError::from_llm_error)?;

        Ok(TextAiResponse {
            text,
            model: target.model.clone(),
            provider: target.profile.provider.clone(),
        })
    }

    /// Convenience helper that resolves the default Text AI target and generates text.
    #[allow(dead_code)]
    pub(crate) async fn generate(
        &self,
        config: &AppConfig,
        options: TextAiResolveOptions,
        request: TextAiRequest<'_>,
        on_progress: Option<&LlmProgress>,
    ) -> Result<TextAiResponse, TextAiError> {
        let authorized = self.resolve_and_authorize(config, options).await?;
        self.generate_with_target(&authorized, request, on_progress)
            .await
    }

    /// Generates a strict JSON object response validated by `parse_and_validate`,
    /// automatically running a single thinking-disabled repair pass on failure.
    #[allow(dead_code)]
    pub(crate) async fn generate_json_with_repair<T, P, R>(
        &self,
        authorized: &AuthorizedTextAi,
        request: TextAiRequest<'_>,
        invalid_response_code: &'static str,
        on_progress: Option<&LlmProgress>,
        parse_and_validate: P,
        build_repair_input: R,
    ) -> Result<StructuredJsonOutcome<T>, TextAiError>
    where
        P: Fn(Option<Value>, &str) -> Result<T, String>,
        R: FnOnce(&str, &str) -> String,
    {
        let first = self
            .generate_with_target(authorized, request.clone(), on_progress)
            .await?;
        match parse_and_validate(extract_json_object(&first.text), &first.text) {
            Ok(value) => Ok(StructuredJsonOutcome {
                value,
                raw_text: first.text,
                model: first.model,
                provider: first.provider,
                repaired: false,
            }),
            Err(first_err) => {
                let repair_input = build_repair_input(&first.text, &first_err);
                let mut repair_request =
                    TextAiRequest::new(request.instructions, &repair_input).without_thinking();
                repair_request.max_output_tokens = request.max_output_tokens;
                let second = self
                    .generate_with_target(authorized, repair_request, None)
                    .await?;
                let value = parse_and_validate(extract_json_object(&second.text), &second.text)
                    .map_err(|err| TextAiError::invalid_response(invalid_response_code, err))?;
                Ok(StructuredJsonOutcome {
                    value,
                    raw_text: second.text,
                    model: second.model,
                    provider: second.provider,
                    repaired: true,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::{Json, Router, routing::post};
    use serde_json::json;

    use crate::config::{ApiAuthMode, ModelBinding, TranslationBackend};
    use crate::providers::OPENAI_COMPATIBLE_PROVIDER;

    use super::*;

    fn text_profile(id: &str, base_url: Option<String>) -> ApiProfile {
        ApiProfile {
            id: id.into(),
            name: id.into(),
            provider: OPENAI_COMPATIBLE_PROVIDER.into(),
            base_url,
            auth_mode: ApiAuthMode::None,
            enabled_capabilities: vec![CAPABILITY_TEXT_GENERATION.into()],
            timeout_ms: 5_000,
            ..Default::default()
        }
    }

    #[test]
    fn resolve_default_text_ai_follows_fallback_priority() {
        let mut config = AppConfig::default();
        config.asr.api_profiles = vec![
            text_profile("p_text", Some("http://127.0.0.1:1/v1".into())),
            text_profile("p_learn", Some("http://127.0.0.1:2/v1".into())),
            text_profile("p_title", Some("http://127.0.0.1:3/v1".into())),
            text_profile("p_trans", Some("http://127.0.0.1:4/v1".into())),
        ];

        // 4th fallback: translation default
        config.model_defaults.translation = ModelBinding {
            backend: TranslationBackend::Api,
            profile_id: Some("p_trans".into()),
            model: "trans-model".into(),
        };
        let resolved = resolve_default_text_ai(&config).unwrap();
        assert_eq!(resolved.profile.id, "p_trans");
        assert_eq!(resolved.model, "trans-model");

        // 3rd fallback: conversation titles
        config.conversation_titles.use_default_model = false;
        config.conversation_titles.profile_id = Some("p_title".into());
        config.conversation_titles.model = "title-model".into();
        let resolved = resolve_default_text_ai(&config).unwrap();
        assert_eq!(resolved.profile.id, "p_title");
        assert_eq!(resolved.model, "title-model");

        // 2nd fallback: learning_ai preserves thinking & reasoning controls
        config.learning_ai.use_default_model = false;
        config.learning_ai.profile_id = Some("p_learn".into());
        config.learning_ai.model = "learn-model".into();
        config.learning_ai.thinking_enabled = true;
        config.learning_ai.reasoning_control = Some(ReasoningSetting::Effort("medium".into()));
        let resolved = resolve_default_text_ai(&config).unwrap();
        assert_eq!(resolved.profile.id, "p_learn");
        assert_eq!(resolved.model, "learn-model");
        assert!(resolved.thinking_enabled);
        assert_eq!(
            resolved.reasoning_control,
            Some(ReasoningSetting::Effort("medium".into()))
        );

        // 1st priority: model_defaults.text
        config.model_defaults.text = ModelBinding {
            backend: TranslationBackend::Api,
            profile_id: Some("p_text".into()),
            model: "text-model".into(),
        };
        let resolved = resolve_default_text_ai(&config).unwrap();
        assert_eq!(resolved.profile.id, "p_text");
        assert_eq!(resolved.model, "text-model");
        assert!(!resolved.thinking_enabled);
        assert!(resolved.reasoning_control.is_none());
    }

    #[tokio::test]
    async fn generate_json_with_repair_retries_once_and_returns_repaired_value() {
        let calls = Arc::new(AtomicUsize::new(0));
        let app = Router::new().route(
            "/v1/chat/completions",
            post({
                let calls = Arc::clone(&calls);
                move || {
                    let calls = Arc::clone(&calls);
                    async move {
                        let idx = calls.fetch_add(1, Ordering::SeqCst);
                        let content = if idx == 0 {
                            "not valid json"
                        } else {
                            "```json\n{\"action\":\"toggle_capture\",\"enabled\":true}\n```"
                        };
                        Json(json!({
                            "choices": [{"finish_reason": "stop", "message": {"content": content}}]
                        }))
                    }
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let mut config = AppConfig::default();
        config.asr.api_profiles = vec![text_profile("local", Some(format!("http://{addr}/v1")))];
        config.model_defaults.text = ModelBinding {
            backend: TranslationBackend::Api,
            profile_id: Some("local".into()),
            model: "test-model".into(),
        };

        let http = crate::http_client_builder().no_proxy().build().unwrap();
        let service = TextAiService::new(http);
        let authorized = service
            .resolve_and_authorize(&config, TextAiResolveOptions::default())
            .await
            .unwrap();

        let outcome = service
            .generate_json_with_repair(
                &authorized,
                TextAiRequest::new("Return JSON", "start capture").with_max_output_tokens(256),
                "command.invalid_response",
                None,
                |val, _| {
                    let obj = val.ok_or_else(|| "Expected JSON object".to_owned())?;
                    obj.get("action")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                        .ok_or_else(|| "Missing action".to_owned())
                },
                |prev, err| format!("Fix error: {err}\nPrevious: {prev}"),
            )
            .await
            .unwrap();

        server.abort();
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert!(outcome.repaired);
        assert_eq!(outcome.value, "toggle_capture");
        assert_eq!(outcome.model, "test-model");
        assert_eq!(outcome.provider, OPENAI_COMPATIBLE_PROVIDER);
        assert!(outcome.raw_text.contains("toggle_capture"));
    }
}
