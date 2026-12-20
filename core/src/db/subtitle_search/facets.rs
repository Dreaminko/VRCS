//! Subtitle search facet summary queries (speakers and languages).

use std::collections::{BTreeSet, HashMap};

use serde::Serialize;

use crate::db::Database;
use crate::error::AppResult;

const MAX_SPEAKER_FACETS: usize = 200;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SubtitleSearchSpeakerFacet {
    pub id: String,
    pub display_name: Option<String>,
    pub user_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct SubtitleSearchFacets {
    pub speakers: Vec<SubtitleSearchSpeakerFacet>,
    pub languages: Vec<String>,
}

impl Database {
    pub fn subtitle_search_facets(
        &self,
        conversation_id: Option<&str>,
    ) -> AppResult<SubtitleSearchFacets> {
        let conv = conversation_id.map(str::trim).filter(|v| !v.is_empty());
        let mut by_user_id: HashMap<String, SubtitleSearchSpeakerFacet> = HashMap::new();
        let mut by_name: HashMap<String, SubtitleSearchSpeakerFacet> = HashMap::new();
        let speaker_sql = if conv.is_some() {
            "SELECT display_name, user_id
             FROM subtitle_speaker_facets
             WHERE conversation_id = ?1
             ORDER BY last_subtitle_id DESC"
        } else {
            "SELECT display_name, user_id
             FROM subtitle_speaker_facets
             ORDER BY last_subtitle_id DESC"
        };
        let mut statement = self.conn.prepare_cached(speaker_sql)?;
        let mut rows = if let Some(cid) = conv {
            statement.query([cid])?
        } else {
            statement.query([])?
        };
        while let Some(row) = rows.next()? {
            let display_name = row.get::<_, String>(0)?.trim().to_owned();
            let display_name = (!display_name.is_empty()).then_some(display_name);
            let user_id = row.get::<_, String>(1)?.trim().to_owned();
            let user_id = (!user_id.is_empty()).then_some(user_id);
            if display_name.is_none()
                && !user_id
                    .as_deref()
                    .is_some_and(crate::models::is_vrchat_user_id)
            {
                continue;
            }
            if let Some(uid) = user_id {
                by_user_id
                    .entry(uid.clone())
                    .and_modify(|existing| {
                        if existing.display_name.is_none() {
                            existing.display_name = display_name.clone();
                        }
                    })
                    .or_insert(SubtitleSearchSpeakerFacet {
                        id: uid.clone(),
                        display_name,
                        user_id: Some(uid),
                    });
            } else if let Some(name) = display_name {
                by_name
                    .entry(name.to_lowercase())
                    .or_insert_with(|| SubtitleSearchSpeakerFacet {
                        id: format!("name:{name}"),
                        display_name: Some(name),
                        user_id: None,
                    });
            }
        }
        let known_names: std::collections::HashSet<String> = by_user_id
            .values()
            .filter_map(|speaker| speaker.display_name.as_deref().map(str::to_lowercase))
            .collect();
        let mut speakers: Vec<SubtitleSearchSpeakerFacet> = by_user_id
            .into_values()
            .chain(
                by_name
                    .into_iter()
                    .filter(|(key, _)| !known_names.contains(key))
                    .map(|(_, facet)| facet),
            )
            .collect();
        speakers.sort_by(|a, b| {
            let a_label = a
                .display_name
                .as_deref()
                .or(a.user_id.as_deref())
                .unwrap_or(&a.id);
            let b_label = b
                .display_name
                .as_deref()
                .or(b.user_id.as_deref())
                .unwrap_or(&b.id);
            a_label
                .to_lowercase()
                .cmp(&b_label.to_lowercase())
                .then_with(|| a.id.cmp(&b.id))
        });
        speakers.truncate(MAX_SPEAKER_FACETS);

        let lang_sql = if conv.is_some() {
            "SELECT language FROM subtitle_language_facets
             WHERE conversation_id = ?1"
        } else {
            "SELECT DISTINCT language FROM subtitle_language_facets"
        };
        let mut lang_stmt = self.conn.prepare_cached(lang_sql)?;
        let mut lang_rows = if let Some(cid) = conv {
            lang_stmt.query([cid])?
        } else {
            lang_stmt.query([])?
        };
        let mut lang_set = BTreeSet::new();
        while let Some(row) = lang_rows.next()? {
            let lang: String = row.get(0)?;
            let trimmed = lang.trim();
            if !trimmed.is_empty() {
                lang_set.insert(trimmed.to_owned());
            }
        }
        Ok(SubtitleSearchFacets {
            speakers,
            languages: lang_set.into_iter().collect(),
        })
    }
}
