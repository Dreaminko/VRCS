use axum::Json;
use axum::http::StatusCode;
use serde_json::{Value, json};

use crate::config::{ApiAuthMode, ApiProfile, AppConfig};
use crate::credentials;
use crate::providers::{
    self, BaseUrlPolicy, ProviderCategory, ProviderDefinition, ProviderServiceDefinition,
    ServiceAdapter,
};

use super::super::{ApiResult, SettingsContext, api_error};
use super::bindings::{
    config_uses_managed_llama, profile_usages_resolved, uses_global_translation_profile,
};
use super::{ModelCatalogQuery, credential_error, profile_api_key};

pub(super) fn provider_value(provider: ProviderDefinition) -> Value {
    let (base_url_mode, base_url_default) = match provider.connection.base_url {
        BaseUrlPolicy::Fixed(value) => ("fixed", Some(value)),
        BaseUrlPolicy::Regional => ("fixed", None),
        BaseUrlPolicy::Editable(value) => ("editable", (!value.is_empty()).then_some(value)),
    };
    let auth_modes = if provider.category == ProviderCategory::CustomProtocol {
        vec![ApiAuthMode::Bearer, ApiAuthMode::None]
    } else {
        vec![provider.connection.auth_mode]
    };
    let spec = providers::endpoint(provider.id);
    let fields = spec
        .map(|spec| {
            spec.connection_fields
                .iter()
                .map(|field| {
                    let mut entry = json!({
                        "id": field.id,
                        "label_key": field.label_key,
                        "type": field.field_type,
                        "required": field.required,
                        "default": field.default,
                    });
                    if !field.options.is_empty() {
                        entry["options"] = json!(
                            field
                                .options
                                .iter()
                                .map(
                                    |option| json!({ "value": option.value, "label": option.label })
                                )
                                .collect::<Vec<_>>()
                        );
                    }
                    entry
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let services = provider
        .services
        .iter()
        .map(service_value)
        .collect::<Vec<_>>();
    let default_timeout_ms = spec.map_or(crate::config::DEFAULT_PROFILE_TIMEOUT_MS, |s| {
        s.default_timeout_ms
    });
    let mut value = json!({
        "id": provider.id,
        "display_name": provider.display_name,
        "category": provider.category,
        "connection": {
            "base_url": {
                "mode": base_url_mode,
                "default": base_url_default,
            },
            "auth_modes": auth_modes,
            "default_auth_mode": provider.connection.auth_mode,
            "default_timeout_ms": default_timeout_ms,
            "fields": fields,
        },
        "services": services,
        "support_levels": provider.support_levels,
        "capabilities": provider.capabilities,
        "diagnostic_models": provider.diagnostic_models,
    });
    if let Some(defaults) = spec.and_then(|s| s.default_enabled_capabilities) {
        value["default_enabled_capabilities"] = json!(defaults);
    }
    value
}

fn service_value(service: &ProviderServiceDefinition) -> Value {
    json!({
        "id": service.id,
        "display_name": service.display_name,
        "capabilities": service.capabilities,
        "adapter": adapter_id(service.adapter),
        "recognition_transport": service.recognition_transport,
        "recognition_language_mode": service.recognition_language_mode,
        "recognition_segmentation": crate::providers::recognition_segmentation(service.id),
        "recognition_languages": service.recognition_languages,
        "min_silence_seconds": service.min_silence_seconds,
        "is_live_translation": crate::providers::is_live_translation(service.id),
        "partial_results": service.partial_results,
        "models": service.models,
        "model_listing": service.supports_model_listing,
        "supports_context": service.supports_context,
    })
}

fn adapter_id(adapter: ServiceAdapter) -> &'static str {
    match adapter {
        ServiceAdapter::AlibabaChatCompletions => "alibaba_chat_completions",
        ServiceAdapter::OpenAiResponses => "openai_responses",
        ServiceAdapter::OpenAiChatCompletions { .. } => "openai_chat_completions",
        ServiceAdapter::ManagedLlamaChatCompletions => "managed_llama_chat_completions",
        ServiceAdapter::GeminiGenerateContent => "gemini_generate_content",
        ServiceAdapter::DeepLTextTranslation => "deepl_text_translation",
        ServiceAdapter::MicrosoftTextTranslation => "microsoft_text_translation",
        ServiceAdapter::QwenRealtime => "qwen_realtime",
        ServiceAdapter::QwenLiveTranslate => "qwen_live_translate",
        ServiceAdapter::AlibabaTokenPlanRealtime => "alibaba_token_plan_realtime",
        ServiceAdapter::FunAsrRealtime => "fun_asr_realtime",
        ServiceAdapter::OpenAiRealtime => "openai_realtime",
        ServiceAdapter::GeminiTranscribe => "gemini_transcribe",
        ServiceAdapter::GeminiLiveTranslate => "gemini_live_translate",
        ServiceAdapter::OpenAiRealtimeTranslate => "openai_realtime_translate",
        ServiceAdapter::OpenAiAudioTranscriptions => "openai_audio_transcriptions",
        ServiceAdapter::MimoTranscription => "mimo_transcription",
        ServiceAdapter::VrcsLanChatCompletions => "vrcs_lan_chat_completions",
        ServiceAdapter::VrcsLanTranscription => "vrcs_lan_transcription",
    }
}

pub(super) async fn profile_value(
    profile: &ApiProfile,
    config: &AppConfig,
) -> Result<Value, String> {
    let mut resolved = config.clone();
    resolved.resolve_model_assignments();
    profile_value_resolved(profile, &resolved).await
}

async fn profile_value_resolved(profile: &ApiProfile, config: &AppConfig) -> Result<Value, String> {
    let status = if profile.requires_api_key() {
        credentials::credential_status_async(&profile.id, &profile.provider).await?
    } else {
        credentials::CredentialStatus::not_required()
    };
    profile_value_with_status(profile, config, status)
}

fn profile_value_with_status(
    profile: &ApiProfile,
    config: &AppConfig,
    status: credentials::CredentialStatus,
) -> Result<Value, String> {
    let provider = providers::definition(&profile.provider)
        .ok_or_else(|| format!("Unsupported API provider: {}", profile.provider))?;
    let active = config.asr.backend != crate::config::QWEN_MANAGED_BACKEND
        && config.asr.active_profile_id.as_deref() == Some(profile.id.as_str())
        && providers::resolve_profile_service(profile, &config.asr.backend).is_ok();
    let translation_active = uses_global_translation_profile(config, &profile.id);
    let services = provider
        .services
        .iter()
        .filter(|service| {
            service.capabilities.iter().any(|capability| {
                profile
                    .enabled_capabilities
                    .iter()
                    .any(|enabled| enabled == capability)
            })
        })
        .map(service_value)
        .collect::<Vec<_>>();
    Ok(json!({
        "id": profile.id,
        "name": profile.name,
        "provider": profile.provider,
        "provider_display_name": provider.display_name,
        "region": profile.region,
        "workspace_id": profile.workspace_id,
        "base_url": profile.base_url,
        "tls_cert_sha256": profile.tls_cert_sha256,
        "thinking_mode": profile.thinking_mode,
        "enabled_capabilities": profile.enabled_capabilities,
        "auth_mode": profile.auth_mode,
        "is_local": profile.is_local,
        "timeout_ms": profile.timeout_ms,
        "headers": profile.headers,
        "active": active,
        "translation_active": translation_active,
        "credential": status,
        "capabilities": providers::profile_capabilities(profile),
        "support_levels": providers::profile_support_levels(profile),
        "services": services,
        "status": "ready",
        "usages": profile_usages_resolved(config, &profile.id),
    }))
}

#[cfg(test)]
pub(super) fn unavailable_profile_value(profile: &ApiProfile, config: &AppConfig) -> Value {
    let mut resolved = config.clone();
    resolved.resolve_model_assignments();
    unavailable_profile_value_resolved(profile, &resolved)
}

fn unavailable_profile_value_resolved(profile: &ApiProfile, config: &AppConfig) -> Value {
    let provider = providers::definition(&profile.provider);
    let mut value = json!(profile);
    let object = value.as_object_mut().expect("profile object");
    object.extend(json!({
        "provider_display_name": provider.as_ref().map_or(profile.provider.as_str(), |provider| provider.display_name),
        "active": false,
        "translation_active": false,
        "status": if provider.is_some() { "credential_error" } else { "unsupported" },
        "credential": { "configured": false, "stored_configured": false, "environment_override": false, "source": null,
            "storage_available": false, "reason_code": "credentials.read_failed" },
        "capabilities": providers::profile_capabilities(profile).map_or_else(|| json!({
            "supports_asr": false, "supports_translation": false, "supports_text_generation": false,
            "supports_image_understanding": false, "supports_model_listing": false,
            "supports_context": false, "supports_streaming": false, "requires_api_key": false,
            "is_local": false, "supports_custom_translation_language": false, "supported_languages": []
        }), |capabilities| json!(capabilities)),
        "support_levels": { "asr": null, "translation": null },
        "usages": profile_usages_resolved(config, &profile.id),
    }).as_object().expect("profile status object").clone());
    value
}

fn build_managed_profile_value(
    profile: &ApiProfile,
    config: &AppConfig,
    status: credentials::CredentialStatus,
) -> Option<Value> {
    let mut value = profile_value_with_status(profile, config, status).ok()?;
    if let Some(object) = value.as_object_mut() {
        object.insert("managed".into(), json!(true));
    }
    Some(value)
}

pub(super) async fn profile_list_values_with<F, Fut>(
    config: &AppConfig,
    include_managed_llama: bool,
    resolve_bearer_statuses: F,
) -> Vec<Value>
where
    F: FnOnce(Vec<(String, String)>) -> Fut,
    Fut: std::future::Future<
            Output = Result<Vec<Result<credentials::CredentialStatus, String>>, String>,
        >,
{
    let mut managed_profiles = vec![providers::managed_index_translate_profile()];
    if include_managed_llama {
        managed_profiles.push(providers::managed_llama_profile());
    }
    let bearer_requests = config
        .asr
        .api_profiles
        .iter()
        .chain(managed_profiles.iter())
        .filter(|profile| profile.requires_api_key())
        .map(|profile| (profile.id.clone(), profile.provider.clone()))
        .collect::<Vec<_>>();
    let bearer_count = bearer_requests.len();
    let bearer_statuses = if bearer_requests.is_empty() {
        Vec::new()
    } else {
        match resolve_bearer_statuses(bearer_requests).await {
            Ok(statuses) => statuses,
            Err(error) => vec![Err(error); bearer_count],
        }
    };
    let mut bearer_statuses = bearer_statuses.into_iter();
    let mut profiles = Vec::with_capacity(config.asr.api_profiles.len() + managed_profiles.len());
    for profile in &config.asr.api_profiles {
        let status_result = if profile.requires_api_key() {
            bearer_statuses
                .next()
                .expect("batched credential status for bearer profile")
        } else {
            Ok(credentials::CredentialStatus::not_required())
        };
        let resolved =
            status_result.and_then(|status| profile_value_with_status(profile, config, status));
        profiles.push(match resolved {
            Ok(value) => value,
            Err(error) => {
                tracing::warn!(
                    profile_id = %profile.id,
                    %error,
                    "Failed to inspect API profile status"
                );
                unavailable_profile_value_resolved(profile, config)
            }
        });
    }
    for managed in &managed_profiles {
        let status_result = if managed.requires_api_key() {
            bearer_statuses
                .next()
                .expect("batched credential status for managed bearer profile")
        } else {
            Ok(credentials::CredentialStatus::not_required())
        };
        if let Ok(status) = status_result
            && let Some(value) = build_managed_profile_value(managed, config, status)
        {
            profiles.push(value);
        }
    }
    profiles
}

pub(super) async fn profile_list_response(state: &SettingsContext) -> ApiResult<Json<Value>> {
    let mut config = state.config.config.read().expect("config lock").clone();
    config.resolve_model_assignments();
    let include_managed_llama =
        state.content.local_llama_models.has_any() || config_uses_managed_llama(&config);
    let profiles = profile_list_values_with(
        &config,
        include_managed_llama,
        credentials::credential_statuses_async,
    )
    .await;
    Ok(Json(json!({ "profiles": profiles })))
}

pub(super) async fn service_models(
    state: &SettingsContext,
    profile: &ApiProfile,
    service: &ProviderServiceDefinition,
    query: ModelCatalogQuery,
) -> ApiResult<Json<Value>> {
    if profile.provider == providers::LOCAL_LLAMA_PROVIDER {
        let models = std::sync::Arc::clone(&state.content.local_llama_models);
        let catalog_data = tokio::task::spawn_blocking(move || models.model_catalog())
            .await
            .map_err(|error| {
                api_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "local_llama.internal_error",
                    error.to_string(),
                )
            })?;
        let mut catalog = json!(catalog_data);
        catalog["updated_at"] = json!(jiff::Timestamp::now().as_second());
        return Ok(Json(catalog));
    }
    let api_key = if profile.requires_api_key()
        && (service.supports_model_listing
            || service.id == providers::SERVICE_OPENROUTER_TRANSCRIPTION)
    {
        if query.refresh {
            profile_api_key(profile).await?
        } else {
            match credentials::read_credential_async(&profile.id, &profile.provider).await {
                Ok(Some(key)) => key,
                Ok(None) => String::new(),
                Err(error) if query.cached_only => {
                    return Ok(Json(json!({
                        "models": [], "model_details": {}, "updated_at": null,
                        "reason_code": crate::credentials::error_reason_code(&error),
                    })));
                }
                Err(error) => return Err(credential_error(error)),
            }
        }
    } else {
        String::new()
    };
    if !query.refresh
        && let Some(catalog) = state
            .integrations
            .model_catalogs
            .get(profile, service.id, &api_key)
    {
        return Ok(Json(catalog));
    }
    if query.cached_only {
        return Ok(Json(
            json!({ "models": [], "model_details": {}, "updated_at": null }),
        ));
    }
    let mut catalog = fetch_service_models(state, profile, service, &api_key).await?;
    catalog.0["updated_at"] = json!(jiff::Timestamp::now().as_second());
    state
        .integrations
        .model_catalogs
        .insert(profile, service.id, &api_key, catalog.0.clone());
    Ok(catalog)
}

async fn fetch_service_models(
    state: &SettingsContext,
    profile: &ApiProfile,
    service: &ProviderServiceDefinition,
    api_key: &str,
) -> ApiResult<Json<Value>> {
    if service.id == providers::SERVICE_VRCS_LAN_ASR {
        let lan = crate::lan_server::client::fetch_catalog(profile, api_key)
            .await
            .map_err(|error| api_error(StatusCode::BAD_GATEWAY, error.code, error.detail))?;
        return Ok(Json(
            json!({ "models": lan.asr.models, "model_details": {} }),
        ));
    }
    if service.id == providers::SERVICE_OPENROUTER_TRANSCRIPTION {
        let catalog = crate::llm::openrouter::fetch_transcription_catalog(
            &crate::http_client(),
            profile,
            api_key,
        )
        .await
        .map_err(|error| api_error(StatusCode::BAD_GATEWAY, error.code, error.detail))?;
        return Ok(Json(json!(catalog)));
    }
    if service.supports_model_listing {
        let mut catalog = state
            .content
            .llm
            .list_model_catalog(profile, api_key)
            .await
            .map_err(|error| api_error(StatusCode::BAD_GATEWAY, error.code, error.detail))?;
        catalog.models = providers::compatible_service_models(service, catalog.models);
        catalog
            .model_details
            .retain(|model, _| catalog.models.contains(model));
        if !catalog.models.is_empty() {
            return Ok(Json(json!(catalog)));
        }
    }
    if !service.models.is_empty() {
        let mut catalog = crate::llm::model_catalog::ModelCatalog {
            models: service
                .models
                .iter()
                .map(|model| (*model).to_owned())
                .collect(),
            ..Default::default()
        };
        crate::llm::models_dev::supplement(profile, &mut catalog);
        return Ok(Json(json!(catalog)));
    }
    if !service.supports_model_listing {
        return Err(api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "llm.models_unsupported",
            format!("Service {} does not expose model listing", service.id),
        ));
    }
    Err(api_error(
        StatusCode::BAD_GATEWAY,
        "llm.invalid_response",
        format!("Service {} did not return compatible models", service.id),
    ))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::routing::get;
    use axum::{Json, Router};
    use serde_json::{Value, json};
    use tokio::net::TcpListener;

    use crate::config::{ApiAuthMode, ApiProfile};
    use crate::providers;
    use crate::runtime::{ServiceContext, SettingsContext};

    use super::fetch_service_models;

    #[tokio::test]
    async fn openrouter_catalog_populated_by_service_is_reused_by_handlers_on_same_app_state() {
        let models_hits = Arc::new(AtomicUsize::new(0));
        let hits = Arc::clone(&models_hits);

        let app = Router::new().route(
            "/v1/models",
            get(move || {
                let hits = Arc::clone(&hits);
                async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    Json(json!({
                        "data": [
                            {
                                "id": "openai/gpt-4o-mini",
                                "architecture": {
                                    "input_modalities": ["text"],
                                    "output_modalities": ["text"]
                                },
                                "supported_parameters": ["reasoning"]
                            }
                        ]
                    }))
                }
            }),
        );

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server_task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let directory = tempfile::tempdir().unwrap();
        let mut handle = crate::start(crate::CoreOptions {
            config_path: directory.path().join("config.json"),
            host: Some("127.0.0.1".into()),
            port: Some(0),
            session_token: Some("shared-llm-cache-test".into()),
            vad_model_path: Some(directory.path().join("missing.onnx")),
            asr_model_dir: None,
        })
        .await
        .unwrap();

        let profile = ApiProfile {
            id: "openrouter-shared-cache-test".into(),
            name: "OpenRouter Mock".into(),
            provider: providers::OPENAI_COMPATIBLE_PROVIDER.into(),
            base_url: Some(format!("http://{addr}/v1")),
            auth_mode: ApiAuthMode::None,
            is_local: true,
            enabled_capabilities: vec![providers::CAPABILITY_TEXT_GENERATION.into()],
            ..ApiProfile::default()
        };

        // Cold fetch through TranslationService populates the shared openrouter::CatalogCache.
        let initial = handle
            .state
            .content
            .translation_service
            .llm_client()
            .openrouter_models(&profile, "test-key")
            .await
            .unwrap();
        assert_eq!(initial.models, ["openai/gpt-4o-mini"]);
        assert_eq!(models_hits.load(Ordering::SeqCst), 1);

        // All other long-lived services and handler contexts on the same AppState observe the warm cache.
        let settings_ctx = SettingsContext::from_app(&handle.state);
        let service_ctx = ServiceContext::from_app(&handle.state);
        let title_ctx = crate::app_ops::conversations::title_service_context(&service_ctx);
        let lan_deps = handle.state.lan_server_deps();
        let ocr_service = handle.vr_ocr_service();
        let vision_service = handle.vision_service();

        for (label, client) in [
            (
                "LearningService",
                handle.state.content.learning_service.llm(),
            ),
            ("TextAiService", handle.state.content.text_ai.llm()),
            ("VrOcrService", ocr_service.llm()),
            ("VisionService", vision_service.llm()),
            ("SettingsContext (catalog)", &settings_ctx.content.llm),
            ("ServiceContext (diagnostics)", &service_ctx.content.llm),
            ("TitleServiceContext", &title_ctx.llm),
            ("LanServerDeps", &lan_deps.llm),
        ] {
            let cached = client
                .openrouter_models(&profile, "test-key")
                .await
                .unwrap();
            assert_eq!(
                cached.models,
                ["openai/gpt-4o-mini"],
                "{label} catalog mismatch"
            );
            assert_eq!(
                models_hits.load(Ordering::SeqCst),
                1,
                "{label} should reuse the warm openrouter::CatalogCache without refetching"
            );
        }

        // Also verify fetch_service_models executes end-to-end through SettingsContext::content::llm.
        let resolved =
            providers::resolve_profile_capability(&profile, providers::CAPABILITY_TEXT_GENERATION)
                .unwrap();
        let Json(catalog): Json<Value> =
            fetch_service_models(&settings_ctx, &profile, resolved.service, "")
                .await
                .unwrap();
        let models = catalog["models"].as_array().unwrap();
        assert!(
            models
                .iter()
                .any(|model| model.as_str() == Some("openai/gpt-4o-mini")),
            "expected mock model in catalog response: {catalog}"
        );

        handle.stop();
        let _ = handle.wait().await;
        server_task.abort();
    }
}
