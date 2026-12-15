use axum::Json;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::db::subtitle_search::{SubtitleMatchField, SubtitleSearchRequest, SubtitleSearchSort};

use super::{ApiResult, ContentState, api_error};

const MAX_QUERY_CHARS: usize = 200;
const DEFAULT_LIMIT: u32 = 50;
const MAX_LIMIT: u32 = 100;
const MAX_OFFSET: u32 = 10_000;
const VALID_SOURCES: [&str; 5] = [
    "speaker",
    "microphone",
    "chatbox",
    "vrchat_chatbox",
    "world",
];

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
    State(state): State<ContentState>,
    Query(input): Query<SubtitleSearchQuery>,
) -> ApiResult<Json<Value>> {
    let limit = parse_bounded(input.limit.as_deref(), DEFAULT_LIMIT, MAX_LIMIT, "limit")?;
    let offset = parse_bounded(input.offset.as_deref(), 0, MAX_OFFSET, "offset")?;
    let request = build_search_request(input, limit, offset)?;
    let page = state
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
    State(state): State<ContentState>,
    Query(input): Query<SubtitleFacetsQuery>,
) -> ApiResult<Json<Value>> {
    let conversation_id = clean_opt(input.conversation_id);
    let result = state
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
) -> Result<SubtitleSearchRequest, (StatusCode, Json<Value>)> {
    let query = clean_opt(input.q);
    if let Some(ref q) = query
        && q.chars().count() > MAX_QUERY_CHARS
    {
        return Err(api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "subtitles.search.invalid_query",
            format!("Search query must contain 1 to {MAX_QUERY_CHARS} characters"),
        ));
    }
    let sources = parse_sources(input.source.as_deref())?;
    let match_in = parse_match_field(input.match_in.as_deref())?;
    let sort = parse_sort(input.sort.as_deref())?;
    let request = SubtitleSearchRequest {
        query,
        conversation_id: clean_opt(input.conversation_id),
        sources,
        language: clean_opt(input.language),
        target_language: clean_opt(input.target_language),
        match_in,
        speaker_id: clean_opt(input.speaker_id),
        speaker_query: clean_opt(input.speaker),
        from: clean_opt(input.from),
        to: clean_opt(input.to),
        sort,
        limit,
        offset,
    };
    if request.query.is_none() && !request.has_filters() {
        return Err(api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "subtitles.search.invalid_query",
            format!("Search query must contain 1 to {MAX_QUERY_CHARS} characters"),
        ));
    }
    Ok(request)
}

pub(crate) fn parse_sources(raw: Option<&str>) -> Result<Vec<String>, (StatusCode, Json<Value>)> {
    let Some(raw) = raw.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(Vec::new());
    };
    let mut sources = Vec::new();
    for part in raw.split(',') {
        let value = part.trim();
        if value.is_empty() {
            continue;
        }
        if !VALID_SOURCES.contains(&value) {
            return Err(api_error(
                StatusCode::UNPROCESSABLE_ENTITY,
                "subtitles.search.invalid_filter",
                format!("Unsupported subtitle source filter: {value}"),
            ));
        }
        if !sources.iter().any(|existing| existing == value) {
            sources.push(value.to_owned());
        }
    }
    Ok(sources)
}

pub(crate) fn parse_match_field(
    raw: Option<&str>,
) -> Result<SubtitleMatchField, (StatusCode, Json<Value>)> {
    match raw.map(str::trim).filter(|v| !v.is_empty()) {
        None | Some("all") => Ok(SubtitleMatchField::All),
        Some("original") => Ok(SubtitleMatchField::Original),
        Some("translation") => Ok(SubtitleMatchField::Translation),
        Some(other) => Err(api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "subtitles.search.invalid_filter",
            format!("Unsupported match_in filter: {other}"),
        )),
    }
}

pub(crate) fn parse_sort(
    raw: Option<&str>,
) -> Result<SubtitleSearchSort, (StatusCode, Json<Value>)> {
    match raw.map(str::trim).filter(|v| !v.is_empty()) {
        None | Some("relevance") => Ok(SubtitleSearchSort::Relevance),
        Some("newest") => Ok(SubtitleSearchSort::Newest),
        Some("oldest") => Ok(SubtitleSearchSort::Oldest),
        Some(other) => Err(api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "subtitles.search.invalid_filter",
            format!("Unsupported sort filter: {other}"),
        )),
    }
}

fn clean_opt(value: Option<String>) -> Option<String> {
    value.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
}

fn parse_bounded(
    value: Option<&str>,
    default: u32,
    max: u32,
    name: &str,
) -> Result<u32, (StatusCode, Json<Value>)> {
    match value {
        None => Ok(default),
        Some(value) => value
            .parse::<u32>()
            .ok()
            .filter(|parsed| *parsed <= max && (name != "limit" || *parsed > 0))
            .ok_or_else(|| {
                api_error(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "subtitles.search.invalid_pagination",
                    format!("{name} is outside the supported range"),
                )
            }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
