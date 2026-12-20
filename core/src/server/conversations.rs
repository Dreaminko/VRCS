use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;

use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};

use crate::conversation_catalog::{
    publish_catalog, publish_conversation_deleted, publish_conversation_updated,
};
use crate::db::conversations::{CONVERSATION_ICONS, TitleRequestError};

use super::{ApiResult, ContentState, ServiceContext, api_domain_error, api_error, db_call};
use crate::conversation_titles;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct EmptyRequest {}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct GenerateTitleRequest {
    #[serde(default)]
    regenerate: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct UpdateConversationRequest {
    #[serde(default, deserialize_with = "deserialize_present_option")]
    custom_title: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_present_option")]
    icon: Option<Option<String>>,
}

#[derive(Deserialize, Default)]
pub(super) struct SubtitlePageQuery {
    limit: Option<String>,
    before_id: Option<String>,
}

#[derive(Deserialize, Default)]
pub(super) struct SubtitleContextQuery {
    radius: Option<String>,
}

pub(super) async fn catalog(
    State(state): State<ContentState>,
) -> ApiResult<Json<crate::db::conversations::ConversationCatalog>> {
    let catalog = state
        .db_read_call(|db| db.conversation_catalog())
        .await
        .map_err(conversation_error("conversations.catalog_failed"))?;
    Ok(Json(catalog))
}

pub(super) async fn create(
    State(state): State<ServiceContext>,
    Json(_input): Json<EmptyRequest>,
) -> ApiResult<Json<crate::db::conversations::ConversationCatalog>> {
    let catalog = archive_active_conversation(state)
        .await
        .map_err(conversation_error("conversations.create_failed"))?;
    Ok(Json(catalog))
}

pub(crate) async fn archive_active_conversation(
    state: ServiceContext,
) -> crate::error::AppResult<crate::db::conversations::ConversationCatalog> {
    let (auto_title, auto_summary) = {
        let config = state.config.config.read().expect("config lock");
        let configured = conversation_titles::configuration(&config).is_some();
        (
            configured && config.conversation_titles.auto_generate,
            configured && config.conversation_titles.auto_generate_summary,
        )
    };
    let conversation_catalog = state.content.conversation_catalog_tx.clone();
    let (catalog, title_job, summary_job) = db_call(Arc::clone(&state.content.db), move |db| {
        let (catalog, title_job, summary_job) =
            db.create_conversation_with_title(auto_title, auto_summary)?;
        publish_catalog(&conversation_catalog, &catalog);
        Ok((catalog, title_job, summary_job))
    })
    .await?;
    if let Some(job) = title_job {
        conversation_titles::spawn(state.clone(), job, true);
    }
    if let Some(job) = summary_job {
        conversation_titles::spawn_summary(state, job, true);
    }
    Ok(catalog)
}

pub(super) async fn generate_title(
    State(state): State<ServiceContext>,
    Path(id): Path<String>,
    Json(input): Json<GenerateTitleRequest>,
) -> ApiResult<(
    StatusCode,
    Json<crate::db::conversations::ConversationCatalog>,
)> {
    validate_path_id(&id)?;
    let configured = {
        let config = state.config.config.read().expect("config lock");
        conversation_titles::configuration(&config).is_some()
    };
    let requested_id = id.clone();
    let sender = state.content.conversation_catalog_tx.clone();
    let (catalog, job) = db_call(state.content.db.clone(), move |db| {
        let result = db.request_conversation_title(&id, input.regenerate, configured)?;
        if let Some(Ok((catalog, _))) = &result {
            if let Some(updated) = catalog.conversations.iter().find(|item| item.id == id) {
                publish_conversation_updated(&sender, updated);
            } else {
                publish_catalog(&sender, catalog);
            }
        }
        Ok(result)
    })
    .await
    .map_err(|error| {
        let code = match &error {
            crate::error::AppError::Conflict(_) => "conversations.title_unavailable",
            _ => "conversations.title_service_failed",
        };
        api_domain_error(error, code)
    })?
    .ok_or_else(conversation_not_found)?
    .map_err(|error| match error {
        TitleRequestError::Empty => api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "conversations.title_empty",
            "The conversation has no text to summarize",
        ),
        TitleRequestError::NotConfigured => api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "conversations.title_not_configured",
            "Select a valid text generation profile and model in conversation settings",
        ),
    })?;
    let pending = job.is_some()
        || catalog.conversations.iter().any(|item| {
            item.id == requested_id
                && matches!(item.title_generation_status.as_str(), "pending" | "running")
        });
    if let Some(job) = job {
        conversation_titles::spawn(state, job, false);
    }
    Ok((
        if pending {
            StatusCode::ACCEPTED
        } else {
            StatusCode::OK
        },
        Json(catalog),
    ))
}

pub(super) async fn generate_summary(
    State(state): State<ServiceContext>,
    Path(id): Path<String>,
    Json(input): Json<GenerateTitleRequest>,
) -> ApiResult<(
    StatusCode,
    Json<crate::db::conversations::ConversationCatalog>,
)> {
    validate_path_id(&id)?;
    let configured = {
        let config = state.config.config.read().expect("config lock");
        conversation_titles::configuration(&config).is_some()
    };
    let requested_id = id.clone();
    let sender = state.content.conversation_catalog_tx.clone();
    let (catalog, job) = db_call(state.content.db.clone(), move |db| {
        let result = db.request_conversation_summary(&id, input.regenerate, configured)?;
        if let Some(Ok((catalog, _))) = &result {
            if let Some(updated) = catalog.conversations.iter().find(|item| item.id == id) {
                publish_conversation_updated(&sender, updated);
            } else {
                publish_catalog(&sender, catalog);
            }
        }
        Ok(result)
    })
    .await
    .map_err(|error| api_domain_error(error, "conversations.summary_service_failed"))?
    .ok_or_else(conversation_not_found)?
    .map_err(|error| match error {
        TitleRequestError::Empty => api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "conversations.summary_empty",
            "The conversation has no text to summarize",
        ),
        TitleRequestError::NotConfigured => api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "conversations.summary_not_configured",
            "Select a valid text generation profile and model in conversation settings",
        ),
    })?;
    let pending = job.is_some()
        || catalog.conversations.iter().any(|item| {
            item.id == requested_id
                && matches!(
                    item.summary_generation_status.as_str(),
                    "pending" | "running"
                )
        });
    if let Some(job) = job {
        conversation_titles::spawn_summary(state, job, false);
    }
    Ok((
        if pending {
            StatusCode::ACCEPTED
        } else {
            StatusCode::OK
        },
        Json(catalog),
    ))
}

pub(super) async fn preview(
    State(state): State<ContentState>,
    Path(id): Path<String>,
) -> ApiResult<Json<crate::db::conversations::ConversationPreview>> {
    validate_path_id(&id)?;
    let preview = state
        .db_read_call(move |db| db.conversation_preview(&id))
        .await
        .map_err(conversation_error("conversations.preview_failed"))?
        .ok_or_else(conversation_not_found)?;
    Ok(Json(preview))
}

pub(super) async fn update(
    State(state): State<ContentState>,
    Path(id): Path<String>,
    Json(input): Json<UpdateConversationRequest>,
) -> ApiResult<Json<crate::db::conversations::ConversationCatalog>> {
    validate_path_id(&id)?;
    let custom_title = normalize_title_update(input.custom_title)?;
    let icon = validate_icon_update(input.icon)?;
    let conversation_catalog = state.conversation_catalog_tx.clone();
    let catalog = db_call(Arc::clone(&state.db), move |db| {
        let catalog = db.update_conversation(
            &id,
            patch_value_as_deref(&custom_title),
            patch_value_as_deref(&icon),
        )?;
        if let Some(catalog) = &catalog {
            if let Some(updated) = catalog.conversations.iter().find(|item| item.id == id) {
                publish_conversation_updated(&conversation_catalog, updated);
            } else {
                publish_catalog(&conversation_catalog, catalog);
            }
        }
        Ok(catalog)
    })
    .await
    .map_err(conversation_error("conversations.update_failed"))?
    .ok_or_else(conversation_not_found)?;
    Ok(Json(catalog))
}

pub(super) async fn delete_conversation(
    State(state): State<ContentState>,
    Path(id): Path<String>,
) -> ApiResult<Json<crate::db::conversations::ConversationCatalog>> {
    validate_path_id(&id)?;
    let conversation_catalog = state.conversation_catalog_tx.clone();
    let catalog = db_call(Arc::clone(&state.db), move |db| {
        let was_active = db.conversation_by_id(&id)?.is_some_and(|item| item.active);
        let catalog = db.delete_conversation(&id)?;
        if let Some(catalog) = &catalog {
            if was_active {
                publish_catalog(&conversation_catalog, catalog);
            } else {
                publish_conversation_deleted(&conversation_catalog, &id);
            }
        }
        Ok(catalog)
    })
    .await
    .map_err(conversation_error("conversations.delete_failed"))?
    .ok_or_else(conversation_not_found)?;
    Ok(Json(catalog))
}

pub(super) async fn subtitles(
    State(state): State<ContentState>,
    Path(id): Path<String>,
    Query(query): Query<SubtitlePageQuery>,
) -> ApiResult<Json<Value>> {
    validate_path_id(&id)?;
    let limit = parse_limit(query.limit.as_deref())?;
    let before_id = parse_before_id(query.before_id.as_deref())?;
    let page = state
        .db_read_call(move |db| db.conversation_subtitles(&id, limit, before_id))
        .await
        .map_err(conversation_error("conversations.subtitles_failed"))?
        .ok_or_else(conversation_not_found)?;
    let mut value = json!(page);
    if let Some(items) = value.get_mut("items").and_then(Value::as_array_mut) {
        for item in items {
            if item.get("source").and_then(Value::as_str) != Some("world")
                && let Some(text) = item.get("text").and_then(Value::as_str).map(str::to_owned)
            {
                crate::attach_detected_language_json(item, &text);
            }
        }
    }
    Ok(Json(value))
}

pub(super) async fn subtitle_context(
    State(state): State<ContentState>,
    Path((id, subtitle_id)): Path<(String, String)>,
    Query(query): Query<SubtitleContextQuery>,
) -> ApiResult<Json<Value>> {
    validate_path_id(&id)?;
    let subtitle_id = parse_positive_id(
        Some(&subtitle_id),
        "subtitle_id",
        "conversations.invalid_subtitle_id",
    )?
    .expect("subtitle_id is present");
    let radius = parse_radius(query.radius.as_deref())?;
    let context = state
        .db_read_call(move |db| db.conversation_subtitle_context(&id, subtitle_id, radius))
        .await
        .map_err(conversation_error("conversations.subtitle_context_failed"))?
        .ok_or_else(conversation_not_found)?;
    let mut value = json!(context);
    if let Some(items) = value.get_mut("items").and_then(Value::as_array_mut) {
        for item in items {
            if item.get("source").and_then(Value::as_str) != Some("world")
                && let Some(text) = item.get("text").and_then(Value::as_str).map(str::to_owned)
            {
                crate::attach_detected_language_json(item, &text);
            }
        }
    }
    Ok(Json(value))
}

fn patch_value_as_deref(value: &Option<Option<String>>) -> Option<Option<&str>> {
    match value {
        None => None,
        Some(None) => Some(None),
        Some(Some(value)) => Some(Some(value.as_str())),
    }
}

fn deserialize_present_option<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

fn normalize_title_update(
    value: Option<Option<String>>,
) -> Result<Option<Option<String>>, (StatusCode, Json<Value>)> {
    value.map(normalize_title).transpose()
}

fn validate_icon_update(
    value: Option<Option<String>>,
) -> Result<Option<Option<String>>, (StatusCode, Json<Value>)> {
    value.map(validate_icon).transpose()
}

fn normalize_title(value: Option<String>) -> Result<Option<String>, (StatusCode, Json<Value>)> {
    let Some(value) = value else {
        return Ok(None);
    };
    let normalized = value.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.chars().count() > 40 {
        return Err(api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "conversations.invalid_title",
            "Conversation titles may contain at most 40 characters",
        ));
    }
    Ok((!normalized.is_empty()).then_some(normalized))
}

fn validate_icon(value: Option<String>) -> Result<Option<String>, (StatusCode, Json<Value>)> {
    if value
        .as_deref()
        .is_some_and(|icon| !CONVERSATION_ICONS.contains(&icon))
    {
        return Err(api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "conversations.invalid_icon",
            "Conversation icon is not supported",
        ));
    }
    Ok(value)
}

fn valid_public_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn validate_path_id(value: &str) -> Result<(), (StatusCode, Json<Value>)> {
    if valid_public_id(value) {
        Ok(())
    } else {
        Err(api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "conversations.invalid_id",
            "Conversation id must be an ASCII identifier of 1 to 64 characters",
        ))
    }
}

fn parse_limit(value: Option<&str>) -> Result<u32, (StatusCode, Json<Value>)> {
    match value {
        None => Ok(100),
        Some(value) => value
            .parse::<u32>()
            .ok()
            .filter(|limit| (1..=1_000).contains(limit))
            .ok_or_else(|| {
                api_error(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "conversations.invalid_limit",
                    "limit must be between 1 and 1000",
                )
            }),
    }
}

fn parse_before_id(value: Option<&str>) -> Result<Option<i64>, (StatusCode, Json<Value>)> {
    parse_positive_id(value, "before_id", "conversations.invalid_before_id")
}

fn parse_positive_id(
    value: Option<&str>,
    name: &str,
    code: &'static str,
) -> Result<Option<i64>, (StatusCode, Json<Value>)> {
    value
        .map(|value| {
            value
                .parse::<i64>()
                .ok()
                .filter(|id| *id > 0)
                .ok_or_else(|| {
                    api_error(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        code,
                        format!("{name} must be a positive integer"),
                    )
                })
        })
        .transpose()
}

fn parse_radius(value: Option<&str>) -> Result<u32, (StatusCode, Json<Value>)> {
    match value {
        None => Ok(50),
        Some(value) => value
            .parse::<u32>()
            .ok()
            .filter(|radius| (1..=100).contains(radius))
            .ok_or_else(|| {
                api_error(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "conversations.invalid_radius",
                    "radius must be between 1 and 100",
                )
            }),
    }
}

fn conversation_error(
    code: &'static str,
) -> impl FnOnce(crate::error::AppError) -> (StatusCode, Json<Value>) {
    move |error| api_domain_error(error, code)
}

fn conversation_not_found() -> (StatusCode, Json<Value>) {
    api_error(
        StatusCode::NOT_FOUND,
        "conversations.not_found",
        "Conversation was not found",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversation_validation_matches_the_public_contract() {
        assert!(valid_public_id("conversation-123_test"));
        assert!(valid_public_id("import"));
        assert!(!valid_public_id("conversation/123"));
        assert!(!valid_public_id(&"x".repeat(65)));
        assert_eq!(
            normalize_title(Some("  hello   world  ".into())).unwrap(),
            Some("hello world".into())
        );
        assert!(normalize_title(Some("界".repeat(41))).is_err());
        for icon in CONVERSATION_ICONS {
            assert_eq!(
                validate_icon(Some(icon.into())).unwrap().as_deref(),
                Some(icon)
            );
        }
        assert!(validate_icon(Some("unsupported".into())).is_err());
    }
}
