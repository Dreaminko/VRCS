use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

use axum::Json;
use axum::extract::{Extension, Query, State};
use axum::http::{HeaderMap, Request, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use super::{ApiResult, AppState, api_error, api_error_with_params, dictionary_import_error};
use crate::db::Database;
use crate::error::AppError;

const IMPORT_ID_HEADER: &str = "x-vrcs-import-id";
const IMPORT_PROGRESS_SCALE: u32 = 10_000;
const MAX_IMPORT_PROGRESS_ENTRIES: usize = 32;
static DICTIONARY_IMPORT_PERMITS: LazyLock<Arc<Semaphore>> =
    LazyLock::new(|| Arc::new(Semaphore::new(1)));
static DICTIONARY_IMPORTS: LazyLock<Mutex<HashMap<String, Arc<AtomicU32>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

#[derive(Debug, PartialEq, Eq)]
enum RegisterImportError {
    Conflict,
    Capacity,
}

fn valid_import_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn register_import_in(
    imports: &mut HashMap<String, Arc<AtomicU32>>,
    import_id: &str,
) -> Result<Arc<AtomicU32>, RegisterImportError> {
    imports.retain(|_, value| value.load(Ordering::Relaxed) < IMPORT_PROGRESS_SCALE);
    if imports.contains_key(import_id) {
        return Err(RegisterImportError::Conflict);
    }
    if imports.len() >= MAX_IMPORT_PROGRESS_ENTRIES {
        return Err(RegisterImportError::Capacity);
    }

    let progress = Arc::new(AtomicU32::new(0));
    imports.insert(import_id.to_owned(), Arc::clone(&progress));
    Ok(progress)
}

fn register_import(import_id: &str) -> Result<Arc<AtomicU32>, RegisterImportError> {
    let mut imports = DICTIONARY_IMPORTS.lock().expect("dictionary imports lock");
    register_import_in(&mut imports, import_id)
}

pub(super) async fn limit_dictionary_import(
    mut request: Request<axum::body::Body>,
    next: Next,
) -> Response {
    let Ok(permit) = Arc::clone(&DICTIONARY_IMPORT_PERMITS).try_acquire_owned() else {
        return api_error(
            StatusCode::TOO_MANY_REQUESTS,
            "dictionary.import_busy",
            "Another dictionary import is already running",
        )
        .into_response();
    };
    request.extensions_mut().insert(Arc::new(permit));
    next.run(request).await
}

fn remove_import(import_id: &str) {
    DICTIONARY_IMPORTS
        .lock()
        .expect("dictionary imports lock")
        .remove(import_id);
}

pub(super) async fn subtitle_history(
    State(state): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
) -> ApiResult<Json<Vec<crate::models::Subtitle>>> {
    let limit = match params.get("limit") {
        None => 100,
        Some(raw) => raw
            .parse::<u32>()
            .ok()
            .filter(|value| (1..=10_000).contains(value))
            .ok_or_else(|| {
                api_error(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "subtitles.invalid_limit",
                    "limit must be between 1 and 10000",
                )
            })?,
    };
    let before_id = match params.get("before_id") {
        None => None,
        Some(raw) => Some(
            raw.parse::<i64>()
                .ok()
                .filter(|value| *value > 0)
                .ok_or_else(|| {
                    api_error(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "subtitles.invalid_before_id",
                        "before_id must be a positive integer",
                    )
                })?,
        ),
    };
    let subtitles = state
        .content
        .db_read_call(move |db| match before_id {
            Some(before_id) => db.subtitle_history_before(limit, before_id),
            None => db.subtitle_history(limit),
        })
        .await
        .map_err(|error| {
            api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "subtitles.history_failed",
                error.to_string(),
            )
        })?;
    Ok(Json(subtitles))
}

pub(super) async fn dictionary_lookup(
    State(state): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
) -> ApiResult<Json<Vec<crate::models::DictionaryEntry>>> {
    let query = params
        .get("q")
        .filter(|value| !value.is_empty() && value.chars().count() <= 100)
        .ok_or_else(|| {
            api_error(
                StatusCode::UNPROCESSABLE_ENTITY,
                "dictionary.invalid_query",
                "q must contain 1 to 100 characters",
            )
        })?;
    let cache_key = (query.trim().to_owned(), 10u32);
    if !cache_key.0.is_empty()
        && let Some(cached) = state
            .content
            .dictionary_lookup_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&cache_key)
            .cloned()
    {
        return Ok(Json(cached));
    }
    let query_clone = query.clone();
    let entries = state
        .content
        .db_read_call(move |db| db.lookup(&query_clone, 10))
        .await
        .map_err(|error| {
            api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "dictionary.lookup_failed",
                error.to_string(),
            )
        })?;
    if !cache_key.0.is_empty() {
        let mut cache = state
            .content
            .dictionary_lookup_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if cache.len() >= 512 {
            cache.clear();
        }
        cache.insert(cache_key, entries.clone());
    }
    Ok(Json(entries))
}

pub(super) async fn dictionary_list(
    State(state): State<Arc<AppState>>,
) -> ApiResult<Json<Vec<crate::models::DictionarySource>>> {
    let sources = state
        .content
        .db_read_call(|db| db.dictionary_sources())
        .await
        .map_err(|error| {
            api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "dictionary.list_failed",
                error.to_string(),
            )
        })?;
    Ok(Json(sources))
}

pub(super) async fn dictionary_import(
    State(state): State<Arc<AppState>>,
    Extension(import_permit): Extension<Arc<OwnedSemaphorePermit>>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> ApiResult<Json<crate::models::DictionarySource>> {
    let import_id = headers
        .get(IMPORT_ID_HEADER)
        .map(|value| value.to_str().unwrap_or(""))
        .map(str::to_owned);
    if import_id
        .as_deref()
        .is_some_and(|value| !valid_import_id(value))
    {
        return Err(api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "dictionary.import_id_invalid",
            "Dictionary import identifier is invalid",
        ));
    }
    let progress = match import_id.as_deref().map(register_import).transpose() {
        Ok(progress) => progress,
        Err(RegisterImportError::Conflict) => {
            return Err(api_error(
                StatusCode::CONFLICT,
                "dictionary.import_id_conflict",
                "Dictionary import identifier is already running",
            ));
        }
        Err(RegisterImportError::Capacity) => {
            return Err(api_error(
                StatusCode::TOO_MANY_REQUESTS,
                "dictionary.import_progress_capacity",
                "Too many dictionary import tasks are being tracked",
            ));
        }
    };
    let features = state.config.features_tx.subscribe();
    let worker_progress = progress.clone();
    let db = Arc::clone(&state.content.db);
    let result = tokio::task::spawn_blocking(move || {
        let _import_permit = import_permit;
        crate::yomitan::import_yomitan_with_progress(
            &db,
            &body,
            |value| {
                if let Some(progress) = &worker_progress {
                    let scaled =
                        (value.clamp(0.0, 1.0) * IMPORT_PROGRESS_SCALE as f64).round() as u32;
                    progress.store(scaled, Ordering::Relaxed);
                }
            },
            || !features.borrow().learning,
        )
    })
    .await
    .map_err(|error| {
        AppError::internal(format!(
            "Dictionary import task exited unexpectedly: {error}"
        ))
    })
    .and_then(|result| result);
    match result {
        Ok(imported) => {
            state
                .content
                .dictionary_lookup_cache
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clear();
            if let Some(progress) = progress {
                progress.store(IMPORT_PROGRESS_SCALE, Ordering::Relaxed);
            }
            Ok(Json(imported))
        }
        Err(error) => {
            if let Some(import_id) = import_id {
                remove_import(&import_id);
            }
            super::feature_gate::require_feature(
                &state.config.config.read().expect("config lock"),
                crate::config::FeatureKey::Learning,
            )?;
            Err(dictionary_import_error(error))
        }
    }
}

pub(super) async fn dictionary_import_progress(
    axum::extract::Path(import_id): axum::extract::Path<String>,
) -> ApiResult<Json<Value>> {
    let progress = DICTIONARY_IMPORTS
        .lock()
        .expect("dictionary imports lock")
        .get(&import_id)
        .map(|value| value.load(Ordering::Relaxed))
        .ok_or_else(|| {
            api_error(
                StatusCode::NOT_FOUND,
                "dictionary.import_progress_not_found",
                "Dictionary import task does not exist",
            )
        })?;
    Ok(Json(json!({
        "progress": progress as f64 / IMPORT_PROGRESS_SCALE as f64,
    })))
}

pub(super) async fn dictionary_delete(
    State(state): State<Arc<AppState>>,
    axum::extract::Path(source_id): axum::extract::Path<i64>,
) -> ApiResult<Json<Value>> {
    let db = Arc::clone(&state.content.db);
    let hidden = tokio::task::spawn_blocking(move || -> crate::error::AppResult<bool> {
        let hidden = {
            let guard = db
                .lock()
                .map_err(|_| AppError::internal("Database lock is unavailable"))?;
            guard.hide_dictionary_source(source_id)?
        };
        if !hidden {
            return Ok(false);
        }
        Database::purge_dictionary_source_batched(&db, source_id)?;
        Ok(true)
    })
    .await
    .map_err(|error| {
        api_error_with_params(
            StatusCode::INTERNAL_SERVER_ERROR,
            "dictionary.delete_failed",
            json!({ "source_id": source_id }),
            error.to_string(),
        )
    })?
    .map_err(|error| {
        api_error_with_params(
            StatusCode::INTERNAL_SERVER_ERROR,
            "dictionary.delete_failed",
            json!({ "source_id": source_id }),
            error.to_string(),
        )
    })?;
    if !hidden {
        return Err(api_error_with_params(
            StatusCode::NOT_FOUND,
            "dictionary.not_found",
            json!({ "source_id": source_id }),
            "Dictionary does not exist",
        ));
    }
    state
        .content
        .dictionary_lookup_cache
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
    Ok(Json(json!({ "deleted": true })))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::{
        IMPORT_PROGRESS_SCALE, MAX_IMPORT_PROGRESS_ENTRIES, RegisterImportError,
        register_import_in, valid_import_id,
    };

    #[test]
    fn import_ids_are_bounded_and_header_safe() {
        assert!(valid_import_id("b313b783-0df5-421f-8a19-2274913a124f"));
        assert!(!valid_import_id(""));
        assert!(!valid_import_id("contains spaces"));
        assert!(!valid_import_id(&"x".repeat(65)));
    }

    #[test]
    fn active_import_progress_entries_have_a_hard_limit() {
        let mut imports = HashMap::new();
        for index in 0..MAX_IMPORT_PROGRESS_ENTRIES {
            register_import_in(&mut imports, &format!("import-{index}")).unwrap();
        }

        assert!(matches!(
            register_import_in(&mut imports, "overflow"),
            Err(RegisterImportError::Capacity)
        ));
        assert_eq!(imports.len(), MAX_IMPORT_PROGRESS_ENTRIES);
    }

    #[test]
    fn completed_imports_are_removed_before_registering() {
        let mut imports = HashMap::new();
        let completed = Arc::new(AtomicU32::new(IMPORT_PROGRESS_SCALE));
        imports.insert("completed".to_owned(), completed);

        register_import_in(&mut imports, "next").unwrap();

        assert_eq!(imports.len(), 1);
        assert!(imports.contains_key("next"));
    }

    #[test]
    fn active_import_ids_cannot_be_replaced() {
        let mut imports = HashMap::new();
        let progress = register_import_in(&mut imports, "same-id").unwrap();
        progress.store(1, Ordering::Relaxed);

        assert!(matches!(
            register_import_in(&mut imports, "same-id"),
            Err(RegisterImportError::Conflict)
        ));
        assert!(Arc::ptr_eq(imports.get("same-id").unwrap(), &progress));
    }
}
