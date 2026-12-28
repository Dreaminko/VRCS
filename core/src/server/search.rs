use std::sync::Arc;

use axum::Json;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::app_ops::search::{
    DEFAULT_LIMIT, MAX_LIMIT, MAX_OFFSET, SubtitleSearchError, SubtitleSearchInput, clean_opt,
    validate_subtitle_search_request,
};
use crate::db::subtitle_search::SubtitleSearchRequest;

use super::{ApiResult, AppState, api_error};

fn map_search_error(error: SubtitleSearchError) -> (StatusCode, Json<Value>) {
    api_error(StatusCode::UNPROCESSABLE_ENTITY, error.code, error.detail)
}

#[derive(Debug, Deserialize)]
pub(super) struct SubtitleSearchQuery {
    q: Option<String>,
    conversation_id: Option<String>,
    source: Option<String>,
    language: Option<String>,
    target_language: Option<String>,
    match_in: Option<String>,
    speaker_id: Option<String>,
    speaker: Option<String>,
    from: Option<String>,
    to: Option<String>,
    sort: Option<String>,
    limit: Option<String>,
    offset: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct SubtitleFacetsQuery {
    conversation_id: Option<String>,
}

pub(super) async fn subtitles(
    State(state): State<Arc<AppState>>,
    Query(input): Query<SubtitleSearchQuery>,
) -> ApiResult<Json<Value>> {
    let limit = parse_bounded(input.limit.as_deref(), DEFAULT_LIMIT, MAX_LIMIT, "limit")
        .map_err(map_search_error)?;
    let offset = parse_bounded(input.offset.as_deref(), 0, MAX_OFFSET, "offset")
        .map_err(map_search_error)?;
    let request = build_search_request(input, limit, offset).map_err(map_search_error)?;
    let page = state
        .content
        .db_read_call(move |db| db.search_subtitles_filtered(&request))
        .await
        .map_err(|error| {
            api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "subtitles.search.failed",
                error.to_string(),
            )
        })?;
    Ok(Json(json!(page)))
}

pub(super) async fn facets(
    State(state): State<Arc<AppState>>,
    Query(input): Query<SubtitleFacetsQuery>,
) -> ApiResult<Json<Value>> {
    let conversation_id = clean_opt(input.conversation_id);
    let result = state
        .content
        .db_read_call(move |db| db.subtitle_search_facets(conversation_id.as_deref()))
        .await
        .map_err(|error| {
            api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "subtitles.search.facets_failed",
                error.to_string(),
            )
        })?;
    Ok(Json(json!(result)))
}

fn build_search_request(
    input: SubtitleSearchQuery,
    limit: u32,
    offset: u32,
) -> Result<SubtitleSearchRequest, SubtitleSearchError> {
    let sources = split_sources(input.source.as_deref());
    validate_subtitle_search_request(SubtitleSearchInput {
        query: input.q,
        conversation_id: input.conversation_id,
        sources,
        language: input.language,
        target_language: input.target_language,
        match_in: input.match_in,
        speaker_id: input.speaker_id,
        speaker: input.speaker,
        from: input.from,
        to: input.to,
        sort: input.sort,
        limit,
        offset,
    })
}

fn split_sources(raw: Option<&str>) -> Vec<String> {
    let Some(raw) = raw.map(str::trim).filter(|v| !v.is_empty()) else {
        return Vec::new();
    };
    raw.split(',')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .collect()
}

fn parse_bounded(
    value: Option<&str>,
    default: u32,
    max: u32,
    name: &str,
) -> Result<u32, SubtitleSearchError> {
    match value {
        None => Ok(default),
        Some(value) => value
            .parse::<u32>()
            .ok()
            .filter(|parsed| *parsed <= max && (name != "limit" || *parsed > 0))
            .ok_or_else(|| SubtitleSearchError {
                code: "subtitles.search.invalid_pagination",
                detail: format!("{name} is outside the supported range"),
            }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::subtitle_search::{SubtitleMatchField, SubtitleSearchSort};

    fn empty_query() -> SubtitleSearchQuery {
        SubtitleSearchQuery {
            q: None,
            conversation_id: None,
            source: None,
            language: None,
            target_language: None,
            match_in: None,
            speaker_id: None,
            speaker: None,
            from: None,
            to: None,
            sort: None,
            limit: None,
            offset: None,
        }
    }

    #[test]
    fn pagination_validation_enforces_public_limits() {
        assert_eq!(
            parse_bounded(None, DEFAULT_LIMIT, MAX_LIMIT, "limit").unwrap(),
            50
        );
        assert_eq!(
            parse_bounded(Some("100"), DEFAULT_LIMIT, MAX_LIMIT, "limit").unwrap(),
            100
        );
        assert!(parse_bounded(Some("0"), DEFAULT_LIMIT, MAX_LIMIT, "limit").is_err());
        assert!(parse_bounded(Some("101"), DEFAULT_LIMIT, MAX_LIMIT, "limit").is_err());
        assert_eq!(
            parse_bounded(Some("0"), 0, MAX_OFFSET, "offset").unwrap(),
            0
        );
    }

    #[test]
    fn search_validation_allows_filter_only_and_rejects_empty_and_invalid_filters() {
        assert!(build_search_request(empty_query(), 50, 0).is_err());

        let mut filtered = empty_query();
        filtered.source = Some("speaker,microphone".into());
        filtered.match_in = Some("original".into());
        filtered.sort = Some("oldest".into());
        let req = build_search_request(filtered, 50, 0).unwrap();
        assert_eq!(req.sources, vec!["speaker", "microphone"]);
        assert_eq!(req.match_in, SubtitleMatchField::Original);
        assert_eq!(req.sort, SubtitleSearchSort::Oldest);

        let mut bad_source = empty_query();
        bad_source.q = Some("hello".into());
        bad_source.source = Some("invalid".into());
        assert!(build_search_request(bad_source, 50, 0).is_err());
    }
}
