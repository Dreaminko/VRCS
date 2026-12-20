//! Subtitle search: request/response models and top-level search orchestration.

use std::collections::HashMap;

use rusqlite::params_from_iter;
use serde::Serialize;

use super::Database;
use crate::error::AppResult;
use crate::models::Subtitle;

mod candidates;
mod facets;
mod query;
mod schema;

#[cfg(test)]
pub(crate) use facets::{SubtitleSearchFacets, SubtitleSearchSpeakerFacet};

use query::{FTS_MIN_QUERY_CHARS, normalize_short_terms, parse_search_tokens};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SubtitleMatchField {
    #[default]
    All,
    Original,
    Translation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SubtitleSearchSort {
    #[default]
    Relevance,
    Newest,
    Oldest,
}

#[derive(Debug, Clone, Default)]
pub struct SubtitleSearchRequest {
    pub query: Option<String>,
    pub conversation_id: Option<String>,
    pub sources: Vec<String>,
    pub language: Option<String>,
    pub target_language: Option<String>,
    pub match_in: SubtitleMatchField,
    pub speaker_id: Option<String>,
    pub speaker_query: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub sort: SubtitleSearchSort,
    pub limit: u32,
    pub offset: u32,
}

impl SubtitleSearchRequest {
    pub fn has_filters(&self) -> bool {
        self.conversation_id
            .as_deref()
            .is_some_and(|v| !v.trim().is_empty())
            || !self.sources.is_empty()
            || self
                .language
                .as_deref()
                .is_some_and(|v| !v.trim().is_empty())
            || self
                .target_language
                .as_deref()
                .is_some_and(|v| !v.trim().is_empty())
            || self
                .speaker_id
                .as_deref()
                .is_some_and(|v| !v.trim().is_empty())
            || self
                .speaker_query
                .as_deref()
                .is_some_and(|v| !v.trim().is_empty())
            || self.from.as_deref().is_some_and(|v| !v.trim().is_empty())
            || self.to.as_deref().is_some_and(|v| !v.trim().is_empty())
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SubtitleSearchPage {
    pub items: Vec<SubtitleSearchHit>,
    pub has_more: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct SubtitleSearchHit {
    pub subtitle: Subtitle,
    pub matched_field: &'static str,
    pub matched_text: String,
}

impl Database {
    #[cfg(test)]
    pub fn search_subtitles(
        &self,
        query: &str,
        limit: u32,
        offset: u32,
    ) -> AppResult<SubtitleSearchPage> {
        self.search_subtitles_filtered(&SubtitleSearchRequest {
            query: Some(query.to_owned()),
            limit,
            offset,
            ..Default::default()
        })
    }

    pub fn search_subtitles_filtered(
        &self,
        request: &SubtitleSearchRequest,
    ) -> AppResult<SubtitleSearchPage> {
        let parsed = request
            .query
            .as_deref()
            .map(parse_search_tokens)
            .unwrap_or_default();
        let mut long_terms = Vec::new();
        let mut short_terms = Vec::new();
        for term in parsed.positive {
            if term.chars().count() >= FTS_MIN_QUERY_CHARS {
                long_terms.push(term);
            } else {
                short_terms.push(term);
            }
        }
        let short_terms = normalize_short_terms(short_terms);

        let candidates = if long_terms.is_empty() && short_terms.is_empty() {
            self.search_filter_only_candidates(request, &parsed.excluded)?
        } else if short_terms.is_empty() {
            self.search_fts_subtitle_candidates(request, &long_terms, &parsed.excluded)?
        } else if long_terms.is_empty() {
            self.search_short_subtitle_candidates(request, &short_terms, &parsed.excluded)?
        } else {
            self.search_mixed_subtitle_candidates(
                request,
                &long_terms,
                &short_terms,
                &parsed.excluded,
            )?
        };
        let has_more = candidates.len() > request.limit as usize;
        let page: Vec<(i64, i64)> = candidates
            .into_iter()
            .take(request.limit as usize)
            .collect();
        let subtitle_ids: Vec<i64> = page.iter().map(|&(subtitle_id, _)| subtitle_id).collect();
        let mut subtitles = self.subtitles_by_ids(&subtitle_ids)?;
        let translation_ids: Vec<i64> = page
            .iter()
            .filter_map(|&(_, search_rowid)| {
                (search_rowid % 2 != 0).then_some((search_rowid - 1) / 2)
            })
            .collect();
        let mut translation_texts = self.translation_texts_by_ids(&translation_ids)?;
        let mut items = Vec::with_capacity(page.len());
        for (subtitle_id, search_rowid) in page {
            let Some(subtitle) = subtitles.remove(&subtitle_id) else {
                continue;
            };
            let (matched_field, matched_text) = if search_rowid % 2 == 0 {
                ("original", subtitle.text.clone())
            } else {
                let translation_id = (search_rowid - 1) / 2;
                let text = translation_texts.remove(&translation_id);
                ("translation", text.unwrap_or_else(|| subtitle.text.clone()))
            };
            items.push(SubtitleSearchHit {
                subtitle,
                matched_field,
                matched_text,
            });
        }
        Ok(SubtitleSearchPage { items, has_more })
    }

    fn translation_texts_by_ids(&self, ids: &[i64]) -> AppResult<HashMap<i64, String>> {
        let mut texts = HashMap::with_capacity(ids.len());
        for chunk in ids.chunks(500) {
            let placeholders = vec!["?"; chunk.len()].join(", ");
            let sql =
                format!("SELECT id, text FROM subtitle_translations WHERE id IN ({placeholders})");
            let mut statement = self.conn.prepare(&sql)?;
            let mut rows = statement.query(params_from_iter(chunk))?;
            while let Some(row) = rows.next()? {
                texts.insert(row.get(0)?, row.get(1)?);
            }
        }
        Ok(texts)
    }
}
