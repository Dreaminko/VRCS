mod bindings;
mod catalog;
mod lifecycle;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::config::{ApiAuthMode, ApiProfile, DEFAULT_PROFILE_TIMEOUT_MS, HttpHeaderConfig};
use crate::credentials;
use crate::providers::{
    self, CAPABILITY_IMAGE_UNDERSTANDING, CAPABILITY_SPEECH_TO_TEXT, CAPABILITY_TEXT_GENERATION,
    CAPABILITY_TEXT_TRANSLATION,
};

use super::{ApiResult, SettingsContext, api_error};
use bindings::{
    apply_profile_compatibility_fallbacks, clear_model_bindings,
    credential_reconfirmation_required, disable_cloud_recognition, disable_title_profile,
    disable_translation_profile, disable_vision_profile, normalize_profile_fields,
    profile_side_effects, profile_usages, uses_translation_profile,
};
use catalog::{profile_list_response, profile_value, provider_value, service_models};
use lifecycle::{
    api_detail, bump_config_revision, commit_profile_config, reload_after_credential_change,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CreateProfileInput {
    name: String,
    provider: String,
    #[serde(default)]
    enabled_capabilities: Option<Vec<String>>,
    #[serde(default)]
    region: Option<String>,
    #[serde(default)]
    workspace_id: Option<String>,
    #[serde(default)]
    base_url: Option<String>,
    #[serde(default)]
    tls_cert_sha256: Option<String>,
    #[serde(default)]
    thinking_mode: Option<String>,
    #[serde(default)]
    auth_mode: Option<ApiAuthMode>,
    #[serde(default)]
    is_local: Option<bool>,
    #[serde(default)]
    timeout_ms: Option<u64>,
    #[serde(default)]
    headers: Option<Vec<HttpHeaderConfig>>,
    #[serde(default)]
    api_key: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct UpdateProfileInput {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    enabled_capabilities: Option<Vec<String>>,
    #[serde(default, deserialize_with = "nullable_field")]
    region: Option<Option<String>>,
    #[serde(default, deserialize_with = "nullable_field")]
    workspace_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "nullable_field")]
    base_url: Option<Option<String>>,
    #[serde(default, deserialize_with = "nullable_field")]
    tls_cert_sha256: Option<Option<String>>,
    #[serde(default, deserialize_with = "nullable_field")]
    thinking_mode: Option<Option<String>>,
    #[serde(default)]
    auth_mode: Option<ApiAuthMode>,
    #[serde(default)]
    is_local: Option<bool>,
    #[serde(default)]
    timeout_ms: Option<u64>,
    #[serde(default)]
    headers: Option<Vec<HttpHeaderConfig>>,
    #[serde(default)]
    api_key: Option<String>,
}

fn nullable_field<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(deserializer).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CredentialInput {
    api_key: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ActiveProfileInput {
    profile_id: String,
    service_id: String,
}

#[derive(Default, Deserialize)]
pub(super) struct ModelCatalogQuery {
    #[serde(default)]
    pub(super) refresh: bool,
    #[serde(default)]
    pub(super) cached_only: bool,
}

#[derive(Default, Deserialize)]
pub(super) struct ProfileMutationQuery {
    #[serde(default)]
    dry_run: bool,
}

pub(super) async fn provider_list() -> Json<Value> {
    let providers = providers::catalog()
        .into_iter()
        .map(provider_value)
        .collect::<Vec<_>>();
    Json(json!({ "providers": providers }))
}

pub(super) async fn profile_list(State(state): State<SettingsContext>) -> ApiResult<Json<Value>> {
    profile_list_response(&state).await
}

pub(super) async fn profile_create(
    State(state): State<SettingsContext>,
    Json(input): Json<CreateProfileInput>,
) -> ApiResult<Json<Value>> {
    credentials::finish_mutation(async move {
        if input.provider == providers::LOCAL_LLAMA_PROVIDER {
            return Err(profile_invalid(
                "Managed local llama.cpp profiles are built-in and cannot be created manually"
                    .to_string(),
            ));
        }
        if input.provider == providers::INDEX_TRANSLATE_PROVIDER {
            return Err(profile_invalid(
                "Index-Translate is a built-in API profile and cannot be created manually"
                    .to_string(),
            ));
        }
        let _config_control = state.config.config_control.lock().await;
        let enabled_capabilities = match input.enabled_capabilities {
            Some(capabilities) => capabilities,
            None => providers::provider_capability_ids(&input.provider)
                .ok_or_else(|| {
                    profile_invalid(format!("Unsupported API provider: {}", input.provider))
                })?
                .into_iter()
                .map(str::to_owned)
                .collect(),
        };
        let mut profile = ApiProfile {
            id: uuid::Uuid::new_v4().to_string(),
            name: input.name,
            provider: input.provider,
            region: input.region,
            workspace_id: input.workspace_id,
            base_url: input.base_url,
            tls_cert_sha256: input.tls_cert_sha256,
            thinking_mode: input.thinking_mode,
            enabled_capabilities,
            auth_mode: input.auth_mode.unwrap_or_default(),
            is_local: input.is_local.unwrap_or(false),
            timeout_ms: input.timeout_ms.unwrap_or(DEFAULT_PROFILE_TIMEOUT_MS),
            headers: input.headers.unwrap_or_default(),
        };
        normalize_profile_fields(&mut profile).map_err(profile_validation_error)?;
        if profile.requires_api_key()
            && input
                .api_key
                .as_ref()
                .is_some_and(|key| key.trim().len() > 4096)
        {
            return Err(profile_validation_error(
                providers::ProfileValidationError::new("api_key", "API key length is invalid"),
            ));
        }
        let mut candidate = state.config.config.read().expect("config lock").clone();
        candidate.asr.api_profiles.push(profile.clone());
        let api_key = input
            .api_key
            .as_deref()
            .map(str::trim)
            .filter(|value| profile.requires_api_key() && !value.is_empty());
        if let Some(api_key) = api_key {
            {
                let mut validated = candidate.clone();
                validated.resolve_model_assignments();
                validated.validate_settings().map_err(profile_invalid)?;
            }
            Box::pin(super::settings::commit_profile_candidate(
                &state, candidate, &profile, api_key,
            ))
            .await?;
        } else {
            Box::pin(commit_profile_config(&state, candidate)).await?;
        }
        let config = state.config.config.read().expect("config lock").clone();
        Ok(Json(
            profile_value(&profile, &config)
                .await
                .map_err(credential_error)?,
        ))
    })
    .await
    .map_err(credential_error)?
}

pub(super) async fn profile_update(
    State(state): State<SettingsContext>,
    Path(profile_id): Path<String>,
    Query(query): Query<ProfileMutationQuery>,
    Json(input): Json<UpdateProfileInput>,
) -> ApiResult<Json<Value>> {
    credentials::finish_mutation(async move {
        if providers::is_managed_profile_id(&profile_id) {
            return Err(profile_invalid(
                "Built-in API profiles are read-only".to_string(),
            ));
        }
        let _config_control = state.config.config_control.lock().await;
        let current = state.config.config.read().expect("config lock").clone();
        let mut candidate = current.clone();
        let updated = {
            let profile = candidate
                .asr
                .api_profiles
                .iter_mut()
                .find(|profile| profile.id == profile_id)
                .ok_or_else(profile_not_found)?;
            if let Some(name) = input.name {
                profile.name = name;
            }
            if let Some(enabled_capabilities) = input.enabled_capabilities {
                profile.enabled_capabilities = enabled_capabilities;
            }
            if let Some(region) = input.region {
                profile.region = region;
            }
            if let Some(workspace_id) = input.workspace_id {
                profile.workspace_id = workspace_id;
            }
            if let Some(base_url) = input.base_url {
                profile.base_url = base_url;
            }
            if let Some(tls_cert_sha256) = input.tls_cert_sha256 {
                profile.tls_cert_sha256 = tls_cert_sha256;
            }
            if let Some(thinking_mode) = input.thinking_mode {
                profile.thinking_mode = thinking_mode;
            }
            if let Some(auth_mode) = input.auth_mode {
                profile.auth_mode = auth_mode;
            }
            if let Some(is_local) = input.is_local {
                profile.is_local = is_local;
            }
            if let Some(timeout_ms) = input.timeout_ms {
                profile.timeout_ms = timeout_ms;
            }
            if let Some(headers) = input.headers {
                profile.headers = headers;
            }
            normalize_profile_fields(profile).map_err(profile_validation_error)?;
            profile.clone()
        };
        let api_key = input
            .api_key
            .as_deref()
            .map(str::trim)
            .filter(|value| updated.requires_api_key() && !value.is_empty());
        let previous = current
            .asr
            .api_profiles
            .iter()
            .find(|profile| profile.id == profile_id)
            .expect("profile exists");
        let status = if updated.requires_api_key() {
            credentials::credential_status_async(&profile_id, &updated.provider)
                .await
                .map_err(credential_error)?
        } else {
            credentials::CredentialStatus::not_required()
        };
        if credential_reconfirmation_required(
            previous,
            &updated,
            api_key.is_some(),
            status.configured,
        ) {
            return Err(api_error(
                StatusCode::CONFLICT,
                "profile.credential_reconfirm_required",
                "Enter an API key again before changing this authenticated connection",
            ));
        }
        if let Some(api_key) = api_key {
            if api_key.len() > 4096 {
                return Err(profile_validation_error(
                    providers::ProfileValidationError::new("api_key", "API key length is invalid"),
                ));
            }
            if status.environment_override {
                return Err(api_error(
                    StatusCode::CONFLICT,
                    "profile.credential_environment_managed",
                    "This API key is managed by an environment variable",
                ));
            }
        }
        apply_profile_compatibility_fallbacks(&mut candidate, &updated);
        let side_effects = profile_side_effects(&current, &candidate, &profile_id);
        if query.dry_run {
            candidate.validate_settings().map_err(profile_invalid)?;
            return Ok(Json(json!({ "side_effects": side_effects })));
        }
        if let Some(api_key) = api_key {
            candidate.validate_settings().map_err(profile_invalid)?;
            Box::pin(super::settings::commit_profile_candidate(
                &state, candidate, &updated, api_key,
            ))
            .await?;
        } else {
            Box::pin(commit_profile_config(&state, candidate)).await?;
        }
        let config = state.config.config.read().expect("config lock").clone();
        let mut response = profile_value(&updated, &config)
            .await
            .map_err(credential_error)?;
        response["side_effects"] = json!(side_effects);
        Ok(Json(response))
    })
    .await
    .map_err(credential_error)?
}

pub(super) async fn profile_delete(
    State(state): State<SettingsContext>,
    Path(profile_id): Path<String>,
    Query(query): Query<ProfileMutationQuery>,
) -> ApiResult<Json<Value>> {
    credentials::finish_mutation(async move {
        if providers::is_managed_profile_id(&profile_id) {
            return Err(profile_invalid(
                "Built-in API profiles are read-only".to_string(),
            ));
        }
        let _config_control = state.config.config_control.lock().await;
        let current = state.config.config.read().expect("config lock").clone();
        let mut candidate = current.clone();
        let profile = candidate
            .asr
            .api_profiles
            .iter()
            .find(|profile| profile.id == profile_id)
            .cloned()
            .ok_or_else(profile_not_found)?;
        candidate
            .asr
            .api_profiles
            .retain(|item| item.id != profile_id);
        clear_model_bindings(&mut candidate, &profile_id);
        if candidate.asr.active_profile_id.as_deref() == Some(profile_id.as_str()) {
            disable_cloud_recognition(&mut candidate);
        }
        if uses_translation_profile(&candidate, &profile_id) {
            disable_translation_profile(&mut candidate, &profile_id);
        }
        disable_vision_profile(&mut candidate, &profile_id);
        disable_title_profile(&mut candidate, &profile_id);
        if query.dry_run {
            candidate.resolve_model_assignments();
            candidate.validate_settings().map_err(profile_invalid)?;
            return Ok(Json(
                json!({ "side_effects": profile_usages(&current, &profile_id) }),
            ));
        }
        #[cfg(not(target_os = "linux"))]
        let previous_credential =
            credentials::read_profile_stored_for_use_async(&profile.id, &profile.provider)
                .await
                .map_err(credential_error)?;
        Box::pin(commit_profile_config(&state, candidate)).await?;
        if let Err(error) =
            credentials::delete_credential_async(&profile.id, &profile.provider).await
        {
            if credentials::error_reason_code(&error) == Some("credentials.no_service") {
                tracing::debug!(%error, "Skipping credential cleanup during profile delete because Secret Service is unavailable");
            } else {
                let mut recovery_errors = Vec::new();
                #[cfg(not(target_os = "linux"))]
                if let Err(recovery) =
                    lifecycle::restore_credential(&profile, previous_credential).await
                {
                    recovery_errors.push(format!("credential rollback failed: {recovery}"));
                }
                if let Err(recovery) = Box::pin(commit_profile_config(&state, current)).await {
                    recovery_errors.push(api_detail(&recovery));
                }
                if !recovery_errors.is_empty() {
                    return Err(api_error(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "settings.rollback_failed",
                        format!("{error}; {}", recovery_errors.join("; ")),
                    ));
                }
                return Err(credential_error(error));
            }
        }
        Ok(Json(
            json!({ "deleted": true, "side_effects": profile_usages(&current, &profile_id) }),
        ))
    })
    .await
    .map_err(credential_error)?
}

pub(super) async fn credential_write(
    State(state): State<SettingsContext>,
    Path(profile_id): Path<String>,
    Json(input): Json<CredentialInput>,
) -> ApiResult<Json<Value>> {
    credentials::finish_mutation(async move {
        if input.api_key.trim().is_empty() || input.api_key.trim().len() > 4096 {
            return Err(profile_validation_error(
                providers::ProfileValidationError::new("api_key", "API key length is invalid"),
            ));
        }
        let _config_control = state.config.config_control.lock().await;
        let _capture_control = state.capture.capture_control.lock().await;
        let config = state.config.config.read().expect("config lock").clone();
        let profile = config
            .asr
            .api_profiles
            .iter()
            .find(|profile| profile.id == profile_id)
            .cloned()
            .ok_or_else(profile_not_found)?;
        providers::definition(&profile.provider).ok_or_else(|| {
            profile_invalid(format!("Unsupported API provider: {}", profile.provider))
        })?;
        if !profile.requires_api_key() {
            return Err(profile_invalid(
                "This API profile does not use an API key".into(),
            ));
        }
        let previous =
            credentials::read_profile_stored_for_use_async(&profile.id, &profile.provider)
                .await
                .map_err(credential_error)?;
        credentials::write_credential_async(&profile.id, &profile.provider, &input.api_key)
            .await
            .map_err(credential_error)?;
        reload_after_credential_change(&state, &config, &profile, previous).await?;
        bump_config_revision(&state);
        Ok(Json(
            profile_value(&profile, &config)
                .await
                .map_err(credential_error)?,
        ))
    })
    .await
    .map_err(credential_error)?
}

pub(super) async fn credential_delete(
    State(state): State<SettingsContext>,
    Path(profile_id): Path<String>,
) -> ApiResult<Json<Value>> {
    credentials::finish_mutation(async move {
        let _config_control = state.config.config_control.lock().await;
        let _capture_control = state.capture.capture_control.lock().await;
        let config = state.config.config.read().expect("config lock").clone();
        let profile = config
            .asr
            .api_profiles
            .iter()
            .find(|profile| profile.id == profile_id)
            .cloned()
            .ok_or_else(profile_not_found)?;
        if credentials::credential_status_async(&profile.id, &profile.provider)
            .await
            .map_err(credential_error)?
            .environment_override
        {
            return Err(api_error(
                StatusCode::CONFLICT,
                "profile.credential_environment_managed",
                "This API key is managed by an environment variable",
            ));
        }
        let previous =
            credentials::read_profile_stored_for_use_async(&profile.id, &profile.provider)
                .await
                .map_err(credential_error)?;
        credentials::delete_credential_async(&profile.id, &profile.provider)
            .await
            .map_err(credential_error)?;
        reload_after_credential_change(&state, &config, &profile, previous).await?;
        bump_config_revision(&state);
        Ok(Json(
            profile_value(&profile, &config)
                .await
                .map_err(credential_error)?,
        ))
    })
    .await
    .map_err(credential_error)?
}

pub(super) async fn profile_activate(
    State(state): State<SettingsContext>,
    Json(input): Json<ActiveProfileInput>,
) -> ApiResult<Json<Value>> {
    credentials::finish_mutation(async move {
        let _config_control = state.config.config_control.lock().await;
        let mut candidate = state.config.config.read().expect("config lock").clone();
        let profile = candidate
            .asr
            .api_profiles
            .iter()
            .find(|profile| profile.id == input.profile_id)
            .ok_or_else(profile_not_found)?;
        let resolved = providers::resolve_profile_service(profile, &input.service_id)
            .map_err(profile_invalid)?;
        if !resolved
            .service
            .capabilities
            .contains(&CAPABILITY_SPEECH_TO_TEXT)
            || resolved.service.recognition_transport.is_none()
        {
            return Err(profile_invalid(
                "The selected service does not support speech recognition".into(),
            ));
        }
        if profile.requires_api_key() {
            credentials::read_credential_for_use_async(&profile.id, &profile.provider)
                .await
                .map_err(credential_error)?;
            let status = credentials::credential_status_async(&profile.id, &profile.provider)
                .await
                .map_err(credential_error)?;
            if !status.configured {
                return Err(api_error(
                    StatusCode::CONFLICT,
                    "profile.credential_missing",
                    "Configure an API key before activating this profile",
                ));
            }
        }
        ensure_asr_profile_ready(profile)?;
        let settings = candidate
            .asr
            .service_settings
            .get(&input.service_id)
            .ok_or_else(|| {
                profile_invalid(format!(
                    "Recognition service settings are missing for {}",
                    input.service_id
                ))
            })?;
        if !providers::recognition_model_supported(resolved.service, &settings.model) {
            return Err(profile_invalid(format!(
                "Unsupported model for recognition service {}: {}",
                input.service_id, settings.model
            )));
        }
        candidate.asr.active_profile_id = Some(input.profile_id);
        candidate.asr.backend = input.service_id;
        if resolved.service.min_silence_seconds > 0.1 {
            candidate.vad.silence_seconds = candidate
                .vad
                .silence_seconds
                .max(resolved.service.min_silence_seconds);
        }
        commit_profile_config(&state, candidate).await?;
        profile_list_response(&state).await
    })
    .await
    .map_err(credential_error)?
}

pub(super) async fn profile_models(
    State(state): State<SettingsContext>,
    Path(profile_id): Path<String>,
    Query(query): Query<ModelCatalogQuery>,
) -> ApiResult<Json<Value>> {
    let config = state.config.config.read().expect("config lock").clone();
    let profile = providers::find_profile(&config.asr.api_profiles, &profile_id)
        .ok_or_else(profile_not_found)?;
    let resolved = [
        CAPABILITY_TEXT_GENERATION,
        CAPABILITY_TEXT_TRANSLATION,
        CAPABILITY_IMAGE_UNDERSTANDING,
    ]
    .into_iter()
    .find_map(|capability| providers::resolve_profile_capability(profile.as_ref(), capability).ok())
    .ok_or_else(|| {
        api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "llm.models_unsupported",
            "This API profile does not expose LLM models",
        )
    })?;
    service_models(&state, profile.as_ref(), resolved.service, query).await
}

pub(super) async fn profile_service_models(
    State(state): State<SettingsContext>,
    Path((profile_id, service_id)): Path<(String, String)>,
    Query(query): Query<ModelCatalogQuery>,
) -> ApiResult<Json<Value>> {
    let config = state.config.config.read().expect("config lock").clone();
    let profile = providers::find_profile(&config.asr.api_profiles, &profile_id)
        .ok_or_else(profile_not_found)?;
    let resolved = providers::resolve_profile_service(profile.as_ref(), &service_id)
        .map_err(profile_invalid)?;
    service_models(&state, profile.as_ref(), resolved.service, query).await
}

pub(super) async fn profile_api_key(profile: &ApiProfile) -> ApiResult<String> {
    if !profile.requires_api_key() {
        return Ok(String::new());
    }
    credentials::read_credential_for_use_async(&profile.id, &profile.provider)
        .await
        .map_err(credential_error)?
        .ok_or_else(|| {
            api_error(
                StatusCode::CONFLICT,
                "profile.credential_missing",
                "Configure an API key before using this profile",
            )
        })
}

pub(super) fn profile_not_found() -> (StatusCode, Json<Value>) {
    api_error(
        StatusCode::NOT_FOUND,
        "profile.not_found",
        "The API profile does not exist",
    )
}

pub(super) fn ensure_asr_profile_ready(profile: &ApiProfile) -> ApiResult<()> {
    if let Some(check) =
        providers::endpoint(&profile.provider).and_then(|spec| spec.ensure_asr_ready)
    {
        check(profile).map_err(|(code, detail)| {
            api_error(StatusCode::UNPROCESSABLE_ENTITY, code, detail.to_string())
        })?;
    }
    Ok(())
}

fn credential_error(detail: String) -> (StatusCode, Json<Value>) {
    api_error(
        StatusCode::INTERNAL_SERVER_ERROR,
        crate::credentials::error_reason_code(&detail).unwrap_or("profile.credential_store_failed"),
        detail,
    )
}

fn profile_invalid(detail: String) -> (StatusCode, Json<Value>) {
    api_error(StatusCode::UNPROCESSABLE_ENTITY, "profile.invalid", detail)
}

fn profile_validation_error(error: providers::ProfileValidationError) -> (StatusCode, Json<Value>) {
    let mut response = profile_invalid(error.detail);
    response.1["field"] = json!(error.field);
    response
}

#[cfg(test)]
mod tests {
    use super::bindings::{
        apply_profile_compatibility_fallbacks, clear_model_bindings, connection_origin_changed,
        credential_reconfirmation_required, disable_title_profile, disable_translation_profile,
        disable_vision_profile, normalize_profile_fields, profile_side_effects, profile_usages,
        uses_translation_profile,
    };
    use super::catalog::{profile_list_values_with, provider_value, unavailable_profile_value};
    use super::*;
    use crate::providers::{
        ALIBABA_PROVIDER, GROQ_PROVIDER, OPENAI_COMPATIBLE_PROVIDER, OPENAI_PROVIDER,
        SERVICE_GROQ_TRANSCRIPTION,
    };

    #[test]
    fn model_assignment_profile_impact_keeps_invalid_followers_without_rebinding() {
        let mut config = crate::config::AppConfig::default();
        let profile = ApiProfile {
            id: "shared".into(),
            name: "Shared".into(),
            provider: OPENAI_COMPATIBLE_PROVIDER.into(),
            base_url: Some("http://127.0.0.1:9000/v1".into()),
            auth_mode: ApiAuthMode::None,
            enabled_capabilities: vec![
                CAPABILITY_TEXT_GENERATION.into(),
                CAPABILITY_TEXT_TRANSLATION.into(),
                CAPABILITY_IMAGE_UNDERSTANDING.into(),
            ],
            ..Default::default()
        };
        config.asr.api_profiles = vec![
            profile.clone(),
            ApiProfile {
                id: "other".into(),
                name: "Other".into(),
                ..profile
            },
        ];
        config.model_defaults.text = crate::config::ModelBinding {
            backend: crate::config::TranslationBackend::Api,
            profile_id: Some("shared".into()),
            model: "text-model".into(),
        };
        config.model_defaults.translation = crate::config::ModelBinding {
            backend: crate::config::TranslationBackend::Api,
            profile_id: Some("shared".into()),
            model: "translation-model".into(),
        };
        config.model_defaults.vision = crate::config::ModelBinding {
            backend: crate::config::TranslationBackend::Api,
            profile_id: Some("shared".into()),
            model: "vision-model".into(),
        };
        config.translation.mode = "manual".into();
        config.ocr.enabled = true;
        config.conversation_titles.auto_generate = true;
        let custom = &mut config.translation.microphone_targets[0];
        custom.use_default_model = false;
        custom.profile_id = Some("other".into());
        custom.model = "custom-model".into();
        config.resolve_model_assignments();
        let current = config.clone();
        config.asr.api_profiles[0].enabled_capabilities =
            vec![CAPABILITY_IMAGE_UNDERSTANDING.into()];
        let changed = config.asr.api_profiles[0].clone();
        apply_profile_compatibility_fallbacks(&mut config, &changed);
        assert_eq!(config.translation.mode, "disabled");
        assert!(!config.ocr.enabled && !config.conversation_titles.auto_generate);
        assert_eq!(config.learning_ai.profile_id.as_deref(), Some("shared"));
        assert_eq!(
            config.translation.microphone_targets[0],
            current.translation.microphone_targets[0]
        );
        config.validate_settings().unwrap();
        let effects = profile_side_effects(&current, &config, "shared");
        for kind in [
            "model_default_text",
            "learning_ai",
            "translation",
            "ocr_translation",
            "conversation_titles",
        ] {
            assert!(effects.iter().any(|usage| usage["kind"] == kind), "{kind}");
        }
        assert!(
            profile_usages(&config, "shared")
                .iter()
                .any(|usage| usage["kind"] == "model_default_vision")
        );
        clear_model_bindings(&mut config, "shared");
        disable_translation_profile(&mut config, "shared");
        disable_vision_profile(&mut config, "shared");
        disable_title_profile(&mut config, "shared");
        config
            .asr
            .api_profiles
            .retain(|profile| profile.id != "shared");
        config.resolve_model_assignments();
        assert!(profile_usages(&config, "shared").is_empty());
        assert!(config.learning_ai.use_default_model && config.learning_ai.profile_id.is_none());
        assert_eq!(config.translation.microphone_targets[0].profile_id, None);
        assert!(config.translation.microphone_targets[0].use_default_model);
        config.validate_settings().unwrap();
    }

    #[test]
    fn profile_validation_errors_identify_the_rejected_field() {
        let base = ApiProfile {
            provider: OPENAI_COMPATIBLE_PROVIDER.into(),
            base_url: Some("https://example.com/v1".into()),
            enabled_capabilities: vec![CAPABILITY_TEXT_GENERATION.into()],
            ..Default::default()
        };
        for (field, mut profile) in [
            (
                "base_url",
                ApiProfile {
                    base_url: Some("ftp://example.com".into()),
                    ..base.clone()
                },
            ),
            (
                "timeout_ms",
                ApiProfile {
                    timeout_ms: 1,
                    ..base.clone()
                },
            ),
            (
                "enabled_capabilities",
                ApiProfile {
                    enabled_capabilities: Vec::new(),
                    ..base.clone()
                },
            ),
            (
                "headers",
                ApiProfile {
                    headers: vec![HttpHeaderConfig {
                        name: "Authorization".into(),
                        value: "secret".into(),
                    }],
                    ..base.clone()
                },
            ),
        ] {
            let error = normalize_profile_fields(&mut profile).unwrap_err();
            let (status, Json(body)) = profile_validation_error(error);
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
            assert_eq!(body["code"], "profile.invalid");
            assert_eq!(body["field"], field);
        }
    }

    #[test]
    fn profile_update_distinguishes_omitted_fields_from_explicit_nulls() {
        let omitted: UpdateProfileInput = serde_json::from_value(json!({})).unwrap();
        assert!(omitted.name.is_none());
        assert!(omitted.region.is_none());
        assert!(omitted.base_url.is_none());
        let cleared: UpdateProfileInput = serde_json::from_value(json!({
            "region": null, "workspace_id": null, "base_url": null
        }))
        .unwrap();
        assert_eq!(cleared.region, Some(None));
        assert_eq!(cleared.workspace_id, Some(None));
        assert_eq!(cleared.base_url, Some(None));
    }

    #[test]
    fn provider_and_profile_responses_omit_legacy_preset_fields() {
        let provider = providers::definition(OPENAI_COMPATIBLE_PROVIDER).unwrap();
        let provider_json = provider_value(provider);
        assert!(provider_json.get("presets").is_none());

        let config = crate::config::AppConfig::default();
        let profile = ApiProfile {
            id: "custom".into(),
            name: "Custom".into(),
            provider: OPENAI_COMPATIBLE_PROVIDER.into(),
            base_url: Some("https://example.com/v1".into()),
            enabled_capabilities: vec![CAPABILITY_TEXT_GENERATION.into()],
            ..Default::default()
        };
        let profile_json = catalog::unavailable_profile_value(&profile, &config);
        assert!(profile_json.get("preset_id").is_none());
    }

    #[test]
    fn profile_usages_cover_features_cleared_by_capability_changes() {
        let mut config = crate::config::AppConfig::default();
        config.translation.microphone_targets[0].use_default_model = false;
        config.ocr.targets[0].use_default_model = false;
        config.vision.use_default_model = false;
        config.conversation_titles.use_default_model = false;
        config.asr.active_profile_id = Some("shared".into());
        config.translation.microphone_targets[0].profile_id = Some("shared".into());
        config.ocr.targets[0].profile_id = Some("shared".into());
        config.vision.profile_id = Some("shared".into());
        config.conversation_titles.profile_id = Some("shared".into());
        config.language_presets.push(crate::config::LanguagePreset {
            id: "meeting".into(),
            name: "Meeting".into(),
            speaker_recognition_languages: Vec::new(),
            microphone_recognition_languages: Vec::new(),
            translation_mode: "manual".into(),
            speaker_targets: config.translation.microphone_targets.clone(),
            microphone_targets: Vec::new(),
            osc_translation_strategy: "preferred_only".into(),
        });
        let usages = profile_usages(&config, "shared");
        assert_eq!(
            usages
                .iter()
                .map(|usage| usage["kind"].as_str().unwrap())
                .collect::<Vec<_>>(),
            [
                "transcription",
                "translation",
                "ocr_translation",
                "language_preset",
                "vision",
                "conversation_titles"
            ]
        );
        assert_eq!(usages[1]["scope"], "microphone");
        assert_eq!(usages[1]["index"], 0);
        assert_eq!(usages[1]["target_language"], "en");
        assert_eq!(usages[3]["scope"], "speaker");
        assert_eq!(usages[3]["preset_id"], "meeting");
        assert_eq!(usages[3]["preset_name"], "Meeting");
        let profile = ApiProfile {
            id: "shared".into(),
            provider: OPENAI_PROVIDER.into(),
            enabled_capabilities: vec![CAPABILITY_TEXT_GENERATION.into()],
            ..Default::default()
        };
        apply_profile_compatibility_fallbacks(&mut config, &profile);
        assert_eq!(
            profile_usages(&config, "shared"),
            vec![json!({
                "kind": "conversation_titles", "capability": CAPABILITY_TEXT_GENERATION
            })]
        );
    }

    #[test]
    fn credential_reconfirmation_tracks_origin_changes_but_allows_path_changes() {
        let mut profile = ApiProfile {
            base_url: Some("https://example.com/v1".into()),
            ..Default::default()
        };
        let original = profile.clone();
        profile.base_url = Some("https://example.com/v2".into());
        assert!(!connection_origin_changed(&original, &profile));
        for url in [
            "https://other.example/v1",
            "https://example.com:8443/v1",
            "http://example.com/v1",
        ] {
            profile.base_url = Some(url.into());
            assert!(connection_origin_changed(&original, &profile));
        }
    }

    #[test]
    fn credential_reconfirmation_survives_a_no_auth_origin_change() {
        let requiring_auth = ApiProfile {
            base_url: Some("https://first.example/v1".into()),
            auth_mode: ApiAuthMode::Bearer,
            ..Default::default()
        };
        let no_auth = ApiProfile {
            base_url: Some("https://second.example/v1".into()),
            auth_mode: ApiAuthMode::None,
            ..requiring_auth.clone()
        };
        let restored_auth = ApiProfile {
            auth_mode: ApiAuthMode::Bearer,
            ..no_auth.clone()
        };

        assert!(credential_reconfirmation_required(
            &no_auth,
            &restored_auth,
            false,
            true
        ));
        assert!(!credential_reconfirmation_required(
            &no_auth,
            &restored_auth,
            true,
            true
        ));
    }

    #[test]
    fn unavailable_profiles_keep_identity_and_usage_information() {
        let profile = ApiProfile {
            id: "removed".into(),
            name: "Removed".into(),
            provider: "removed-provider".into(),
            ..Default::default()
        };
        let mut config = crate::config::AppConfig::default();
        config.vision.profile_id = Some(profile.id.clone());
        config.vision.use_default_model = false;
        let value = unavailable_profile_value(&profile, &config);
        assert_eq!(value["id"], "removed");
        assert_eq!(value["status"], "unsupported");
        assert_eq!(value["usages"][0]["kind"], "vision");
        assert_eq!(value["credential"]["configured"], false);
    }

    #[test]
    fn losing_ocr_translation_profile_disables_ocr_without_changing_voice_translation() {
        let mut config = crate::config::AppConfig::default();
        config.ocr.enabled = true;
        config.ocr.targets[0].profile_id = Some("removed".into());
        assert!(uses_translation_profile(&config, "removed"));
        disable_translation_profile(&mut config, "removed");
        assert!(!config.ocr.enabled);
        assert_eq!(config.ocr.targets[0].profile_id, None);
        assert_eq!(
            config.translation,
            crate::config::AppConfig::default().translation
        );
    }

    #[test]
    fn fixed_provider_ignores_client_base_url_and_uses_provider_name() {
        let mut profile = ApiProfile {
            name: "  ".into(),
            provider: OPENAI_PROVIDER.into(),
            base_url: Some("https://example.invalid/v1".into()),
            enabled_capabilities: vec![CAPABILITY_TEXT_GENERATION.into()],
            ..ApiProfile::default()
        };

        normalize_profile_fields(&mut profile).unwrap();

        assert_eq!(profile.name, "OpenAI");
        assert_eq!(profile.base_url, None);
    }

    #[test]
    fn editable_provider_keeps_custom_connection_metadata() {
        let mut profile = ApiProfile {
            name: "Custom".into(),
            provider: OPENAI_COMPATIBLE_PROVIDER.into(),
            base_url: Some("  http://127.0.0.1:9000/v1  ".into()),
            enabled_capabilities: vec![CAPABILITY_TEXT_GENERATION.into()],
            auth_mode: ApiAuthMode::None,
            is_local: true,
            headers: vec![HttpHeaderConfig {
                name: "  x-client  ".into(),
                value: "vrcs".into(),
            }],
            ..ApiProfile::default()
        };

        normalize_profile_fields(&mut profile).unwrap();

        assert_eq!(
            profile.base_url.as_deref(),
            Some("http://127.0.0.1:9000/v1")
        );
        assert_eq!(profile.auth_mode, ApiAuthMode::None);
        assert!(profile.is_local);
        assert_eq!(profile.headers[0].name, "x-client");
    }

    #[test]
    fn losing_active_capabilities_falls_back_to_local_services() {
        let mut config = crate::config::AppConfig::default();
        config.translation.speaker_targets[0].use_default_model = false;
        config.translation.microphone_targets[0].use_default_model = false;
        config.translation.speaker_targets[0].model = "gpt-5-mini".into();
        config.translation.microphone_targets[0].model = "gpt-5-mini".into();
        config.asr.backend = SERVICE_GROQ_TRANSCRIPTION.into();
        config.asr.active_profile_id = Some("groq".into());
        config.translation.mode = "automatic".into();
        config.translation.speaker_targets[0].profile_id = Some("groq".into());
        config.translation.microphone_targets[0].profile_id = Some("groq".into());
        let profile = ApiProfile {
            id: "groq".into(),
            name: "Groq".into(),
            provider: GROQ_PROVIDER.into(),
            enabled_capabilities: vec![CAPABILITY_TEXT_GENERATION.into()],
            ..ApiProfile::default()
        };

        apply_profile_compatibility_fallbacks(&mut config, &profile);

        assert_eq!(config.asr.backend, crate::config::QWEN_MANAGED_BACKEND);
        assert_eq!(config.asr.active_profile_id, None);
        assert_eq!(config.translation.mode, "disabled");
        assert_eq!(config.translation.speaker_targets[0].profile_id, None);
        assert_eq!(config.translation.microphone_targets[0].profile_id, None);
    }

    #[test]
    fn losing_or_deleting_image_profile_disables_only_its_visual_questions() {
        let mut config = crate::config::AppConfig::default();
        config.vision.use_default_model = false;
        config.vision.enabled = true;
        config.vision.profile_id = Some("image".into());
        config.vision.model = "image-model".into();
        let profile = ApiProfile {
            id: "image".into(),
            provider: providers::OPENAI_COMPATIBLE_PROVIDER.into(),
            enabled_capabilities: vec![CAPABILITY_TEXT_GENERATION.into()],
            ..Default::default()
        };
        let ocr = config.ocr.clone();
        apply_profile_compatibility_fallbacks(&mut config, &profile);
        assert!(!config.vision.enabled);
        assert!(config.vision.profile_id.is_none());
        assert_eq!(config.vision.model, "image-model");
        assert_eq!(config.ocr, ocr);
        config.vision.profile_id = Some("image".into());
        disable_vision_profile(&mut config, "unrelated");
        assert!(config.vision.profile_id.is_some());
        disable_vision_profile(&mut config, "image");
        assert!(config.vision.profile_id.is_none());
    }

    #[test]
    fn losing_or_deleting_text_profile_disables_conversation_titles() {
        let mut config = crate::config::AppConfig::default();
        config.conversation_titles.use_default_model = false;
        config.conversation_titles.auto_generate = true;
        config.conversation_titles.profile_id = Some("text".into());
        config.conversation_titles.model = "title-model".into();
        let profile = ApiProfile {
            id: "text".into(),
            provider: providers::OPENAI_COMPATIBLE_PROVIDER.into(),
            enabled_capabilities: vec![CAPABILITY_IMAGE_UNDERSTANDING.into()],
            ..Default::default()
        };
        apply_profile_compatibility_fallbacks(&mut config, &profile);
        assert!(!config.conversation_titles.auto_generate);
        assert!(config.conversation_titles.profile_id.is_none());
        assert_eq!(config.conversation_titles.model, "title-model");
        config.conversation_titles.profile_id = Some("text".into());
        disable_title_profile(&mut config, "unrelated");
        assert!(config.conversation_titles.profile_id.is_some());
        disable_title_profile(&mut config, "text");
        assert!(config.conversation_titles.profile_id.is_none());
    }

    #[test]
    fn provider_catalog_uses_desktop_connection_and_service_shape() {
        let value = provider_value(providers::definition(GROQ_PROVIDER).unwrap());

        assert_eq!(value["connection"]["base_url"]["mode"], "fixed");
        assert_eq!(value["services"][1]["id"], SERVICE_GROQ_TRANSCRIPTION);
        assert_eq!(value["services"][1]["model_listing"], false);
        assert!(value["services"][1]["adapter"].is_string());

        let custom = provider_value(providers::definition(OPENAI_COMPATIBLE_PROVIDER).unwrap());
        assert_eq!(custom["connection"]["base_url"]["mode"], "editable");
        assert_eq!(
            custom["services"][1]["id"],
            providers::SERVICE_OPENAI_COMPATIBLE_TRANSCRIPTION
        );
        assert_eq!(custom["services"][1]["model_listing"], true);
        assert_eq!(custom["services"][1]["supports_context"], true);
    }

    #[test]
    fn qwen_ai_catalog_and_readiness_do_not_require_model_studio_metadata() {
        let value = provider_value(providers::definition(providers::QWEN_AI_PROVIDER).unwrap());
        assert_eq!(value["display_name"], "千问AI平台");
        assert_eq!(value["connection"]["fields"], json!([]));
        assert_eq!(
            value["connection"]["base_url"]["default"],
            "https://maas.qianwenaiapi.com/compatible-mode/v1"
        );
        assert!(
            value["services"]
                .as_array()
                .unwrap()
                .iter()
                .any(|s| s["id"] == "qwen_live_translate")
        );
        let profile = ApiProfile {
            provider: providers::QWEN_AI_PROVIDER.into(),
            ..Default::default()
        };
        assert!(ensure_asr_profile_ready(&profile).is_ok());
    }

    #[test]
    fn qwen_cloud_catalog_and_normalization_preserve_the_selected_region() {
        let value = provider_value(providers::definition("qwen_cloud").unwrap());
        let fields = value["connection"]["fields"].as_array().unwrap();
        assert_eq!(fields.len(), 1);
        assert_eq!(fields[0]["id"], "region");
        assert_eq!(fields[0]["default"], "ap-southeast-1");
        let regions = fields[0]["options"].as_array().unwrap();
        assert_eq!(regions.len(), 6);
        for region in regions {
            let mut profile = ApiProfile {
                provider: "qwen_cloud".into(),
                region: Some(format!(" {} ", region["value"].as_str().unwrap())),
                enabled_capabilities: vec![CAPABILITY_SPEECH_TO_TEXT.into()],
                ..Default::default()
            };
            normalize_profile_fields(&mut profile).unwrap();
            assert_eq!(profile.region.as_deref(), region["value"].as_str());
            assert!(profile.workspace_id.is_none());
            assert!(ensure_asr_profile_ready(&profile).is_ok());
        }
    }

    #[test]
    fn alibaba_asr_requires_a_workspace() {
        let profile = ApiProfile {
            id: "alibaba".into(),
            name: "Alibaba".into(),
            provider: ALIBABA_PROVIDER.into(),
            region: Some("china_beijing".into()),
            workspace_id: None,
            enabled_capabilities: vec![CAPABILITY_SPEECH_TO_TEXT.into()],
            ..ApiProfile::default()
        };

        let (_, body) = ensure_asr_profile_ready(&profile).unwrap_err();
        assert_eq!(body["code"], "asr.alibaba_workspace_missing");

        let ready = ApiProfile {
            workspace_id: Some("workspace-one".into()),
            ..profile
        };
        assert!(ensure_asr_profile_ready(&ready).is_ok());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn profile_list_skips_keyring_probes_for_no_auth_and_managed_profiles() {
        let mut config = crate::config::AppConfig::default();
        config.asr.api_profiles = vec![ApiProfile {
            id: "local-no-auth".into(),
            name: "Local No Auth".into(),
            provider: OPENAI_COMPATIBLE_PROVIDER.into(),
            base_url: Some("http://127.0.0.1:8000/v1".into()),
            auth_mode: ApiAuthMode::None,
            is_local: true,
            enabled_capabilities: vec![CAPABILITY_TEXT_GENERATION.into()],
            ..Default::default()
        }];
        config.resolve_model_assignments();

        let called = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let called_ref = called.clone();
        let profiles = profile_list_values_with(&config, true, move |_requests| {
            called_ref.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            async { Ok(Vec::new()) }
        })
        .await;

        assert_eq!(called.load(std::sync::atomic::Ordering::SeqCst), 0);
        assert_eq!(profiles.len(), 3);
        let expected_credential = json!({
            "configured": false,
            "stored_configured": false,
            "environment_override": false,
            "source": null,
            "storage_available": true,
            "reason_code": null,
        });
        for profile in &profiles {
            assert_eq!(profile["status"], "ready");
            assert_eq!(profile["credential"], expected_credential);
        }
        assert_eq!(profiles[0]["id"], "local-no-auth");
        assert_eq!(
            profiles[1]["id"],
            providers::MANAGED_INDEX_TRANSLATE_PROFILE_ID
        );
        assert_eq!(profiles[1]["managed"], true);
        assert_eq!(profiles[2]["id"], providers::MANAGED_LLAMA_PROFILE_ID);
        assert_eq!(profiles[2]["managed"], true);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn profile_list_batches_bearer_profiles_and_degrades_individual_errors() {
        let mut config = crate::config::AppConfig::default();
        config.asr.api_profiles = vec![
            ApiProfile {
                id: "openai-ok".into(),
                name: "OpenAI".into(),
                provider: OPENAI_PROVIDER.into(),
                auth_mode: ApiAuthMode::Bearer,
                enabled_capabilities: vec![CAPABILITY_TEXT_GENERATION.into()],
                ..Default::default()
            },
            ApiProfile {
                id: "no-auth".into(),
                name: "Local".into(),
                provider: OPENAI_COMPATIBLE_PROVIDER.into(),
                base_url: Some("http://127.0.0.1:8000/v1".into()),
                auth_mode: ApiAuthMode::None,
                is_local: true,
                enabled_capabilities: vec![CAPABILITY_TEXT_GENERATION.into()],
                ..Default::default()
            },
            ApiProfile {
                id: "removed-bearer".into(),
                name: "Removed".into(),
                provider: "removed-provider".into(),
                auth_mode: ApiAuthMode::Bearer,
                ..Default::default()
            },
            ApiProfile {
                id: "groq-locked".into(),
                name: "Groq".into(),
                provider: GROQ_PROVIDER.into(),
                auth_mode: ApiAuthMode::Bearer,
                enabled_capabilities: vec![CAPABILITY_TEXT_GENERATION.into()],
                ..Default::default()
            },
        ];
        config.resolve_model_assignments();

        let batch_calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen_requests = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let batch_calls_ref = batch_calls.clone();
        let seen_requests_ref = seen_requests.clone();

        let profiles = profile_list_values_with(&config, false, move |requests| {
            batch_calls_ref.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            *seen_requests_ref.lock().unwrap() = requests;
            async {
                Ok(vec![
                    Ok(credentials::CredentialStatus {
                        configured: true,
                        stored_configured: false,
                        environment_override: true,
                        source: Some("environment"),
                        storage_available: true,
                        reason_code: Some("credentials.not_set"),
                    }),
                    Err("Unsupported API provider: removed-provider".into()),
                    Ok(credentials::CredentialStatus {
                        configured: false,
                        stored_configured: false,
                        environment_override: false,
                        source: None,
                        storage_available: false,
                        reason_code: Some("credentials.locked"),
                    }),
                ])
            }
        })
        .await;

        assert_eq!(batch_calls.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(
            *seen_requests.lock().unwrap(),
            vec![
                ("openai-ok".to_owned(), OPENAI_PROVIDER.to_owned()),
                ("removed-bearer".to_owned(), "removed-provider".to_owned()),
                ("groq-locked".to_owned(), GROQ_PROVIDER.to_owned()),
            ]
        );
        assert_eq!(profiles.len(), 5);
        assert_eq!(profiles[0]["id"], "openai-ok");
        assert_eq!(profiles[0]["status"], "ready");
        assert_eq!(profiles[0]["credential"]["source"], "environment");
        assert_eq!(profiles[1]["id"], "no-auth");
        assert_eq!(profiles[1]["status"], "ready");
        assert_eq!(profiles[1]["credential"]["storage_available"], true);
        assert_eq!(profiles[1]["credential"]["reason_code"], Value::Null);
        assert_eq!(profiles[2]["id"], "removed-bearer");
        assert_eq!(profiles[2]["status"], "unsupported");
        assert_eq!(profiles[3]["id"], "groq-locked");
        assert_eq!(profiles[3]["status"], "ready");
        assert_eq!(profiles[3]["credential"]["storage_available"], false);
        assert_eq!(
            profiles[3]["credential"]["reason_code"],
            "credentials.locked"
        );
        assert_eq!(
            profiles[4]["id"],
            providers::MANAGED_INDEX_TRANSLATE_PROFILE_ID
        );
        assert_eq!(profiles[4]["managed"], true);
    }
}
