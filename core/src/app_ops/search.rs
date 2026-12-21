use crate::db::subtitle_search::{SubtitleMatchField, SubtitleSearchRequest, SubtitleSearchSort};

pub(crate) const MAX_QUERY_CHARS: usize = 200;
pub(crate) const DEFAULT_LIMIT: u32 = 50;
pub(crate) const MAX_LIMIT: u32 = 100;
pub(crate) const MAX_OFFSET: u32 = 10_000;
const VALID_SOURCES: [&str; 5] = [
    "speaker",
    "microphone",
    "chatbox",
    "vrchat_chatbox",
    "world",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SubtitleSearchError {
    pub(crate) code: &'static str,
    pub(crate) detail: String,
}

impl SubtitleSearchError {
    pub(crate) fn new(code: &'static str, detail: impl Into<String>) -> Self {
        Self {
            code,
            detail: detail.into(),
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct SubtitleSearchInput {
    pub(crate) query: Option<String>,
    pub(crate) conversation_id: Option<String>,
    pub(crate) sources: Vec<String>,
    pub(crate) language: Option<String>,
    pub(crate) target_language: Option<String>,
    pub(crate) match_in: Option<String>,
    pub(crate) speaker_id: Option<String>,
    pub(crate) speaker: Option<String>,
    pub(crate) from: Option<String>,
    pub(crate) to: Option<String>,
    pub(crate) sort: Option<String>,
    pub(crate) limit: u32,
    pub(crate) offset: u32,
}

pub(crate) fn validate_subtitle_search_request(
    input: SubtitleSearchInput,
) -> Result<SubtitleSearchRequest, SubtitleSearchError> {
    let query = clean_opt(input.query);
    if let Some(ref q) = query
        && q.chars().count() > MAX_QUERY_CHARS
    {
        return Err(SubtitleSearchError::new(
            "subtitles.search.invalid_query",
            format!("Search query must contain 1 to {MAX_QUERY_CHARS} characters"),
        ));
    }
    let sources = validate_sources(input.sources)?;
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
        limit: input.limit,
        offset: input.offset,
    };
    if request.query.is_none() && !request.has_filters() {
        return Err(SubtitleSearchError::new(
            "subtitles.search.invalid_query",
            format!("Search query must contain 1 to {MAX_QUERY_CHARS} characters"),
        ));
    }
    Ok(request)
}

pub(crate) fn validate_sources(
    raw: impl IntoIterator<Item = String>,
) -> Result<Vec<String>, SubtitleSearchError> {
    let mut sources = Vec::new();
    for part in raw {
        let value = part.trim();
        if value.is_empty() {
            continue;
        }
        if !VALID_SOURCES.contains(&value) {
            return Err(SubtitleSearchError::new(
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
) -> Result<SubtitleMatchField, SubtitleSearchError> {
    match raw.map(str::trim).filter(|v| !v.is_empty()) {
        None | Some("all") => Ok(SubtitleMatchField::All),
        Some("original") => Ok(SubtitleMatchField::Original),
        Some("translation") => Ok(SubtitleMatchField::Translation),
        Some(other) => Err(SubtitleSearchError::new(
            "subtitles.search.invalid_filter",
            format!("Unsupported match_in filter: {other}"),
        )),
    }
}

pub(crate) fn parse_sort(raw: Option<&str>) -> Result<SubtitleSearchSort, SubtitleSearchError> {
    match raw.map(str::trim).filter(|v| !v.is_empty()) {
        None | Some("relevance") => Ok(SubtitleSearchSort::Relevance),
        Some("newest") => Ok(SubtitleSearchSort::Newest),
        Some("oldest") => Ok(SubtitleSearchSort::Oldest),
        Some(other) => Err(SubtitleSearchError::new(
            "subtitles.search.invalid_filter",
            format!("Unsupported sort filter: {other}"),
        )),
    }
}

pub(crate) fn clean_opt(value: Option<String>) -> Option<String> {
    value.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
}
