use std::convert::Infallible;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::sse::{Event, KeepAlive, Sse};
use futures_util::Stream;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::anki as anki_service;
use crate::error::AppError;
use crate::learning::{
    AnalysisStreamEvent, AnalyzeLearningItemRequest, CreateLearningDraftRequest,
    CreateLearningItem, ExportLearningItemRequest, FillBlankGenerateRequest,
    FillBlankPrepareRequest, LearningError, LearningItem, LearningItemSummary, LearningKind,
    LearningStatus, PatchLearningItem, SelectionQueryRequest, generate_draft_for_request,
};

use super::{ApiResult, ServiceContext, api_error, api_error_with_params, db_call};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LearningListQuery {
    #[serde(default)]
    limit: Option<u32>,
    #[serde(default)]
    before_id: Option<i64>,
    #[serde(default)]
    status: Option<LearningStatus>,
    #[serde(default)]
    kind: Option<LearningKind>,
    #[serde(default)]
    q: Option<String>,
}

pub(super) async fn learning_items(
    State(state): State<ServiceContext>,
    Query(query): Query<LearningListQuery>,
) -> ApiResult<Json<Vec<LearningItemSummary>>> {
    let limit = query.limit.unwrap_or(100);
    if !(1..=500).contains(&limit) {
        return Err(api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "learning.invalid_limit",
            "limit must be between 1 and 500",
        ));
    }
    if query.before_id.is_some_and(|id| id <= 0) {
        return Err(api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "learning.invalid_before_id",
            "before_id must be a positive integer",
        ));
    }
    let search = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    if search
        .as_deref()
        .is_some_and(|value| value.chars().count() > 200)
    {
        return Err(learning_validation_error(
            "q cannot exceed 200 characters".into(),
        ));
    }
    let items = learning_db_read_call(&state, move |db| {
        db.learning_item_summaries_filtered(
            limit,
            query.before_id,
            query.status,
            query.kind,
            search.as_deref(),
        )
    })
    .await
    .map_err(learning_db_error)?;
    Ok(Json(items))
}

pub(super) async fn learning_item_get(
    State(state): State<ServiceContext>,
    Path(id): Path<i64>,
) -> ApiResult<Json<LearningItem>> {
    validate_id(id)?;
    let item = load_item(&state, id).await?;
    Ok(Json(item))
}

pub(super) async fn learning_capture_keys(
    State(state): State<ServiceContext>,
) -> ApiResult<Json<Value>> {
    let keys = learning_db_read_call(&state, |db| db.learning_capture_keys())
        .await
        .map_err(learning_db_error)?;
    Ok(Json(json!({ "keys": keys })))
}

pub(super) async fn learning_item_create(
    State(state): State<ServiceContext>,
    Json(input): Json<CreateLearningItem>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let item = learning_db_call(&state, move |db| db.create_learning_item(input))
        .await
        .map_err(learning_db_error)?;
    Ok((StatusCode::CREATED, Json(json!(item))))
}

pub(super) async fn learning_item_patch(
    State(state): State<ServiceContext>,
    Path(id): Path<i64>,
    Json(patch): Json<PatchLearningItem>,
) -> ApiResult<Json<Value>> {
    validate_id(id)?;
    let item = learning_db_call(&state, move |db| db.patch_learning_item(id, patch))
        .await
        .map_err(learning_db_error)?
        .ok_or_else(|| learning_not_found(id))?;
    Ok(Json(json!(item)))
}

pub(super) async fn learning_item_archive(
    State(state): State<ServiceContext>,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    validate_id(id)?;
    let item = learning_db_call(&state, move |db| db.archive_learning_item(id))
        .await
        .map_err(learning_db_error)?
        .ok_or_else(|| learning_not_found(id))?;
    Ok(Json(json!(item)))
}

pub(super) async fn learning_item_restore(
    State(state): State<ServiceContext>,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    validate_id(id)?;
    let item = learning_db_call(&state, move |db| db.restore_learning_item(id))
        .await
        .map_err(learning_db_error)?
        .ok_or_else(|| learning_not_found(id))?;
    Ok(Json(json!(item)))
}

pub(super) async fn learning_item_delete(
    State(state): State<ServiceContext>,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    validate_id(id)?;
    let deleted = learning_db_call(&state, move |db| db.delete_learning_item(id))
        .await
        .map_err(learning_db_error)?;
    if !deleted {
        return Err(learning_not_found(id));
    }
    Ok(Json(json!({ "deleted": true })))
}

pub(super) async fn learning_item_analyze(
    State(state): State<ServiceContext>,
    Path(id): Path<i64>,
    Json(mut request): Json<AnalyzeLearningItemRequest>,
) -> ApiResult<Json<Value>> {
    validate_id(id)?;
    let (profiles, learning) = learning_ai_config(&state)?;
    request.profile_id = learning.profile_id.unwrap_or_default();
    request.model = learning.model;
    request.thinking_enabled = learning.thinking_enabled;
    request.reasoning_control = learning.reasoning_control;
    request.validate().map_err(learning_validation_error)?;
    let item = load_editable_item(&state, id).await?;
    let analysis = state
        .content
        .learning_service
        .analyze(&item, &profiles, &request)
        .await
        .map_err(learning_service_error)?;
    let saved = learning_db_call(&state, move |db| db.save_learning_analysis(&item, analysis))
        .await
        .map_err(learning_db_error)?
        .ok_or_else(|| learning_not_found(id))?;
    Ok(Json(json!(saved)))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TranslateLearningItemRequest {
    target_language: String,
    #[serde(default)]
    speaking_language: Option<String>,
}

async fn resolve_ready_learning_translation_target(
    state: &ServiceContext,
    config: &crate::config::AppConfig,
    target_language: &str,
) -> Option<crate::config::TranslationTargetConfig> {
    use crate::config::{TranslationBackend, TranslationTargetConfig};
    use crate::credentials;
    use crate::providers;

    let selection = &config.translation.model_selection;
    let candidate = if selection.backend == TranslationBackend::PlamoLocal
        || selection
            .profile_id
            .as_deref()
            .is_some_and(|id| !id.is_empty())
    {
        TranslationTargetConfig {
            target_language: target_language.to_owned(),
            use_default_model: selection.use_default_model,
            backend: selection.backend,
            profile_id: selection.profile_id.clone(),
            model: selection.model.clone(),
            model_by_profile: Default::default(),
            thinking_enabled: false,
            reasoning_control: None,
        }
    } else {
        let fallback = config
            .translation
            .speaker_targets
            .iter()
            .chain(&config.translation.microphone_targets)
            .find(|target| {
                target.backend == TranslationBackend::PlamoLocal
                    || target
                        .profile_id
                        .as_deref()
                        .is_some_and(|id| !id.is_empty())
            })?;
        let mut target = fallback.clone();
        target.target_language = target_language.to_owned();
        target
    };

    match candidate.backend {
        TranslationBackend::PlamoLocal => {
            if crate::translation::plamo_supports_language(target_language)
                && state
                    .content
                    .translation_service
                    .has_verified_local_model()
                    .await
            {
                Some(candidate)
            } else {
                None
            }
        }
        TranslationBackend::Api => {
            let profile_id = candidate.profile_id.as_deref()?;
            let profile = providers::find_profile(&config.asr.api_profiles, profile_id)?;
            if !providers::supports_translation(profile.as_ref())
                || !providers::supports_translation_language(profile.as_ref(), target_language)
                || (providers::supports_llm_models(profile.as_ref())
                    && candidate.model.trim().is_empty())
            {
                return None;
            }
            if profile.requires_api_key()
                && credentials::read_credential_async(&profile.id, &profile.provider)
                    .await
                    .ok()
                    .flatten()
                    .is_none()
            {
                return None;
            }
            Some(candidate)
        }
    }
}

pub(super) async fn learning_item_translate(
    State(state): State<ServiceContext>,
    Path(id): Path<i64>,
    Json(request): Json<TranslateLearningItemRequest>,
) -> ApiResult<Json<Value>> {
    validate_id(id)?;
    let target_language = request.target_language.trim().to_owned();
    if !crate::providers::is_valid_translation_language(&target_language) {
        return Err(learning_validation_error(format!(
            "Invalid translation target language: {target_language}"
        )));
    }
    let item = load_editable_item(&state, id).await?;
    if item.working_text.trim().is_empty() {
        return Err(learning_validation_error(
            "Learning text cannot be empty".into(),
        ));
    }
    let global = state.config.config.read().expect("config lock").clone();
    let config = state
        .config
        .language_session
        .read()
        .expect("language session lock")
        .apply_to(&global);
    let translated_text = if let Some(target_cfg) =
        resolve_ready_learning_translation_target(&state, &config, &target_language).await
    {
        state
            .content
            .translation_service
            .translate_forced(
                &target_cfg,
                &config.translation.prompt,
                &config.asr.api_profiles,
                &item.working_text,
                None,
                &[],
            )
            .await
            .map_err(super::translation::translation_error)?
            .text
    } else {
        let (profiles, learning) = learning_ai_config(&state).map_err(|_| {
            api_error(
                StatusCode::UNPROCESSABLE_ENTITY,
                "learning.not_configured",
                "No translation or learning AI service is configured",
            )
        })?;
        let profile_id = learning.profile_id.as_deref().unwrap_or_default();
        state
            .content
            .learning_service
            .translate_text(
                &profiles,
                profile_id,
                &learning.model,
                &item.working_text,
                request.speaking_language.as_deref(),
                &target_language,
            )
            .await
            .map_err(learning_service_error)?
    };
    let saved = learning_db_call(&state, move |db| {
        db.save_learning_translation(&item, translated_text, target_language)
    })
    .await
    .map_err(learning_db_error)?
    .ok_or_else(|| learning_not_found(id))?;
    Ok(Json(json!(saved)))
}

pub(super) async fn selection_query(
    State(state): State<ServiceContext>,
    Json(mut request): Json<SelectionQueryRequest>,
) -> ApiResult<Json<Value>> {
    let (profiles, learning) = learning_ai_config(&state)?;
    request.profile_id = learning.profile_id.unwrap_or_default();
    request.model = learning.model;
    request.thinking_enabled = learning.thinking_enabled;
    request.reasoning_control = learning.reasoning_control;
    request.validate().map_err(learning_validation_error)?;
    let response = state
        .content
        .learning_service
        .ask_selection(&profiles, &request)
        .await
        .map_err(learning_service_error)?;
    Ok(Json(json!(response)))
}

struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

struct SseTaskStream {
    rx: mpsc::Receiver<Result<Event, Infallible>>,
    _task: AbortOnDrop,
}

impl Stream for SseTaskStream {
    type Item = Result<Event, Infallible>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.rx.poll_recv(cx)
    }
}

fn sse_event(name: &str, value: &impl serde::Serialize) -> Result<Event, Infallible> {
    let data = serde_json::to_string(value).unwrap_or_else(|_| "{}".to_owned());
    Ok(Event::default().event(name).data(data))
}

fn sse_learning_error(error: &LearningError) -> Result<Event, Infallible> {
    sse_event(
        "error",
        &json!({
            "code": error.code,
            "message": error.detail,
            "params": { "retryable": error.retryable },
        }),
    )
}

fn sse_response(
    rx: mpsc::Receiver<Result<Event, Infallible>>,
    handle: tokio::task::JoinHandle<()>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    Sse::new(SseTaskStream {
        rx,
        _task: AbortOnDrop(handle),
    })
    .keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
}

pub(super) async fn learning_item_analysis_stream(
    State(state): State<ServiceContext>,
    Path(id): Path<i64>,
    Json(mut request): Json<AnalyzeLearningItemRequest>,
) -> ApiResult<Sse<impl Stream<Item = Result<Event, Infallible>>>> {
    validate_id(id)?;
    let (profiles, learning) = learning_ai_config(&state)?;
    request.profile_id = learning.profile_id.unwrap_or_default();
    request.model = learning.model;
    request.thinking_enabled = learning.thinking_enabled;
    request.reasoning_control = learning.reasoning_control;
    request.validate().map_err(learning_validation_error)?;
    let item = load_editable_item(&state, id).await?;

    let (tx, rx) = mpsc::channel(32);
    let task_tx = tx.clone();
    let handle = tokio::spawn(async move {
        let on_event: Arc<dyn Fn(AnalysisStreamEvent) + Send + Sync> = Arc::new(move |event| {
            let sse = match event {
                AnalysisStreamEvent::Stage(stage) => sse_event("stage", &json!({ "stage": stage })),
                AnalysisStreamEvent::Partial(partial) => sse_event("partial", &partial),
            };
            let _ = task_tx.try_send(sse);
        });
        let result = state
            .content
            .learning_service
            .analyze_streaming(&item, &profiles, &request, Some(on_event))
            .await;
        let final_event = match result {
            Ok(analysis) => {
                match learning_db_call(&state, move |db| db.save_learning_analysis(&item, analysis))
                    .await
                {
                    Ok(Some(saved)) => sse_event("done", &saved),
                    Ok(None) => sse_event(
                        "error",
                        &json!({
                            "code": "learning.not_found",
                            "message": "Learning item does not exist",
                            "params": { "id": id },
                        }),
                    ),
                    Err(error) => sse_event(
                        "error",
                        &json!({
                            "code": "learning.storage_failed",
                            "message": error.to_string(),
                            "params": { "retryable": false },
                        }),
                    ),
                }
            }
            Err(error) => sse_learning_error(&error),
        };
        let _ = tx.send(final_event).await;
    });

    Ok(sse_response(rx, handle))
}

pub(super) async fn selection_query_stream(
    State(state): State<ServiceContext>,
    Json(mut request): Json<SelectionQueryRequest>,
) -> ApiResult<Sse<impl Stream<Item = Result<Event, Infallible>>>> {
    let (profiles, learning) = learning_ai_config(&state)?;
    request.profile_id = learning.profile_id.unwrap_or_default();
    request.model = learning.model;
    request.thinking_enabled = learning.thinking_enabled;
    request.reasoning_control = learning.reasoning_control;
    request.validate().map_err(learning_validation_error)?;

    let (tx, rx) = mpsc::channel(64);
    let delta_tx = tx.clone();
    let handle = tokio::spawn(async move {
        let sent = Arc::new(Mutex::new(String::new()));
        let sent_ref = sent.clone();
        let on_progress = move |text: &str| {
            let mut prev = sent_ref.lock().expect("selection delta lock");
            let delta = text.strip_prefix(prev.as_str()).unwrap_or(text);
            if delta.is_empty() {
                return;
            }
            let payload = sse_event("delta", &json!({ "text": delta }));
            if delta_tx.try_send(payload).is_ok() {
                *prev = text.to_owned();
            }
        };
        let final_event = match state
            .content
            .learning_service
            .ask_selection_streaming(&profiles, &request, Some(&on_progress))
            .await
        {
            Ok(response) => sse_event("done", &response),
            Err(error) => sse_learning_error(&error),
        };
        let _ = tx.send(final_event).await;
    });

    Ok(sse_response(rx, handle))
}

const MIN_LEARNING_TIMEOUT_MS: u64 = 90_000;

fn apply_learning_timeout_floor(
    mut profiles: Vec<crate::config::ApiProfile>,
) -> Vec<crate::config::ApiProfile> {
    for profile in &mut profiles {
        profile.timeout_ms = profile.timeout_ms.max(MIN_LEARNING_TIMEOUT_MS);
    }
    profiles
}

fn learning_ai_config(
    state: &ServiceContext,
) -> ApiResult<(
    Vec<crate::config::ApiProfile>,
    crate::config::LearningAiConfig,
)> {
    let config = state.config.config.read().expect("config lock");
    let mut learning = config.learning_ai.clone();
    learning.resolve_model_assignment(&config.model_defaults.text);
    if learning.profile_id.as_deref().is_none_or(str::is_empty) || learning.model.trim().is_empty()
    {
        return Err(learning_service_error(LearningError {
            code: "learning.not_configured",
            detail: "Select an AI profile and model in Learning settings".into(),
            retryable: false,
        }));
    }
    Ok((
        apply_learning_timeout_floor(config.asr.api_profiles.clone()),
        learning,
    ))
}

pub(super) async fn learning_item_draft(
    State(state): State<ServiceContext>,
    Path(id): Path<i64>,
    Json(request): Json<CreateLearningDraftRequest>,
) -> ApiResult<Json<Value>> {
    validate_id(id)?;
    request.validate().map_err(learning_validation_error)?;
    let item = load_editable_item(&state, id).await?;
    let draft = generate_draft_for_request(&item, &request).map_err(learning_service_error)?;
    let saved = learning_db_call(&state, move |db| db.save_learning_draft(&item, draft))
        .await
        .map_err(learning_db_error)?
        .ok_or_else(|| learning_not_found(id))?;
    Ok(Json(json!(saved)))
}

pub(super) async fn learning_item_fill_blank_prepare(
    State(state): State<ServiceContext>,
    Path(id): Path<i64>,
    Json(mut request): Json<FillBlankPrepareRequest>,
) -> ApiResult<Json<Value>> {
    validate_id(id)?;
    let (profiles, learning) = learning_ai_config(&state)?;
    request.profile_id = learning.profile_id.unwrap_or_default();
    request.model = learning.model;
    request.thinking_enabled = false;
    request.reasoning_control = None;
    request.validate().map_err(learning_validation_error)?;
    let item = load_editable_item(&state, id).await?;
    let prepared = state
        .content
        .learning_service
        .prepare_fill_blank(&item, &profiles, &request)
        .await
        .map_err(learning_service_error)?;
    Ok(Json(json!(prepared)))
}

pub(super) async fn learning_item_fill_blank_generate(
    State(state): State<ServiceContext>,
    Path(id): Path<i64>,
    Json(mut request): Json<FillBlankGenerateRequest>,
) -> ApiResult<Json<Value>> {
    validate_id(id)?;
    let (profiles, learning) = learning_ai_config(&state)?;
    request.profile_id = learning.profile_id.unwrap_or_default();
    request.model = learning.model;
    request.thinking_enabled = learning.thinking_enabled;
    request.reasoning_control = learning.reasoning_control;
    request.validate().map_err(learning_validation_error)?;
    let item = load_editable_item(&state, id).await?;
    let draft = state
        .content
        .learning_service
        .generate_fill_blank(&item, &profiles, &request)
        .await
        .map_err(learning_service_error)?;
    let saved = learning_db_call(&state, move |db| db.save_learning_draft(&item, draft))
        .await
        .map_err(learning_db_error)?
        .ok_or_else(|| learning_not_found(id))?;
    Ok(Json(json!(saved)))
}

pub(super) async fn learning_item_export(
    State(state): State<ServiceContext>,
    Path(id): Path<i64>,
    body: Bytes,
) -> ApiResult<Json<Value>> {
    validate_id(id)?;
    let request: ExportLearningItemRequest = if body.is_empty() {
        ExportLearningItemRequest::default()
    } else {
        serde_json::from_slice(&body).map_err(|_| {
            learning_validation_error("Export request body must be a valid JSON object".into())
        })?
    };
    let item = load_editable_item(&state, id).await?;
    if item.draft_stale {
        return Err(api_error(
            StatusCode::CONFLICT,
            "learning.conflict",
            "Working text changed. Regenerate or review and save the card draft before export",
        ));
    }
    if item.anki_note_id.is_some() && !item.anki_sync_pending {
        return Ok(Json(json!(item)));
    }
    let draft = item.draft.as_ref().ok_or_else(|| {
        api_error_with_params(
            StatusCode::CONFLICT,
            "learning.draft_missing",
            json!({ "id": id }),
            "Create and save a learning card draft before export",
        )
    })?;
    let card = draft.card_request_with_labels(request.labels);
    card.validate().map_err(learning_validation_error)?;
    let anki_config = state
        .config
        .config
        .read()
        .expect("config lock")
        .anki
        .clone();
    let anki_error = |error: anki_service::AnkiError| {
        api_error_with_params(
            StatusCode::from_u16(error.status_code).unwrap_or(StatusCode::BAD_GATEWAY),
            format!("anki.{}", error.code),
            error.params,
            error.message,
        )
    };
    // Overwrite the existing Anki note if already exported; create a new one if it was deleted in Anki.
    let mut updated_note_id = None;
    if let Some(note_id) = item.anki_note_id {
        let mut features = state.config.features_tx.subscribe();
        if anki_service::update_card(
            &state.integrations.http,
            &card,
            &anki_config,
            note_id,
            async move {
                let _ = features
                    .wait_for(|features| !features.anki || !features.learning)
                    .await;
            },
        )
        .await
        .map_err(anki_error)?
        {
            updated_note_id = Some(note_id);
        }
    }
    let note_id = match updated_note_id {
        Some(note_id) => note_id,
        None => {
            let mut features = state.config.features_tx.subscribe();
            anki_service::create_card(&state.integrations.http, &card, &anki_config, async move {
                let _ = features
                    .wait_for(|features| !features.anki || !features.learning)
                    .await;
            })
            .await
            .map_err(anki_error)?
        }
    };
    let saved = db_call(Arc::clone(&state.content.db), move |db| {
        db.save_learning_export(&item, note_id)
    })
    .await
    .map_err(learning_db_error)?
    .ok_or_else(|| learning_not_found(id))?;
    Ok(Json(json!(saved)))
}

async fn learning_db_call_on<T, F>(
    state: &ServiceContext,
    db: Arc<std::sync::Mutex<crate::db::Database>>,
    operation: F,
) -> crate::error::AppResult<T>
where
    T: Send + 'static,
    F: FnOnce(&mut crate::db::Database) -> crate::error::AppResult<T> + Send + 'static,
{
    let features = state.config.features_tx.subscribe();
    db_call(db, move |db| {
        if !features.borrow().learning {
            return Err(AppError::Conflict("Learning is disabled".into()));
        }
        operation(db)
    })
    .await
}

async fn learning_db_call<T, F>(state: &ServiceContext, operation: F) -> crate::error::AppResult<T>
where
    T: Send + 'static,
    F: FnOnce(&mut crate::db::Database) -> crate::error::AppResult<T> + Send + 'static,
{
    learning_db_call_on(state, Arc::clone(&state.content.db), operation).await
}

async fn learning_db_read_call<T, F>(
    state: &ServiceContext,
    operation: F,
) -> crate::error::AppResult<T>
where
    T: Send + 'static,
    F: FnOnce(&mut crate::db::Database) -> crate::error::AppResult<T> + Send + 'static,
{
    learning_db_call_on(state, state.content.next_read_db(), operation).await
}

async fn load_item(state: &ServiceContext, id: i64) -> ApiResult<LearningItem> {
    learning_db_read_call(state, move |db| db.learning_item(id))
        .await
        .map_err(learning_db_error)?
        .ok_or_else(|| learning_not_found(id))
}

async fn load_editable_item(state: &ServiceContext, id: i64) -> ApiResult<LearningItem> {
    let item = load_item(state, id).await?;
    if item.status == LearningStatus::Archived {
        return Err(api_error_with_params(
            StatusCode::CONFLICT,
            "learning.archived",
            json!({ "id": id }),
            "Restore the archived learning item before modifying it",
        ));
    }
    Ok(item)
}

fn validate_id(id: i64) -> ApiResult<()> {
    if id <= 0 {
        return Err(api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "learning.invalid_id",
            "Learning item ID must be positive",
        ));
    }
    Ok(())
}

fn learning_not_found(id: i64) -> (StatusCode, Json<Value>) {
    api_error_with_params(
        StatusCode::NOT_FOUND,
        "learning.not_found",
        json!({ "id": id }),
        "Learning item does not exist",
    )
}

fn learning_validation_error(detail: String) -> (StatusCode, Json<Value>) {
    api_error(
        StatusCode::UNPROCESSABLE_ENTITY,
        "learning.invalid_request",
        detail,
    )
}

fn learning_db_error(error: AppError) -> (StatusCode, Json<Value>) {
    match error {
        AppError::Validation(detail) => learning_validation_error(detail),
        AppError::Conflict(detail) => api_error(StatusCode::CONFLICT, "learning.conflict", detail),
        other => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "learning.storage_failed",
            other.to_string(),
        ),
    }
}

fn learning_service_error(error: LearningError) -> (StatusCode, Json<Value>) {
    let status = match error.code {
        "learning.invalid_request"
        | "llm.reasoning_unsupported"
        | "llm.reasoning_budget_invalid"
        | "llm.reasoning_capability_unavailable"
        | "learning.not_configured"
        | "learning.unsupported_provider"
        | "learning.credential_missing"
        | "learning.credential_failed"
        | "learning.invalid_configuration"
        | "learning.draft_invalid"
        | "learning.draft_unavailable" => StatusCode::UNPROCESSABLE_ENTITY,
        "learning.authentication_failed" => StatusCode::UNAUTHORIZED,
        "learning.rate_limited" => StatusCode::TOO_MANY_REQUESTS,
        "learning.timeout" => StatusCode::GATEWAY_TIMEOUT,
        "learning.provider_unavailable" => StatusCode::SERVICE_UNAVAILABLE,
        "learning.invalid_response" => StatusCode::BAD_GATEWAY,
        _ => StatusCode::BAD_GATEWAY,
    };
    api_error_with_params(
        status,
        error.code,
        json!({ "retryable": error.retryable }),
        error.detail,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn model_assignment_learning_endpoints_use_core_binding_before_validation() {
        let (requests, mut received) = tokio::sync::mpsc::unbounded_channel();
        let app = axum::Router::new().route("/v1/chat/completions", axum::routing::post(move |Json(body): Json<Value>| {
            let requests = requests.clone();
            async move {
                requests.send(body).unwrap();
                Json(json!({"choices":[{"finish_reason":"stop", "message":{"content":"{\"summary\":\"Analysis\",\"confidence\":\"high\"}"}}]}))
            }
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let provider = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let directory = tempfile::tempdir().unwrap();
        let handle = crate::start(crate::CoreOptions {
            config_path: directory.path().join("config.json"),
            host: Some("127.0.0.1".into()),
            port: Some(0),
            session_token: Some("model-assignment-test".into()),
            vad_model_path: Some(directory.path().join("missing.onnx")),
            asr_model_dir: None,
        })
        .await
        .unwrap();
        let state = ServiceContext::from_app(&handle.state);
        {
            let mut config = state.config.config.write().unwrap();
            config.asr.api_profiles.push(crate::config::ApiProfile {
                id: "core".into(),
                name: "Core".into(),
                provider: "openai_compatible".into(),
                base_url: Some(format!("http://{address}/v1")),
                auth_mode: crate::config::ApiAuthMode::None,
                enabled_capabilities: vec![crate::providers::CAPABILITY_TEXT_GENERATION.into()],
                ..Default::default()
            });
            config.model_defaults.text = crate::config::ModelBinding {
                backend: crate::config::TranslationBackend::Api,
                profile_id: Some("core".into()),
                model: "core-model".into(),
            };
            config.resolve_model_assignments();
        }
        let (_, Json(item)) = learning_item_create(
            State(state.clone()),
            Json(
                serde_json::from_value(json!({"kind":"sentence", "source_text":"I eat"})).unwrap(),
            ),
        )
        .await
        .unwrap();
        let analysis: AnalyzeLearningItemRequest = serde_json::from_value(json!({
            "task_type":"sentence_analysis", "profile_id":"invalid!", "model":"", "thinking_enabled":true,
            "reasoning_control":{"type":"budget_tokens", "value":0}, "explanation_language":"en", "level":"intermediate"
        })).unwrap();
        let _ = learning_item_analyze(
            State(state.clone()),
            Path(item["id"].as_i64().unwrap()),
            Json(analysis),
        )
        .await
        .unwrap();
        let selection: SelectionQueryRequest = serde_json::from_value(json!({
            "selected_text":"eat", "source_text":"I eat", "question":"Explain", "explanation_language":"en", "level":"intermediate"
        })).unwrap();
        let _ = selection_query(State(state.clone()), Json(selection.clone()))
            .await
            .unwrap();
        for _ in 0..2 {
            assert_eq!(received.try_recv().unwrap()["model"], "core-model");
        }
        state
            .config
            .config
            .write()
            .unwrap()
            .model_defaults
            .text
            .profile_id = None;
        let error = selection_query(State(state), Json(selection))
            .await
            .unwrap_err();
        assert_eq!(error.1["code"], "learning.not_configured");
        provider.abort();
        handle.shutdown().await.unwrap();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn feature_switches_recheck_learning_before_queued_database_work() {
        let directory = tempfile::tempdir().unwrap();
        let handle = crate::start(crate::CoreOptions {
            config_path: directory.path().join("config.json"),
            host: Some("127.0.0.1".into()),
            port: Some(0),
            session_token: Some("queue-test".into()),
            vad_model_path: Some(directory.path().join("missing.onnx")),
            asr_model_dir: None,
        })
        .await
        .unwrap();
        let state = ServiceContext::from_app(&handle.state);
        let db = state.content.db.clone();
        let (locked_tx, locked_rx) = tokio::sync::oneshot::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let blocker = tokio::task::spawn_blocking(move || {
            let _lock = db.lock().unwrap();
            locked_tx.send(()).unwrap();
            release_rx.recv().unwrap();
        });
        locked_rx.await.unwrap();
        let (queued_tx, queued_rx) = tokio::sync::oneshot::channel();
        let task = tokio::spawn(async move {
            queued_tx.send(()).unwrap();
            learning_db_call(&state, |_| {
                panic!("Disabled learning work must not reach the database")
            })
            .await
        });
        queued_rx.await.unwrap();
        handle
            .state
            .config
            .features_tx
            .send_modify(|features| features.learning = false);
        release_tx.send(()).unwrap();
        assert!(matches!(
            task.await.unwrap(),
            Err::<(), _>(AppError::Conflict(_))
        ));
        blocker.await.unwrap();
        handle.shutdown().await.unwrap();
    }

    #[test]
    fn learning_timeout_floor_raises_short_profile_timeouts_only() {
        let adjusted = apply_learning_timeout_floor(vec![
            crate::config::ApiProfile {
                id: "default-short".into(),
                timeout_ms: 8_000,
                ..Default::default()
            },
            crate::config::ApiProfile {
                id: "custom-long".into(),
                timeout_ms: 120_000,
                ..Default::default()
            },
        ]);
        assert_eq!(adjusted[0].timeout_ms, MIN_LEARNING_TIMEOUT_MS);
        assert_eq!(adjusted[1].timeout_ms, 120_000);
    }

    #[tokio::test]
    async fn selection_and_analysis_sse_routes_stream_events() {
        use axum::body::to_bytes;
        use axum::response::IntoResponse;

        let app = axum::Router::new().route(
            "/v1/chat/completions",
            axum::routing::post(|Json(body): Json<Value>| async move {
                let prompt = body["messages"][0]["content"].as_str().unwrap_or_default();
                let sse = if prompt.contains("Answer the user's question") {
                    concat!(
                        "data: {\"choices\":[{\"delta\":{\"content\":\"Hello \"}}]}\n\n",
                        "data: {\"choices\":[{\"delta\":{\"content\":\"world\"},\"finish_reason\":\"stop\"}]}\n\n",
                        "data: [DONE]\n\n"
                    )
                } else {
                    concat!(
                        "data: {\"choices\":[{\"delta\":{\"content\":\"{\\\"summary\\\":\\\"Anal\"}}]}\n\n",
                        "data: {\"choices\":[{\"delta\":{\"content\":\"ysis\\\",\\\"confidence\\\":\\\"high\\\"}\"},\"finish_reason\":\"stop\"}]}\n\n",
                        "data: [DONE]\n\n"
                    )
                };
                (
                    [(axum::http::header::CONTENT_TYPE, "text/event-stream")],
                    sse,
                )
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let provider = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let directory = tempfile::tempdir().unwrap();
        let handle = crate::start(crate::CoreOptions {
            config_path: directory.path().join("config.json"),
            host: Some("127.0.0.1".into()),
            port: Some(0),
            session_token: Some("sse-test".into()),
            vad_model_path: Some(directory.path().join("missing.onnx")),
            asr_model_dir: None,
        })
        .await
        .unwrap();
        let state = ServiceContext::from_app(&handle.state);
        {
            let mut config = state.config.config.write().unwrap();
            config.asr.api_profiles.push(crate::config::ApiProfile {
                id: "core".into(),
                name: "Core".into(),
                provider: "openai_compatible".into(),
                base_url: Some(format!("http://{address}/v1")),
                auth_mode: crate::config::ApiAuthMode::None,
                enabled_capabilities: vec![crate::providers::CAPABILITY_TEXT_GENERATION.into()],
                ..Default::default()
            });
            config.model_defaults.text = crate::config::ModelBinding {
                backend: crate::config::TranslationBackend::Api,
                profile_id: Some("core".into()),
                model: "core-model".into(),
            };
            config.resolve_model_assignments();
        }
        let (_, Json(item)) = learning_item_create(
            State(state.clone()),
            Json(serde_json::from_value(json!({"kind":"sentence","source_text":"I eat"})).unwrap()),
        )
        .await
        .unwrap();

        let selection_req: SelectionQueryRequest = serde_json::from_value(json!({
            "selected_text":"eat", "source_text":"I eat", "question":"Explain", "explanation_language":"en", "level":"intermediate"
        }))
        .unwrap();
        let sse_resp = selection_query_stream(State(state.clone()), Json(selection_req))
            .await
            .unwrap()
            .into_response();
        let sse_text = String::from_utf8(
            to_bytes(sse_resp.into_body(), 1024 * 1024)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(sse_text.contains("event: delta"));
        assert!(sse_text.contains("event: done"));
        assert!(sse_text.contains("Hello world"));

        let analysis_req: AnalyzeLearningItemRequest = serde_json::from_value(json!({
            "task_type":"sentence_analysis", "profile_id":"core", "model":"core-model", "explanation_language":"en", "level":"intermediate"
        }))
        .unwrap();
        let analysis_resp = learning_item_analysis_stream(
            State(state),
            Path(item["id"].as_i64().unwrap()),
            Json(analysis_req),
        )
        .await
        .unwrap()
        .into_response();
        let analysis_text = String::from_utf8(
            to_bytes(analysis_resp.into_body(), 1024 * 1024)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(analysis_text.contains("event: stage"));
        assert!(analysis_text.contains("event: partial"));
        assert!(analysis_text.contains("event: done"));
        assert!(analysis_text.contains("\"Analysis\""));

        provider.abort();
        handle.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn learning_items_returns_summaries_and_get_endpoint_returns_full_detail() {
        let directory = tempfile::tempdir().unwrap();
        let handle = crate::start(crate::CoreOptions {
            config_path: directory.path().join("config.json"),
            host: Some("127.0.0.1".into()),
            port: Some(0),
            session_token: Some("summary-detail-test".into()),
            vad_model_path: Some(directory.path().join("missing.onnx")),
            asr_model_dir: None,
        })
        .await
        .unwrap();
        let state = ServiceContext::from_app(&handle.state);
        let created = learning_db_call(&state, |db| {
            let item = db.create_learning_item(CreateLearningItem {
                kind: LearningKind::Word,
                source_text: "猫が魚を食べる".into(),
                working_text: Some("猫が魚を食べる".into()),
                selected_text: Some("食べる".into()),
                source_translation: Some("The cat eats fish".into()),
                source_language: Some("ja".into()),
                source_translation_language: Some("en".into()),
                source_subtitle_ids: vec![11],
                dictionary_entries: vec![crate::models::DictionaryEntry {
                    term: "食べる".into(),
                    language: "ja".into(),
                    definition: "to eat".into(),
                    reading: Some("たべる".into()),
                    dictionary: Some("JMdict".into()),
                }],
            })?;
            let analyzed = db
                .save_learning_analysis(
                    &item,
                    crate::learning::LearningAnalysis {
                        task_type: crate::learning::AnalysisTaskType::ContextualWordExplanation,
                        summary: "Verb meaning to eat".into(),
                        sentence_translation: Some("The cat eats fish.".into()),
                        current_meaning: Some("to eat".into()),
                        reading: Some("たべる".into()),
                        base_form: Some("食べる".into()),
                        part_of_speech: Some("verb".into()),
                        register: Some("plain".into()),
                        segments: Vec::new(),
                        grammar_points: Vec::new(),
                        uncertainties: Vec::new(),
                        memory_tip: Some("Ichidan verb".into()),
                        examples: Vec::new(),
                        custom_blocks: Vec::new(),
                        confidence: crate::learning::AnalysisConfidence::High,
                        provider: "openai".into(),
                        model: "gpt-4o-mini".into(),
                        prompt_version: "v1".into(),
                    },
                )?
                .unwrap();
            let draft = crate::learning::LearningCardDraft {
                card_type: crate::learning::LearningCardType::Vocabulary,
                template_id: None,
                term: "食べる".into(),
                reading: Some("たべる".into()),
                definition: "to eat".into(),
                context: "猫が魚を食べる".into(),
                dictionary: Some("JMdict".into()),
                language: Some("ja".into()),
                fill_blank: None,
            };
            Ok(db.save_learning_draft(&analyzed, draft)?.unwrap())
        })
        .await
        .unwrap();

        let client = crate::http_client();
        let base = format!("http://{}", handle.address());

        // List endpoint returns summaries without heavy blobs.
        let list_resp = client
            .get(format!("{base}/api/learning/items"))
            .bearer_auth("summary-detail-test")
            .send()
            .await
            .unwrap();
        assert_eq!(list_resp.status(), reqwest::StatusCode::OK);
        let list_body: Vec<Value> = list_resp.json().await.unwrap();
        assert_eq!(list_body.len(), 1);
        let summary_obj = list_body[0].as_object().unwrap();
        assert_eq!(summary_obj["id"], json!(created.id));
        assert_eq!(
            summary_obj["analysis_summary"],
            json!("Verb meaning to eat")
        );
        assert_eq!(summary_obj["has_analysis"], json!(true));
        assert_eq!(summary_obj["has_draft"], json!(true));
        assert!(!summary_obj.contains_key("dictionary_entries"));
        assert!(!summary_obj.contains_key("analysis"));
        assert!(!summary_obj.contains_key("draft"));
        assert!(!summary_obj.contains_key("source_subtitle_ids"));

        // Detail endpoint returns full LearningItem for existing ID.
        let detail_resp = client
            .get(format!("{base}/api/learning/items/{}", created.id))
            .bearer_auth("summary-detail-test")
            .send()
            .await
            .unwrap();
        assert_eq!(detail_resp.status(), reqwest::StatusCode::OK);
        let detail: LearningItem = detail_resp.json().await.unwrap();
        assert_eq!(detail.id, created.id);
        assert_eq!(detail.source_subtitle_ids, vec![11]);
        assert_eq!(detail.dictionary_entries.len(), 1);
        assert_eq!(
            detail.analysis.as_ref().map(|a| a.summary.as_str()),
            Some("Verb meaning to eat")
        );
        assert_eq!(
            detail.draft.as_ref().map(|d| d.term.as_str()),
            Some("食べる")
        );

        // Missing ID returns 404 learning.not_found.
        let missing_resp = client
            .get(format!("{base}/api/learning/items/999999"))
            .bearer_auth("summary-detail-test")
            .send()
            .await
            .unwrap();
        assert_eq!(missing_resp.status(), reqwest::StatusCode::NOT_FOUND);
        let missing_body: Value = missing_resp.json().await.unwrap();
        assert_eq!(missing_body["code"], "learning.not_found");

        // Non-positive IDs return 422 learning.invalid_id.
        for bad_id in [0, -1] {
            let invalid_resp = client
                .get(format!("{base}/api/learning/items/{bad_id}"))
                .bearer_auth("summary-detail-test")
                .send()
                .await
                .unwrap();
            assert_eq!(
                invalid_resp.status(),
                reqwest::StatusCode::UNPROCESSABLE_ENTITY
            );
            let invalid_body: Value = invalid_resp.json().await.unwrap();
            assert_eq!(invalid_body["code"], "learning.invalid_id");
        }

        handle.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn learning_items_summary_benchmark_500_analyzed_items() {
        let directory = tempfile::tempdir().unwrap();
        let handle = crate::start(crate::CoreOptions {
            config_path: directory.path().join("config.json"),
            host: Some("127.0.0.1".into()),
            port: Some(0),
            session_token: Some("bench-test".into()),
            vad_model_path: Some(directory.path().join("missing.onnx")),
            asr_model_dir: None,
        })
        .await
        .unwrap();
        let state = ServiceContext::from_app(&handle.state);

        learning_db_call(&state, |db| {
            for i in 0..500_i64 {
                let item = db.create_learning_item(CreateLearningItem {
                    kind: LearningKind::Sentence,
                    source_text: format!("例文番号 {i}: 昨日は友達と一緒に新しいカフェへ行きました。"),
                    working_text: Some(format!("例文番号 {i}: 昨日は友達と一緒に新しいカフェへ行きました。")),
                    selected_text: Some(format!("語彙{i}")),
                    source_translation: Some(format!("Example {i}: Yesterday I went to a new cafe with a friend.")),
                    source_language: Some("ja".into()),
                    source_translation_language: Some("en".into()),
                    source_subtitle_ids: vec![i + 1, i + 2],
                    dictionary_entries: vec![crate::models::DictionaryEntry {
                        term: format!("語彙{i}"),
                        language: "ja".into(),
                        definition: "vocabulary; lexicon; set of words used in a language or context; gloss entry with extended usage notes and domain examples".into(),
                        reading: Some("ごい".into()),
                        dictionary: Some("JMdict".into()),
                    }],
                })?;
                let analyzed = db
                    .save_learning_analysis(
                        &item,
                        crate::learning::LearningAnalysis {
                            task_type: crate::learning::AnalysisTaskType::SentenceAnalysis,
                            summary: format!("Polite past-tense narration #{i}."),
                            sentence_translation: Some(format!(
                                "Example {i}: Yesterday I went to a new cafe with a friend."
                            )),
                            current_meaning: Some("to go to a place together with someone".into()),
                            reading: Some("きのうはともだちといっしょにあたらしいかふぇへいきました".into()),
                            base_form: Some("行く".into()),
                            part_of_speech: Some("verb".into()),
                            register: Some("polite".into()),
                            segments: vec![
                                crate::learning::LearningSegment {
                                    text: "昨日は".into(),
                                    reading: Some("きのうは".into()),
                                    role: "time topic".into(),
                                    explanation: "Marks yesterday as the temporal topic of the sentence.".into(),
                                },
                                crate::learning::LearningSegment {
                                    text: "友達と一緒に".into(),
                                    reading: Some("ともだちといっしょに".into()),
                                    role: "companion phrase".into(),
                                    explanation: "Indicates doing the action together with a friend.".into(),
                                },
                                crate::learning::LearningSegment {
                                    text: "新しいカフェへ".into(),
                                    reading: Some("あたらしいかふぇへ".into()),
                                    role: "destination".into(),
                                    explanation: "Marks the new cafe as the direction of movement.".into(),
                                },
                                crate::learning::LearningSegment {
                                    text: "行きました".into(),
                                    reading: Some("いきました".into()),
                                    role: "predicate verb".into(),
                                    explanation: "Polite past tense form of the verb 行く (to go).".into(),
                                },
                            ],
                            grammar_points: vec![crate::learning::LearningGrammarPoint {
                                form: "〜と一緒に".into(),
                                meaning: "together with ~".into(),
                                note: "Follows a noun to express doing an activity with someone.".into(),
                            }],
                            uncertainties: Vec::new(),
                            memory_tip: Some("Pair へ with movement verbs like 行く and 来る.".into()),
                            examples: vec![crate::learning::LearningExample {
                                source: "明日も友達と図書館へ行きます。".into(),
                                translation: "Tomorrow I will also go to the library with a friend.".into(),
                            }],
                            custom_blocks: Vec::new(),
                            confidence: crate::learning::AnalysisConfidence::High,
                            provider: "openai".into(),
                            model: "gpt-4o-mini".into(),
                            prompt_version: "v1".into(),
                        },
                    )?
                    .unwrap();
                let draft = crate::learning::LearningCardDraft {
                    card_type: crate::learning::LearningCardType::Sentence,
                    template_id: None,
                    term: format!("例文番号 {i}: 昨日は友達と一緒に新しいカフェへ行きました。"),
                    reading: Some("きのうはともだちといっしょにあたらしいかふぇへいきました".into()),
                    definition: "Detailed card back definition with grammar notes and examples.".into(),
                    context: "昨日は友達と一緒に新しいカフェへ行きました。".into(),
                    dictionary: Some("JMdict".into()),
                    language: Some("ja".into()),
                    fill_blank: None,
                };
                let _ = db.save_learning_draft(&analyzed, draft)?.unwrap();
            }
            Ok(())
        })
        .await
        .unwrap();

        // Baseline: full rows + intermediate serde_json::Value serialization.
        let full_start = std::time::Instant::now();
        let full_items = learning_db_read_call(&state, |db| {
            db.learning_items_filtered(500, None, None, None, None)
        })
        .await
        .unwrap();
        let full_bytes = serde_json::to_vec(&json!(full_items)).unwrap().len();
        let full_elapsed = full_start.elapsed();

        // Optimized: summary rows + direct typed serialization.
        let summary_start = std::time::Instant::now();
        let summary_items = learning_db_read_call(&state, |db| {
            db.learning_item_summaries_filtered(500, None, None, None, None)
        })
        .await
        .unwrap();
        let summary_bytes = serde_json::to_vec(&summary_items).unwrap().len();
        let summary_elapsed = summary_start.elapsed();

        assert_eq!(full_items.len(), 500);
        assert_eq!(summary_items.len(), 500);
        eprintln!(
            "500-item benchmark: full={} bytes ({:?}), summary={} bytes ({:?}), reduction={:.1}%",
            full_bytes,
            full_elapsed,
            summary_bytes,
            summary_elapsed,
            (1.0 - (summary_bytes as f64 / full_bytes as f64)) * 100.0
        );
        assert!(
            summary_bytes * 4 < full_bytes,
            "expected >75% payload reduction: full={full_bytes} bytes, summary={summary_bytes} bytes"
        );

        handle.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn learning_item_translate_prefers_translation_profile_and_falls_back_to_learning_ai() {
        let (requests, mut received) = tokio::sync::mpsc::unbounded_channel();
        let app = axum::Router::new().route(
            "/v1/chat/completions",
            axum::routing::post(move |Json(body): Json<Value>| {
                let requests = requests.clone();
                async move {
                    let model = body["model"].as_str().unwrap_or_default().to_owned();
                    requests.send(model.clone()).unwrap();
                    Json(json!({
                        "choices": [{
                            "finish_reason": "stop",
                            "message": { "content": format!("translated-via-{model}") }
                        }]
                    }))
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let provider = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let directory = tempfile::tempdir().unwrap();
        let handle = crate::start(crate::CoreOptions {
            config_path: directory.path().join("config.json"),
            host: Some("127.0.0.1".into()),
            port: Some(0),
            session_token: Some("learning-translate-test".into()),
            vad_model_path: Some(directory.path().join("missing.onnx")),
            asr_model_dir: None,
        })
        .await
        .unwrap();
        let state = ServiceContext::from_app(&handle.state);
        {
            let mut config = state.config.config.write().unwrap();
            config.asr.api_profiles.push(crate::config::ApiProfile {
                id: "tx-profile".into(),
                name: "Translator".into(),
                provider: "openai_compatible".into(),
                base_url: Some(format!("http://{address}/v1")),
                auth_mode: crate::config::ApiAuthMode::None,
                enabled_capabilities: vec![crate::providers::CAPABILITY_TEXT_TRANSLATION.into()],
                ..Default::default()
            });
            config.asr.api_profiles.push(crate::config::ApiProfile {
                id: "ai-profile".into(),
                name: "Learning AI".into(),
                provider: "openai_compatible".into(),
                base_url: Some(format!("http://{address}/v1")),
                auth_mode: crate::config::ApiAuthMode::None,
                enabled_capabilities: vec![crate::providers::CAPABILITY_TEXT_GENERATION.into()],
                ..Default::default()
            });
            config.model_defaults.translation = crate::config::ModelBinding {
                backend: crate::config::TranslationBackend::Api,
                profile_id: Some("tx-profile".into()),
                model: "tx-model".into(),
            };
            config.model_defaults.text = crate::config::ModelBinding {
                backend: crate::config::TranslationBackend::Api,
                profile_id: Some("ai-profile".into()),
                model: "ai-model".into(),
            };
            config.resolve_model_assignments();
        }
        let (_, Json(item)) = learning_item_create(
            State(state.clone()),
            Json(
                serde_json::from_value(json!({
                    "kind": "sentence",
                    "source_text": "こんにちは",
                    "working_text": "こんばんは",
                    "source_translation": "Hello",
                    "source_language": "ja",
                    "source_translation_language": "en"
                }))
                .unwrap(),
            ),
        )
        .await
        .unwrap();
        let item_id = item["id"].as_i64().unwrap();

        // 1. Prefers configured translation profile.
        let Json(translated) = learning_item_translate(
            State(state.clone()),
            Path(item_id),
            Json(TranslateLearningItemRequest {
                target_language: "zh-Hans".into(),
                speaking_language: Some("ja".into()),
            }),
        )
        .await
        .unwrap();
        assert_eq!(received.try_recv().unwrap(), "tx-model");
        assert_eq!(translated["source_translation"], "translated-via-tx-model");
        assert_eq!(translated["source_translation_language"], "zh-Hans");

        // 2. Falls back to learning AI when no translation profile is configured.
        {
            let mut config = state.config.config.write().unwrap();
            config.model_defaults.translation.profile_id = None;
            config.model_defaults.translation.model.clear();
            config.translation.model_selection.profile_id = None;
            config.translation.model_selection.model.clear();
            let translation = &mut config.translation;
            for target in translation
                .speaker_targets
                .iter_mut()
                .chain(&mut translation.microphone_targets)
            {
                target.profile_id = None;
                target.model.clear();
            }
        }
        let Json(fallback) = learning_item_translate(
            State(state.clone()),
            Path(item_id),
            Json(TranslateLearningItemRequest {
                target_language: "en".into(),
                speaking_language: Some("ja".into()),
            }),
        )
        .await
        .unwrap();
        assert_eq!(received.try_recv().unwrap(), "ai-model");
        assert_eq!(fallback["source_translation"], "translated-via-ai-model");
        assert_eq!(fallback["source_translation_language"], "en");

        // 3. Returns error when neither translation nor learning AI is configured.
        {
            let mut config = state.config.config.write().unwrap();
            config.model_defaults.text.profile_id = None;
            config.model_defaults.text.model.clear();
            config.learning_ai.profile_id = None;
            config.learning_ai.model.clear();
        }
        let err = learning_item_translate(
            State(state.clone()),
            Path(item_id),
            Json(TranslateLearningItemRequest {
                target_language: "en".into(),
                speaking_language: Some("ja".into()),
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.1["code"], "learning.not_configured");

        // 4. Rejects archived items.
        let _ = learning_item_archive(State(state.clone()), Path(item_id))
            .await
            .unwrap();
        let archived_err = learning_item_translate(
            State(state),
            Path(item_id),
            Json(TranslateLearningItemRequest {
                target_language: "en".into(),
                speaking_language: Some("ja".into()),
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(archived_err.1["code"], "learning.archived");

        provider.abort();
        handle.shutdown().await.unwrap();
    }
}
