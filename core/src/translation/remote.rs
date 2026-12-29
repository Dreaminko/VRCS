//! Remote profile resolution, cloud Index-Translate, VRCS LAN, and generic LLM translation.

use std::borrow::Cow;

use serde_json::Value;

use crate::config::{ApiProfile, TranslationTargetConfig};
use crate::credentials;
use crate::llm::{LlmCacheHints, LlmRequest};
use crate::providers::{self, CAPABILITY_TEXT_TRANSLATION, ServiceAdapter};

use super::{
    TranslationError, TranslationPromptBuilder, TranslationRequest, TranslationResult,
    TranslationService, deepl, error, local_adapters, microsoft, plamo_supports_language,
};

impl TranslationService {
    pub(super) async fn resolve_remote_profile<'a>(
        &self,
        target_config: &TranslationTargetConfig,
        profiles: &'a [ApiProfile],
    ) -> Result<(Cow<'a, ApiProfile>, String, ServiceAdapter), TranslationError> {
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

    pub(super) async fn translate_remote(
        &self,
        profile: &ApiProfile,
        api_key: &str,
        adapter: ServiceAdapter,
        request: &TranslationRequest<'_>,
    ) -> Result<TranslationResult, TranslationError> {
        let target = &request.target_config.target_language;
        match adapter {
            ServiceAdapter::DeepLTextTranslation => {
                deepl::translate(
                    &self.http,
                    profile,
                    api_key,
                    request.text,
                    request.source_language,
                    target,
                )
                .await
            }
            ServiceAdapter::MicrosoftTextTranslation => {
                microsoft::translate(
                    &self.http,
                    profile,
                    api_key,
                    request.text,
                    request.source_language,
                    target,
                )
                .await
            }
            ServiceAdapter::VrcsLanChatCompletions => {
                self.translate_vrcs_lan(profile, api_key, request).await
            }
            ServiceAdapter::OpenAiResponses
            | ServiceAdapter::OpenAiChatCompletions { .. }
            | ServiceAdapter::AlibabaChatCompletions
            | ServiceAdapter::GeminiGenerateContent => {
                if profile.provider == providers::INDEX_TRANSLATE_PROVIDER {
                    self.translate_index_cloud(profile, api_key, request).await
                } else {
                    self.llm(profile, api_key, request).await
                }
            }
            adapter => Err(error(
                "translation.unsupported_provider",
                format!("Unsupported translation service adapter: {adapter:?}"),
                false,
            )),
        }
    }

    async fn translate_vrcs_lan(
        &self,
        profile: &ApiProfile,
        api_key: &str,
        request: &TranslationRequest<'_>,
    ) -> Result<TranslationResult, TranslationError> {
        let target = &request.target_config.target_language;
        if request.target_config.model == providers::VRCS_LAN_PLAMO_MODEL_ID {
            if !plamo_supports_language(target) {
                return Err(error(
                    "translation.invalid_target_language",
                    format!("PLaMo does not support target language: {target}"),
                    false,
                ));
            }
            let glossary = self.glossary_rules(request.source_language, target);
            let translated = crate::lan_server::client::translate_plamo(
                profile,
                api_key,
                request.text,
                request.source_language,
                target,
                request.context,
                &glossary,
                request.prompt.max_chars as usize,
                request.room_context,
                request.on_progress,
            )
            .await?;
            Ok(TranslationResult::new(
                translated,
                request.source_language,
                target,
                profile.provider.clone(),
                Some(providers::VRCS_LAN_PLAMO_MODEL_ID.to_owned()),
            ))
        } else {
            self.llm(profile, api_key, request).await
        }
    }

    pub(super) async fn translate_index_cloud(
        &self,
        profile: &ApiProfile,
        api_key: &str,
        request: &TranslationRequest<'_>,
    ) -> Result<TranslationResult, TranslationError> {
        let target = &request.target_config.target_language;
        let model = &request.target_config.model;
        let glossary = self.glossary_rules(request.source_language, target);
        let input = local_adapters::build_index_translate_prompt(
            request.text,
            request.source_language,
            target,
            &glossary,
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
                request.on_progress,
            )
            .await?;
        Ok(TranslationResult::new(
            translated,
            request.source_language,
            target,
            profile.provider.clone(),
            Some(model.clone()),
        ))
    }

    pub(super) async fn llm(
        &self,
        profile: &ApiProfile,
        api_key: &str,
        request: &TranslationRequest<'_>,
    ) -> Result<TranslationResult, TranslationError> {
        let target = &request.target_config.target_language;
        let model = &request.target_config.model;
        let glossary_source = (!request.prompt.cache_optimization_enabled)
            .then_some(request.source_language)
            .flatten();
        let glossary = self
            .glossary
            .as_ref()
            .map(|glossary| glossary.llm_snapshot_for(glossary_source, target));
        let builder = TranslationPromptBuilder::new(request.prompt);
        let builder = match glossary.as_ref() {
            Some(glossary) => builder.with_formatted_glossary(glossary.formatted()),
            None => builder,
        };
        let builder = match request.room_context {
            Some(room) => builder.with_room_context(room),
            None => builder,
        };
        let prompt = builder.build(
            request.source_language,
            target,
            request.context,
            request.text,
        );
        let cache_key = request.prompt.cache_optimization_enabled.then(|| {
            build_prompt_cache_key(
                &profile.id,
                model,
                target,
                request
                    .room_context
                    .and_then(|room| room.world_name.as_deref()),
            )
        });
        let cache_hints = if request.prompt.cache_optimization_enabled {
            LlmCacheHints {
                static_prefix_len: prompt.static_prefix_len,
                prompt_cache_key: cache_key.as_deref(),
            }
        } else {
            LlmCacheHints::default()
        };
        let translated = self
            .llm
            .generate_for_capability_with_cache(
                profile,
                api_key,
                CAPABILITY_TEXT_TRANSLATION,
                LlmRequest {
                    model,
                    instructions: &prompt.instructions,
                    input: &prompt.input,
                    max_output_tokens: None,
                    thinking_enabled: request.target_config.thinking_enabled,
                    reasoning_control: request.target_config.reasoning_control.clone(),
                },
                cache_hints,
                request.on_progress,
            )
            .await?;
        Ok(TranslationResult::new(
            translated,
            request.source_language,
            target,
            profile.provider.clone(),
            Some(model.clone()),
        ))
    }
}

pub(super) fn build_prompt_cache_key(
    profile_id: &str,
    model: &str,
    target_language: &str,
    scope_hint: Option<&str>,
) -> String {
    use sha2::{Digest, Sha256};
    use std::fmt::Write as _;

    let mut hasher = Sha256::new();
    hasher.update(profile_id.as_bytes());
    hasher.update([0]);
    hasher.update(model.as_bytes());
    hasher.update([0]);
    hasher.update(target_language.as_bytes());
    hasher.update([0]);
    if let Some(scope) = scope_hint {
        hasher.update(scope.as_bytes());
    }
    let digest = hasher.finalize();
    let mut key = String::with_capacity(32);
    key.push_str("vrcs-tr-");
    for byte in &digest[..12] {
        let _ = write!(key, "{byte:02x}");
    }
    key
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
    use std::sync::Arc;

    use crate::config::TranslationPromptConfig;

    use super::*;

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
        let prompt = TranslationPromptConfig::default();
        let context = [super::super::TranslationContextEntry {
            source: "speaker".into(),
            text: "Previous subtitle that must not leak into prompt".into(),
            created_at: String::new(),
            speaker: None,
        }];
        let request = TranslationRequest {
            target_config: &target,
            prompt: &prompt,
            profiles: &[],
            text: "Hello",
            source_language: Some("en"),
            context: &context,
            room_context: None,
            on_progress: None,
            skip_same_language_check: false,
        };
        let result = service
            .translate_index_cloud(&mock_profile, "", &request)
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
            "请将以下英语文本翻译成韩语，直接输出翻译结果，不要进行任何解释。\n\nHello"
        );
    }
}
