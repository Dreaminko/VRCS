//! Query tokenization, short-term normalization, and shared SQL filter generation.

use rusqlite::types::Value as SqlValue;

use super::SubtitleSearchRequest;

pub(super) const FTS_MIN_QUERY_CHARS: usize = 3;

#[derive(Debug, Default)]
pub(super) struct ParsedQuery {
    pub(super) positive: Vec<String>,
    pub(super) excluded: Vec<String>,
}

pub(super) fn normalize_short_terms(terms: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::with_capacity(terms.len());
    let mut unique = Vec::with_capacity(terms.len());
    for term in terms {
        if seen.insert(term.to_ascii_lowercase()) {
            unique.push(term);
        }
    }
    // Prefer 2-character grams first so the driving range scan is more selective.
    unique.sort_by_key(|term| std::cmp::Reverse(term.chars().count()));
    unique
}

pub(super) fn push_subtitle_filters(
    request: &SubtitleSearchRequest,
    subtitle_alias: &str,
    translation_alias: Option<&str>,
    conditions: &mut Vec<String>,
    params: &mut Vec<SqlValue>,
) {
    if let Some(conv_id) = request
        .conversation_id
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        conditions.push(format!("{subtitle_alias}.conversation_id = ?"));
        params.push(conv_id.to_owned().into());
    }
    if !request.sources.is_empty() {
        let placeholders = vec!["?"; request.sources.len()].join(", ");
        conditions.push(format!("{subtitle_alias}.source IN ({placeholders})"));
        for source in &request.sources {
            params.push(source.clone().into());
        }
    }
    if let Some(language) = request
        .language
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        conditions.push(format!(
            "{subtitle_alias}.language IS NOT NULL AND {subtitle_alias}.language COLLATE NOCASE = ?"
        ));
        params.push(language.to_owned().into());
    }
    if let Some(target_language) = request
        .target_language
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        match translation_alias {
            Some("t") => {
                conditions.push(format!(
                    "((t.id IS NOT NULL AND t.target_language COLLATE NOCASE = ?)
                      OR (t.id IS NULL AND EXISTS (
                          SELECT 1 FROM subtitle_translations AS st
                          WHERE st.subtitle_id = {subtitle_alias}.id
                            AND st.target_language COLLATE NOCASE = ?
                      )))"
                ));
                params.push(target_language.to_owned().into());
                params.push(target_language.to_owned().into());
            }
            Some(alias) => {
                conditions.push(format!("{alias}.target_language COLLATE NOCASE = ?"));
                params.push(target_language.to_owned().into());
            }
            None => {
                conditions.push(format!(
                    "{subtitle_alias}.id IN (
                        SELECT st.subtitle_id
                        FROM subtitle_translations AS st
                        WHERE st.target_language COLLATE NOCASE = ?
                    )"
                ));
                params.push(target_language.to_owned().into());
            }
        }
    }
    if let Some(speaker_id) = request
        .speaker_id
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        if let Some(name) = speaker_id
            .strip_prefix("name:")
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            conditions.push(format!(
                "{subtitle_alias}.speaker IS NOT NULL AND json_valid({subtitle_alias}.speaker)
                 AND TRIM(COALESCE(json_extract({subtitle_alias}.speaker, '$.display_name'), '')) COLLATE NOCASE = ?"
            ));
            params.push(name.to_owned().into());
        } else {
            conditions.push(format!(
                "{subtitle_alias}.id IN (
                    SELECT sp_id.id
                    FROM subtitles AS sp_id
                    WHERE sp_id.speaker IS NOT NULL
                      AND json_valid(sp_id.speaker)
                      AND json_extract(sp_id.speaker, '$.id') = ?
                    UNION
                    SELECT sp_uid.id
                    FROM subtitles AS sp_uid
                    WHERE sp_uid.speaker IS NOT NULL
                      AND json_valid(sp_uid.speaker)
                      AND json_extract(sp_uid.speaker, '$.user_id') = ?
                )"
            ));
            params.push(speaker_id.to_owned().into());
            params.push(speaker_id.to_owned().into());
        }
    }
    if let Some(speaker_query) = request
        .speaker_query
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        let pattern = like_contains(speaker_query);
        conditions.push(format!(
            "{subtitle_alias}.speaker IS NOT NULL AND json_valid({subtitle_alias}.speaker)
             AND (LOWER(COALESCE(json_extract({subtitle_alias}.speaker, '$.display_name'), '')) LIKE LOWER(?) ESCAPE '\\'
                  OR LOWER(COALESCE(json_extract({subtitle_alias}.speaker, '$.user_id'), '')) LIKE LOWER(?) ESCAPE '\\')"
        ));
        params.push(pattern.clone().into());
        params.push(pattern.into());
    }
    if let Some(from) = request
        .from
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        conditions.push(format!("{subtitle_alias}.created_at >= ?"));
        params.push(from.to_owned().into());
    }
    if let Some(to) = request
        .to
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        conditions.push(format!("{subtitle_alias}.created_at <= ?"));
        params.push(to.to_owned().into());
    }
}

pub(super) fn parse_search_tokens(query: &str) -> ParsedQuery {
    let mut parsed = ParsedQuery::default();
    let mut chars = query.chars().peekable();
    while let Some(&ch) = chars.peek() {
        if ch.is_whitespace() {
            chars.next();
            continue;
        }
        let mut excluded = false;
        if ch == '-' {
            chars.next();
            if chars.peek().is_none_or(|c| c.is_whitespace()) {
                continue;
            }
            excluded = true;
        }
        let token = if chars.peek() == Some(&'"') {
            chars.next();
            let mut phrase = String::new();
            for c in chars.by_ref() {
                if c == '"' {
                    break;
                }
                phrase.push(c);
            }
            phrase
        } else {
            let mut word = String::new();
            while let Some(&c) = chars.peek() {
                if c.is_whitespace() {
                    break;
                }
                word.push(c);
                chars.next();
            }
            word
        };
        let trimmed = token.trim();
        if trimmed.is_empty() {
            continue;
        }
        if excluded {
            parsed.excluded.push(trimmed.to_owned());
        } else {
            parsed.positive.push(trimmed.to_owned());
        }
    }
    parsed
}

pub(super) fn like_contains(value: &str) -> String {
    format!("%{}%", escape_like(value))
}

fn escape_like(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}
