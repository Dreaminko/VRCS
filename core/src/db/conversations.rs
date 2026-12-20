use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::ws::Utf8Bytes;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

use super::Database;
use crate::error::{AppError, AppResult};
use crate::models::{is_vrchat_user_id, now_iso8601};
use crate::room_context::{sanitize_display_name, sanitize_world_name};

pub(crate) const CONVERSATION_ICONS: [&str; 16] = [
    "message",
    "game",
    "headphones",
    "languages",
    "study",
    "users",
    "bookmark",
    "sparkles",
    "mic",
    "music",
    "video",
    "globe",
    "heart",
    "star",
    "coffee",
    "trophy",
];

pub(crate) fn canonical_conversation_icon(value: &str) -> Option<&'static str> {
    let trimmed = value.trim();
    CONVERSATION_ICONS
        .iter()
        .copied()
        .find(|icon| icon.eq_ignore_ascii_case(trimmed))
}

#[derive(Debug, Clone, Serialize)]
pub struct ConversationCatalog {
    pub conversations: Vec<Conversation>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Conversation {
    pub id: String,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub automatic_title: Option<String>,
    pub summary_title: Option<String>,
    pub summary_icon: Option<String>,
    pub title_generation_status: String,
    pub title_generation_error_code: Option<String>,
    pub summary_text: Option<String>,
    pub summary_generation_status: String,
    pub summary_generation_error_code: Option<String>,
    pub custom_title: Option<String>,
    pub icon: Option<String>,
    pub subtitle_count: u64,
    pub updated_at: String,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConversationPreviewPlayer {
    pub key: String,
    pub speaker_id: Option<String>,
    pub display_name: Option<String>,
    pub user_id: Option<String>,
    pub search_key: String,
    pub subtitle_count: u64,
    pub sources: Vec<String>,
    pub last_spoke_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConversationPreviewExcerpt {
    pub source: String,
    pub speaker_name: Option<String>,
    pub text: String,
    pub translation: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConversationPreview {
    pub conversation_id: String,
    pub players: Vec<ConversationPreviewPlayer>,
    pub total_player_count: u64,
    pub unidentified_speaker_count: u64,
    pub self_subtitle_count: u64,
    pub worlds: Vec<String>,
    pub languages: Vec<String>,
    pub recent_excerpt: Option<ConversationPreviewExcerpt>,
}

#[derive(Debug, Clone)]
pub(crate) struct TitleJob {
    pub conversation_id: String,
    pub request_id: String,
}

#[derive(Debug, Clone)]
pub(crate) struct SummaryJob {
    pub conversation_id: String,
    pub request_id: String,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum TitleRequestError {
    Empty,
    NotConfigured,
}

pub(crate) type TitleRequest = Result<(ConversationCatalog, Option<TitleJob>), TitleRequestError>;
pub(crate) type SummaryRequest =
    Result<(ConversationCatalog, Option<SummaryJob>), TitleRequestError>;

#[derive(Serialize)]
struct ConversationCatalogFrame<'a> {
    r#type: &'static str,
    catalog: &'a ConversationCatalog,
}

#[derive(Serialize)]
struct ConversationUpdatedFrame<'a> {
    r#type: &'static str,
    conversation: &'a Conversation,
}

#[derive(Serialize)]
struct ConversationDeletedFrame<'a> {
    r#type: &'static str,
    id: &'a str,
}

#[cfg(test)]
#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)]
pub(crate) enum CatalogBroadcastEvent {
    Snapshot(ConversationCatalog),
    Updated(Conversation),
    Deleted { id: String },
}

/// Pre-serialized conversation catalog WebSocket frame shared across all connected clients.
#[derive(Debug, Clone)]
pub(crate) struct CatalogBroadcast {
    pub(crate) payload: Utf8Bytes,
    #[cfg(test)]
    pub(crate) event: CatalogBroadcastEvent,
}

impl CatalogBroadcast {
    pub(crate) fn snapshot(catalog: &ConversationCatalog) -> Self {
        let payload = serde_json::to_string(&ConversationCatalogFrame {
            r#type: "conversation_catalog",
            catalog,
        })
        .expect("conversation catalog serialization");
        Self {
            payload: Utf8Bytes::from(payload),
            #[cfg(test)]
            event: CatalogBroadcastEvent::Snapshot(catalog.clone()),
        }
    }

    pub(crate) fn updated(conversation: &Conversation) -> Self {
        let payload = serde_json::to_string(&ConversationUpdatedFrame {
            r#type: "conversation_updated",
            conversation,
        })
        .expect("conversation updated serialization");
        Self {
            payload: Utf8Bytes::from(payload),
            #[cfg(test)]
            event: CatalogBroadcastEvent::Updated(conversation.clone()),
        }
    }

    pub(crate) fn deleted(id: &str) -> Self {
        let payload = serde_json::to_string(&ConversationDeletedFrame {
            r#type: "conversation_deleted",
            id,
        })
        .expect("conversation deleted serialization");
        Self {
            payload: Utf8Bytes::from(payload),
            #[cfg(test)]
            event: CatalogBroadcastEvent::Deleted { id: id.to_owned() },
        }
    }
}

impl Database {
    pub fn conversation_catalog(&self) -> AppResult<ConversationCatalog> {
        catalog(&self.conn)
    }

    pub fn conversation_by_id(&self, id: &str) -> AppResult<Option<Conversation>> {
        conversation_by_id(&self.conn, id)
    }

    pub(crate) fn subtitle_conversation_id(&self, subtitle_id: i64) -> AppResult<Option<String>> {
        let mut statement = self
            .conn
            .prepare_cached("SELECT conversation_id FROM subtitles WHERE id = ?1")?;
        Ok(statement
            .query_row(params![subtitle_id], |row| row.get(0))
            .optional()?)
    }

    #[cfg(test)]
    pub fn create_conversation(&mut self) -> AppResult<ConversationCatalog> {
        self.create_conversation_with_title(false, false)
            .map(|(catalog, _, _)| catalog)
    }

    pub(crate) fn create_conversation_with_title(
        &mut self,
        auto_generate_title: bool,
        auto_generate_summary: bool,
    ) -> AppResult<(ConversationCatalog, Option<TitleJob>, Option<SummaryJob>)> {
        let transaction = self.conn.transaction()?;
        let active = active_conversation(&transaction)?;
        let mut title_job = None;
        let mut summary_job = None;
        if active.subtitle_count > 0 {
            let now = now_iso8601();
            transaction.execute(
                "UPDATE conversations SET ended_at = ?1 WHERE id = ?2",
                params![now, active.id],
            )?;
            if auto_generate_title {
                title_job = register_title(&transaction, &active.id, false)?;
            }
            if auto_generate_summary && title_job.is_none() {
                summary_job = register_summary(&transaction, &active.id, false)?;
            }
            insert_active(&transaction, &now)?;
        }
        let result = catalog(&transaction)?;
        transaction.commit()?;
        Ok((result, title_job, summary_job))
    }

    pub(crate) fn request_conversation_title(
        &mut self,
        id: &str,
        regenerate: bool,
        configured: bool,
    ) -> AppResult<Option<TitleRequest>> {
        let transaction = self.conn.transaction()?;
        let state = transaction
            .query_row(
                "SELECT ended_at IS NOT NULL, custom_title IS NOT NULL, summary_title IS NOT NULL,
                    title_generation_status IN ('pending', 'running'),
                    EXISTS(SELECT 1 FROM subtitles WHERE conversation_id = ?1
                        AND source <> 'world' AND trim(text, char(9, 10, 13, 32)) <> '')
             FROM conversations WHERE id = ?1",
                [id],
                |row| {
                    Ok((
                        row.get::<_, bool>(0)?,
                        row.get::<_, bool>(1)?,
                        row.get::<_, bool>(2)?,
                        row.get::<_, bool>(3)?,
                        row.get::<_, bool>(4)?,
                    ))
                },
            )
            .optional()?;
        let Some((ended, custom, ready, busy, has_text)) = state else {
            return Ok(None);
        };
        if !ended || custom {
            return Err(AppError::Conflict(
                "End the conversation and clear its custom title first".into(),
            ));
        }
        let job = if busy || (ready && !regenerate) {
            None
        } else {
            if !has_text {
                return Ok(Some(Err(TitleRequestError::Empty)));
            }
            if !configured {
                return Ok(Some(Err(TitleRequestError::NotConfigured)));
            }
            register_title(&transaction, id, regenerate)?
        };
        let catalog = catalog(&transaction)?;
        transaction.commit()?;
        Ok(Some(Ok((catalog, job))))
    }

    pub(crate) fn start_conversation_title(&self, job: &TitleJob) -> AppResult<bool> {
        Ok(self.conn.execute(
            "UPDATE conversations SET title_generation_status = 'running'
             WHERE id = ?1 AND title_generation_request_id = ?2
               AND title_generation_status = 'pending' AND ended_at IS NOT NULL",
            params![job.conversation_id, job.request_id],
        )? > 0)
    }

    pub(crate) fn finish_conversation_title(
        &self,
        job: &TitleJob,
        result: Result<(&str, Option<&str>, Option<&str>), &str>,
    ) -> AppResult<bool> {
        let (title, icon, summary, status, error) = match result {
            Ok((title, icon, summary)) => (
                Some(title),
                icon.and_then(canonical_conversation_icon),
                summary,
                "ready",
                None,
            ),
            Err(error) => (None, None, None, "failed", Some(error)),
        };
        Ok(self.conn.execute(
            "UPDATE conversations SET summary_title = COALESCE(?3, summary_title),
                 summary_icon = COALESCE(?4, summary_icon),
                 title_generation_status = ?5, title_generation_error_code = ?6,
                 title_generation_request_id = NULL,
                 summary_text = CASE
                     WHEN ?7 IS NOT NULL AND summary_generation_status NOT IN ('pending', 'running')
                     THEN ?7 ELSE summary_text END,
                 summary_generation_status = CASE
                     WHEN ?7 IS NOT NULL AND summary_generation_status NOT IN ('pending', 'running')
                     THEN 'ready' ELSE summary_generation_status END,
                 summary_generation_error_code = CASE
                     WHEN ?7 IS NOT NULL AND summary_generation_status NOT IN ('pending', 'running')
                     THEN NULL ELSE summary_generation_error_code END
             WHERE id = ?1 AND title_generation_request_id = ?2
               AND title_generation_status IN ('pending', 'running') AND ended_at IS NOT NULL",
            params![
                job.conversation_id,
                job.request_id,
                title,
                icon,
                status,
                error,
                summary
            ],
        )? > 0)
    }

    pub(crate) fn request_conversation_summary(
        &mut self,
        id: &str,
        regenerate: bool,
        configured: bool,
    ) -> AppResult<Option<SummaryRequest>> {
        let transaction = self.conn.transaction()?;
        let state = transaction
            .query_row(
                "SELECT summary_text IS NOT NULL,
                    summary_generation_status IN ('pending', 'running'),
                    EXISTS(SELECT 1 FROM subtitles WHERE conversation_id = ?1
                        AND source <> 'world' AND trim(text, char(9, 10, 13, 32)) <> '')
                 FROM conversations WHERE id = ?1",
                [id],
                |row| {
                    Ok((
                        row.get::<_, bool>(0)?,
                        row.get::<_, bool>(1)?,
                        row.get::<_, bool>(2)?,
                    ))
                },
            )
            .optional()?;
        let Some((ready, busy, has_text)) = state else {
            return Ok(None);
        };
        let job = if busy || (ready && !regenerate) {
            None
        } else {
            if !has_text {
                return Ok(Some(Err(TitleRequestError::Empty)));
            }
            if !configured {
                return Ok(Some(Err(TitleRequestError::NotConfigured)));
            }
            register_summary(&transaction, id, regenerate)?
        };
        let catalog = catalog(&transaction)?;
        transaction.commit()?;
        Ok(Some(Ok((catalog, job))))
    }

    pub(crate) fn start_conversation_summary(&self, job: &SummaryJob) -> AppResult<bool> {
        Ok(self.conn.execute(
            "UPDATE conversations SET summary_generation_status = 'running'
             WHERE id = ?1 AND summary_generation_request_id = ?2
               AND summary_generation_status = 'pending'",
            params![job.conversation_id, job.request_id],
        )? > 0)
    }

    pub(crate) fn finish_conversation_summary(
        &self,
        job: &SummaryJob,
        result: Result<&str, &str>,
    ) -> AppResult<bool> {
        let (summary, status, error) = match result {
            Ok(summary) => (Some(summary), "ready", None),
            Err(error) => (None, "failed", Some(error)),
        };
        Ok(self.conn.execute(
            "UPDATE conversations SET summary_text = COALESCE(?3, summary_text),
                 summary_generation_status = ?4,
                 summary_generation_error_code = ?5,
                 summary_generation_request_id = NULL
             WHERE id = ?1 AND summary_generation_request_id = ?2
               AND summary_generation_status IN ('pending', 'running')",
            params![job.conversation_id, job.request_id, summary, status, error],
        )? > 0)
    }

    pub(crate) fn cancel_conversation_title(&self, job: &TitleJob) -> AppResult<()> {
        self.conn.execute(
            "UPDATE conversations SET title_generation_status = CASE WHEN summary_title IS NULL THEN 'idle' ELSE 'ready' END,
                 title_generation_request_id = NULL, title_generation_error_code = NULL
             WHERE id = ?1 AND title_generation_request_id = ?2 AND title_generation_status = 'pending'",
            params![job.conversation_id, job.request_id],
        )?;
        Ok(())
    }

    pub(crate) fn cancel_conversation_summary(&self, job: &SummaryJob) -> AppResult<()> {
        self.conn.execute(
            "UPDATE conversations SET summary_generation_status = CASE WHEN summary_text IS NULL THEN 'idle' ELSE 'ready' END,
                 summary_generation_request_id = NULL, summary_generation_error_code = NULL
             WHERE id = ?1 AND summary_generation_request_id = ?2 AND summary_generation_status = 'pending'",
            params![job.conversation_id, job.request_id],
        )?;
        Ok(())
    }

    pub(crate) fn conversation_title_input(
        &self,
        id: &str,
        include_player_names: bool,
    ) -> AppResult<String> {
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM subtitles WHERE conversation_id = ?1
                AND source <> 'world' AND trim(text, char(9, 10, 13, 32)) <> ''",
            [id],
            |row| row.get(0),
        )?;
        if count == 0 {
            return Ok(String::new());
        }
        let samples = count.min(200);
        let line_budget = 24_000 / samples as usize;
        let mut statement = self.conn.prepare_cached(
            "WITH RECURSIVE samples(n) AS (
                 VALUES(0) UNION ALL SELECT n + 1 FROM samples WHERE n + 1 < ?2
             ), ranked AS (
                 SELECT id, ROW_NUMBER() OVER (ORDER BY id) - 1 AS rank
                 FROM subtitles WHERE conversation_id = ?1
                   AND source <> 'world' AND trim(text, char(9, 10, 13, 32)) <> ''
             )
             SELECT substr(s.source, 1, 16),
                    CASE WHEN json_valid(s.speaker) AND json_type(s.speaker, '$.index') = 'integer'
                              AND json_extract(s.speaker, '$.index') >= 0
                         THEN json_extract(s.speaker, '$.index') END,
                    CASE WHEN json_valid(s.speaker)
                         THEN json_extract(s.speaker, '$.display_name') END,
                    substr(s.text, 1, ?4)
             FROM subtitles AS s JOIN ranked AS r ON r.id = s.id
             WHERE r.rank IN (SELECT n * (?3 - 1) / max(?2 - 1, 1) FROM samples)
             ORDER BY s.id",
        )?;
        let rows = statement.query_map(params![id, samples, count, line_budget], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<u64>>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?;
        let mut input = String::new();
        for row in rows {
            let (source, speaker, display_name, text) = row?;
            if text.trim().is_empty() {
                continue;
            }
            let source = source.split_whitespace().collect::<Vec<_>>().join(" ");
            let label = include_player_names
                .then(|| display_name.as_deref().and_then(sanitize_display_name))
                .flatten()
                .map(|name| format!(" {name}"))
                .or_else(|| speaker.map(|index| format!(" speaker-{}", index.saturating_add(1))))
                .unwrap_or_default();
            let prefix = format!("[{source}{label}] ");
            let text_budget = line_budget.saturating_sub(prefix.chars().count() + 1);
            input.push_str(&prefix);
            input.extend(text.chars().take(text_budget));
            input.push('\n');
        }
        Ok(input)
    }

    pub fn conversation_preview(&self, id: &str) -> AppResult<Option<ConversationPreview>> {
        let exists = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM conversations WHERE id = ?1)",
            [id],
            |row| row.get::<_, bool>(0),
        )?;
        if !exists {
            return Ok(None);
        }

        let mut by_user_id: HashMap<String, ConversationPreviewPlayer> = HashMap::new();
        let mut by_name: HashMap<String, ConversationPreviewPlayer> = HashMap::new();
        let mut unidentified_ids: HashSet<String> = HashSet::new();
        let mut self_subtitle_count: u64 = 0;
        let mut worlds = Vec::new();
        let mut seen_worlds = HashSet::new();
        let mut languages = Vec::new();
        let mut seen_languages = HashSet::new();

        {
            let mut stmt = self.conn.prepare_cached(
                "SELECT source,
                        speaker,
                        created_at,
                        language,
                        CASE WHEN source = 'world' THEN text ELSE NULL END
                 FROM subtitles
                 WHERE conversation_id = ?1
                 ORDER BY id ASC",
            )?;
            let mut rows = stmt.query([id])?;
            while let Some(row) = rows.next()? {
                let source = text_column(row, 0)?;
                if source == "world" {
                    if worlds.len() < 100
                        && let Some(raw) = optional_text_column(row, 4)?
                        && let Some(world) = sanitize_world_name(raw)
                        && seen_worlds.insert(world.clone())
                    {
                        worlds.push(world);
                    }
                    continue;
                }

                if languages.len() < 10
                    && let Some(language) = optional_text_column(row, 3)?
                    && !language.trim().is_empty()
                    && !seen_languages.contains(language)
                {
                    let owned = language.to_owned();
                    seen_languages.insert(owned.clone());
                    languages.push(owned);
                }

                if matches!(source, "microphone" | "chatbox") {
                    self_subtitle_count += 1;
                    continue;
                }
                if !matches!(source, "speaker" | "vrchat_chatbox") {
                    continue;
                }

                let parsed_speaker = parse_preview_speaker(optional_text_column(row, 1)?);
                let speaker_id = parsed_speaker
                    .id
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty());
                let display_name = parsed_speaker
                    .display_name
                    .as_deref()
                    .and_then(sanitize_display_name);
                let user_id = parsed_speaker
                    .user_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| is_vrchat_user_id(value));

                if display_name.is_none() && user_id.is_none() {
                    let unidentified_key = speaker_id.unwrap_or("other:unidentified");
                    if !unidentified_ids.contains(unidentified_key) {
                        unidentified_ids.insert(unidentified_key.to_owned());
                    }
                    continue;
                }

                let created_at = text_column(row, 2)?;

                if let Some(uid) = user_id {
                    let entry = if let Some(existing) = by_user_id.get_mut(uid) {
                        existing
                    } else {
                        by_user_id.entry(uid.to_owned()).or_insert_with(|| {
                            ConversationPreviewPlayer {
                                key: uid.to_owned(),
                                speaker_id: speaker_id.map(str::to_owned),
                                display_name: display_name.clone(),
                                user_id: Some(uid.to_owned()),
                                search_key: uid.to_owned(),
                                subtitle_count: 0,
                                sources: Vec::new(),
                                last_spoke_at: created_at.to_owned(),
                            }
                        })
                    };
                    entry.subtitle_count += 1;
                    if !entry.sources.iter().any(|existing| existing == source) {
                        entry.sources.push(source.to_owned());
                    }
                    entry.last_spoke_at.clear();
                    entry.last_spoke_at.push_str(created_at);
                    if display_name.is_some() {
                        entry.display_name = display_name;
                    }
                    if let Some(sid) = speaker_id {
                        entry.speaker_id = Some(sid.to_owned());
                    }
                } else if let Some(name) = display_name {
                    let entry = by_name.entry(name.to_lowercase()).or_insert_with(|| {
                        ConversationPreviewPlayer {
                            key: format!("name:{name}"),
                            speaker_id: speaker_id.map(str::to_owned),
                            display_name: Some(name.clone()),
                            user_id: None,
                            search_key: format!("name:{name}"),
                            subtitle_count: 0,
                            sources: Vec::new(),
                            last_spoke_at: created_at.to_owned(),
                        }
                    });
                    entry.subtitle_count += 1;
                    if !entry.sources.iter().any(|existing| existing == source) {
                        entry.sources.push(source.to_owned());
                    }
                    entry.last_spoke_at.clear();
                    entry.last_spoke_at.push_str(created_at);
                    if let Some(sid) = speaker_id {
                        entry.speaker_id = Some(sid.to_owned());
                    }
                }
            }
        }

        let name_to_uid: HashMap<String, String> = by_user_id
            .iter()
            .filter_map(|(uid, player)| {
                player
                    .display_name
                    .as_deref()
                    .map(|name| (name.to_lowercase(), uid.clone()))
            })
            .collect();
        let mut remaining_named = Vec::new();
        for (lower_name, named) in by_name {
            if let Some(uid) = name_to_uid.get(&lower_name)
                && let Some(target) = by_user_id.get_mut(uid)
            {
                target.subtitle_count += named.subtitle_count;
                for source in named.sources {
                    if !target.sources.contains(&source) {
                        target.sources.push(source);
                    }
                }
                if named.last_spoke_at > target.last_spoke_at {
                    target.last_spoke_at = named.last_spoke_at;
                    if named.speaker_id.is_some() {
                        target.speaker_id = named.speaker_id;
                    }
                }
            } else {
                remaining_named.push(named);
            }
        }

        let mut players: Vec<ConversationPreviewPlayer> =
            by_user_id.into_values().chain(remaining_named).collect();
        players.sort_by(|left, right| {
            right
                .subtitle_count
                .cmp(&left.subtitle_count)
                .then_with(|| right.last_spoke_at.cmp(&left.last_spoke_at))
                .then_with(|| {
                    left.display_name
                        .as_deref()
                        .unwrap_or(&left.key)
                        .to_lowercase()
                        .cmp(
                            &right
                                .display_name
                                .as_deref()
                                .unwrap_or(&right.key)
                                .to_lowercase(),
                        )
                })
        });
        let total_player_count = players.len() as u64;
        players.truncate(200);

        let recent_excerpt = self
            .conn
            .query_row(
                "SELECT s.source,
                        CASE WHEN json_valid(s.speaker) THEN json_extract(s.speaker, '$.display_name') END,
                        s.text,
                        (SELECT t.text FROM subtitle_translations t
                         WHERE t.subtitle_id = s.id ORDER BY t.id ASC LIMIT 1)
                 FROM subtitles s
                 WHERE s.conversation_id = ?1
                   AND s.source <> 'world'
                   AND trim(s.text, char(9, 10, 13, 32)) <> ''
                 ORDER BY s.id DESC
                 LIMIT 1",
                [id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Option<String>>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, Option<String>>(3)?,
                    ))
                },
            )
            .optional()?
            .map(|(source, speaker_name, text, translation)| ConversationPreviewExcerpt {
                source,
                speaker_name: speaker_name.as_deref().and_then(sanitize_display_name),
                text: truncate_excerpt(&text, 160),
                translation: translation
                    .map(|value| truncate_excerpt(&value, 160))
                    .filter(|value| !value.is_empty()),
            });

        Ok(Some(ConversationPreview {
            conversation_id: id.to_owned(),
            players,
            total_player_count,
            unidentified_speaker_count: unidentified_ids.len() as u64,
            self_subtitle_count,
            worlds,
            languages,
            recent_excerpt,
        }))
    }

    pub fn update_conversation(
        &mut self,
        id: &str,
        custom_title: Option<Option<&str>>,
        icon: Option<Option<&str>>,
    ) -> AppResult<Option<ConversationCatalog>> {
        let transaction = self.conn.transaction()?;
        let updated = transaction.execute(
            "UPDATE conversations
             SET custom_title = CASE WHEN ?1 THEN ?2 ELSE custom_title END,
                 icon = CASE WHEN ?3 THEN ?4 ELSE icon END
             WHERE id = ?5",
            params![
                custom_title.is_some(),
                custom_title.flatten(),
                icon.is_some(),
                icon.flatten(),
                id
            ],
        )?;
        if updated == 0 {
            return Ok(None);
        }
        let result = catalog(&transaction)?;
        transaction.commit()?;
        Ok(Some(result))
    }

    pub fn delete_conversation(&mut self, id: &str) -> AppResult<Option<ConversationCatalog>> {
        let transaction = self.conn.transaction()?;
        let was_active = transaction
            .query_row(
                "SELECT ended_at IS NULL FROM conversations WHERE id = ?1",
                [id],
                |row| row.get::<_, bool>(0),
            )
            .optional()?;
        let Some(was_active) = was_active else {
            return Ok(None);
        };
        transaction.execute("DELETE FROM conversations WHERE id = ?1", [id])?;
        if was_active {
            insert_active(&transaction, &now_iso8601())?;
        }
        let result = catalog(&transaction)?;
        transaction.commit()?;
        self.cached_subtitle_bytes.set(None);
        self.pending_subtitle_bytes.set(0);
        self.invalidate_exact_subtitle_bytes();
        Ok(Some(result))
    }
}

pub(crate) fn publish_catalog(
    sender: &broadcast::Sender<CatalogBroadcast>,
    catalog: &ConversationCatalog,
) {
    if sender.receiver_count() == 0 {
        return;
    }
    let _ = sender.send(CatalogBroadcast::snapshot(catalog));
}

pub(crate) fn publish_latest_catalog(
    database: &Database,
    sender: &broadcast::Sender<CatalogBroadcast>,
) {
    if sender.receiver_count() == 0 {
        return;
    }
    match database.conversation_catalog() {
        Ok(catalog) => publish_catalog(sender, &catalog),
        Err(error) => tracing::warn!(%error, "conversation catalog could not be published"),
    }
}

pub(crate) fn publish_conversation_updated(
    sender: &broadcast::Sender<CatalogBroadcast>,
    conversation: &Conversation,
) {
    if sender.receiver_count() == 0 {
        return;
    }
    let _ = sender.send(CatalogBroadcast::updated(conversation));
}

pub(crate) fn publish_conversation_deleted(sender: &broadcast::Sender<CatalogBroadcast>, id: &str) {
    if sender.receiver_count() == 0 {
        return;
    }
    let _ = sender.send(CatalogBroadcast::deleted(id));
}

pub(crate) fn publish_conversation_delta(
    database: &Database,
    sender: &broadcast::Sender<CatalogBroadcast>,
    id: &str,
) {
    if sender.receiver_count() == 0 {
        return;
    }
    match database.conversation_by_id(id) {
        Ok(Some(conversation)) => publish_conversation_updated(sender, &conversation),
        Ok(None) => publish_conversation_deleted(sender, id),
        Err(error) => {
            tracing::warn!(%error, conversation_id = id, "conversation delta could not be published")
        }
    }
}

const CATALOG_REFRESH_DELAY: Duration = Duration::from_millis(250);

#[derive(Default)]
struct PendingCatalogRefresh {
    scheduled: bool,
    full_snapshot: bool,
    dirty_ids: HashSet<String>,
}

/// Coalesces catalog refreshes so realtime writes query only dirty conversation rows.
#[derive(Clone)]
pub(crate) struct CatalogRefresh {
    database: Arc<Mutex<Database>>,
    sender: broadcast::Sender<CatalogBroadcast>,
    pending: Arc<Mutex<PendingCatalogRefresh>>,
}

impl CatalogRefresh {
    pub(crate) fn new(
        database: Arc<Mutex<Database>>,
        sender: broadcast::Sender<CatalogBroadcast>,
    ) -> Self {
        Self {
            database,
            sender,
            pending: Arc::default(),
        }
    }

    pub(crate) fn sender(&self) -> &broadcast::Sender<CatalogBroadcast> {
        &self.sender
    }

    pub(crate) fn request_conversation(&self, id: impl Into<String>) {
        let should_spawn = {
            let Ok(mut pending) = self.pending.lock() else {
                tracing::warn!("conversation catalog refresh lock is unavailable");
                return;
            };
            if !pending.full_snapshot {
                pending.dirty_ids.insert(id.into());
            }
            let was_scheduled = pending.scheduled;
            pending.scheduled = true;
            !was_scheduled
        };
        if should_spawn {
            self.spawn_flush();
        }
    }

    pub(crate) fn request_full(&self) {
        let should_spawn = {
            let Ok(mut pending) = self.pending.lock() else {
                tracing::warn!("conversation catalog refresh lock is unavailable");
                return;
            };
            pending.full_snapshot = true;
            pending.dirty_ids.clear();
            let was_scheduled = pending.scheduled;
            pending.scheduled = true;
            !was_scheduled
        };
        if should_spawn {
            self.spawn_flush();
        }
    }

    fn spawn_flush(&self) {
        let refresh = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(CATALOG_REFRESH_DELAY).await;
            let _ = tokio::task::spawn_blocking(move || {
                // Drain pending state first so a write committed during this flush schedules another.
                let (full_snapshot, dirty_ids) = {
                    let Ok(mut pending) = refresh.pending.lock() else {
                        tracing::warn!("conversation catalog refresh lock is unavailable");
                        return;
                    };
                    pending.scheduled = false;
                    let full = pending.full_snapshot;
                    pending.full_snapshot = false;
                    let ids = std::mem::take(&mut pending.dirty_ids);
                    (full, ids)
                };
                if refresh.sender.receiver_count() == 0 {
                    return;
                }
                match refresh.database.lock() {
                    Ok(database) => {
                        if full_snapshot {
                            publish_latest_catalog(&database, &refresh.sender);
                        } else {
                            for id in dirty_ids {
                                publish_conversation_delta(&database, &refresh.sender, &id);
                            }
                        }
                    }
                    Err(_) => tracing::warn!("conversation catalog database lock is unavailable"),
                }
            })
            .await;
        });
    }
}

pub(super) fn initialize_conversations(conn: &Connection) -> AppResult<()> {
    let active_count = conn.query_row(
        "SELECT COUNT(*) FROM conversations WHERE ended_at IS NULL",
        [],
        |row| row.get::<_, u64>(0),
    )?;
    if active_count == 0 {
        insert_active(conn, &now_iso8601())?;
    }
    Ok(())
}

pub(super) fn active_conversation_title_state(conn: &Connection) -> AppResult<(String, bool)> {
    Ok(conn.query_row(
        "SELECT id, automatic_title IS NULL FROM conversations WHERE ended_at IS NULL",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?)
}

pub(super) fn reset_after_history_clear(conn: &Connection) -> AppResult<()> {
    conn.execute("DELETE FROM conversations WHERE ended_at IS NOT NULL", [])?;
    initialize_conversations(conn)?;
    conn.execute(
        "UPDATE conversations
         SET automatic_title = NULL, updated_at = started_at, subtitle_count = 0,
             summary_text = NULL, summary_generation_status = 'idle',
             summary_generation_error_code = NULL, summary_generation_request_id = NULL
         WHERE ended_at IS NULL",
        [],
    )?;
    Ok(())
}

pub(super) fn cleanup_empty_ended(conn: &Connection) -> AppResult<()> {
    conn.execute(
        "DELETE FROM conversations
         WHERE ended_at IS NOT NULL AND subtitle_count = 0",
        [],
    )?;
    Ok(())
}

pub(super) fn automatic_title(text: &str) -> Option<String> {
    let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let title = normalized.chars().take(14).collect::<String>();
    (!title.is_empty()).then_some(title)
}

pub(super) fn new_public_id(prefix: &str) -> String {
    format!("{prefix}-{}", uuid::Uuid::new_v4().simple())
}

fn active_conversation(conn: &Connection) -> AppResult<ActiveConversation> {
    let mut statement =
        conn.prepare_cached("SELECT id, subtitle_count FROM conversations WHERE ended_at IS NULL")?;
    Ok(statement.query_row([], |row| {
        Ok(ActiveConversation {
            id: row.get(0)?,
            subtitle_count: row.get(1)?,
        })
    })?)
}

pub(super) fn insert_active(conn: &Connection, started_at: &str) -> AppResult<String> {
    let id = new_public_id("conversation");
    conn.execute(
        "INSERT INTO conversations(
            id, started_at, ended_at, automatic_title, custom_title, icon,
            updated_at, provisional
         ) VALUES (?1, ?2, NULL, NULL, NULL, NULL, ?2, 0)",
        params![id, started_at],
    )?;
    Ok(id)
}

fn conversation_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Conversation> {
    Ok(Conversation {
        id: row.get(0)?,
        started_at: row.get(1)?,
        ended_at: row.get(2)?,
        automatic_title: row.get(3)?,
        custom_title: row.get(4)?,
        icon: row.get(5)?,
        subtitle_count: row.get(6)?,
        updated_at: row.get(7)?,
        active: row.get(8)?,
        summary_title: row.get(9)?,
        summary_icon: row.get(12)?,
        title_generation_status: row.get(10)?,
        title_generation_error_code: row.get(11)?,
        summary_text: row.get(13)?,
        summary_generation_status: row.get(14)?,
        summary_generation_error_code: row.get(15)?,
    })
}

fn conversation_by_id(conn: &Connection, id: &str) -> AppResult<Option<Conversation>> {
    let mut statement = conn.prepare_cached(
        "SELECT id, started_at, ended_at, automatic_title, custom_title,
                icon, subtitle_count, updated_at,
                ended_at IS NULL, summary_title, title_generation_status,
                title_generation_error_code, summary_icon,
                summary_text, summary_generation_status, summary_generation_error_code
         FROM conversations
         WHERE id = ?1",
    )?;
    Ok(statement
        .query_row([id], conversation_from_row)
        .optional()?)
}

fn catalog(conn: &Connection) -> AppResult<ConversationCatalog> {
    let mut statement = conn.prepare_cached(
        "SELECT id, started_at, ended_at, automatic_title, custom_title,
                icon, subtitle_count, updated_at,
                ended_at IS NULL, summary_title, title_generation_status,
                title_generation_error_code, summary_icon,
                summary_text, summary_generation_status, summary_generation_error_code
         FROM conversations
         ORDER BY started_at DESC, rowid DESC",
    )?;
    let conversations = statement
        .query_map([], conversation_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ConversationCatalog { conversations })
}

fn register_title(conn: &Connection, id: &str, regenerate: bool) -> AppResult<Option<TitleJob>> {
    let request_id = new_public_id("title");
    let updated = conn.execute(
        "UPDATE conversations SET title_generation_status = 'pending',
             title_generation_error_code = NULL, title_generation_request_id = ?2
         WHERE id = ?1 AND ended_at IS NOT NULL AND custom_title IS NULL
           AND (summary_title IS NULL OR ?3)
           AND title_generation_status NOT IN ('pending', 'running')
           AND EXISTS(SELECT 1 FROM subtitles WHERE conversation_id = ?1
               AND source <> 'world' AND trim(text, char(9, 10, 13, 32)) <> '')",
        params![id, request_id, regenerate],
    )?;
    Ok((updated > 0).then(|| TitleJob {
        conversation_id: id.into(),
        request_id,
    }))
}

fn register_summary(
    conn: &Connection,
    id: &str,
    regenerate: bool,
) -> AppResult<Option<SummaryJob>> {
    let request_id = new_public_id("summary");
    let updated = conn.execute(
        "UPDATE conversations SET summary_generation_status = 'pending',
             summary_generation_error_code = NULL, summary_generation_request_id = ?2
         WHERE id = ?1
           AND (summary_text IS NULL OR ?3)
           AND summary_generation_status NOT IN ('pending', 'running')
           AND EXISTS(SELECT 1 FROM subtitles WHERE conversation_id = ?1
               AND source <> 'world' AND trim(text, char(9, 10, 13, 32)) <> '')",
        params![id, request_id, regenerate],
    )?;
    Ok((updated > 0).then(|| SummaryJob {
        conversation_id: id.into(),
        request_id,
    }))
}

#[derive(Default, Deserialize)]
struct PreviewSpeakerFields<'a> {
    #[serde(default, borrow, deserialize_with = "deserialize_optional_cow")]
    id: Option<Cow<'a, str>>,
    #[serde(default, borrow, deserialize_with = "deserialize_optional_cow")]
    display_name: Option<Cow<'a, str>>,
    #[serde(default, borrow, deserialize_with = "deserialize_optional_cow")]
    user_id: Option<Cow<'a, str>>,
}

fn parse_preview_speaker(raw: Option<&str>) -> PreviewSpeakerFields<'_> {
    raw.and_then(|json| serde_json::from_str::<PreviewSpeakerFields<'_>>(json).ok())
        .unwrap_or_default()
}

fn deserialize_optional_cow<'de, D>(deserializer: D) -> Result<Option<Cow<'de, str>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    struct OptionalCowVisitor;

    impl<'de> serde::de::Visitor<'de> for OptionalCowVisitor {
        type Value = Option<Cow<'de, str>>;

        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("an optional string")
        }

        fn visit_borrowed_str<E>(self, value: &'de str) -> Result<Self::Value, E> {
            Ok(Some(Cow::Borrowed(value)))
        }

        fn visit_str<E>(self, value: &str) -> Result<Self::Value, E> {
            Ok(Some(Cow::Owned(value.to_owned())))
        }

        fn visit_string<E>(self, value: String) -> Result<Self::Value, E> {
            Ok(Some(Cow::Owned(value)))
        }

        fn visit_none<E>(self) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_unit<E>(self) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_bool<E>(self, _: bool) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_i64<E>(self, _: i64) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_u64<E>(self, _: u64) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_f64<E>(self, _: f64) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
        where
            A: serde::de::SeqAccess<'de>,
        {
            while seq.next_element::<serde::de::IgnoredAny>()?.is_some() {}
            Ok(None)
        }

        fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
        where
            A: serde::de::MapAccess<'de>,
        {
            while map
                .next_entry::<serde::de::IgnoredAny, serde::de::IgnoredAny>()?
                .is_some()
            {}
            Ok(None)
        }
    }

    deserializer.deserialize_any(OptionalCowVisitor)
}

fn text_column<'a>(row: &'a rusqlite::Row<'_>, index: usize) -> rusqlite::Result<&'a str> {
    row.get_ref(index)?.as_str().map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(index, rusqlite::types::Type::Text, Box::new(err))
    })
}

fn optional_text_column<'a>(
    row: &'a rusqlite::Row<'_>,
    index: usize,
) -> rusqlite::Result<Option<&'a str>> {
    row.get_ref(index)?.as_str_or_null().map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(index, rusqlite::types::Type::Text, Box::new(err))
    })
}

fn truncate_excerpt(raw: &str, max_chars: usize) -> String {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = collapsed.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

struct ActiveConversation {
    id: String,
    subtitle_count: u64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Subtitle;
    use std::path::Path;

    fn sample_subtitle(text: &str) -> Subtitle {
        Subtitle {
            id: None,
            conversation_id: None,
            text: text.into(),
            speaker: None,
            language: Some("en".into()),
            started_at: None,
            ended_at: None,
            source: "microphone".into(),
            created_at: now_iso8601(),
            translations: Vec::new(),
        }
    }

    #[tokio::test]
    async fn catalog_refresh_coalesces_dirty_id_into_single_updated_delta() {
        let mut db = Database::open(Path::new(":memory:")).unwrap();
        // Seed a historical conversation plus an active conversation.
        let _ = db
            .add_subtitle(&sample_subtitle("historical line"))
            .unwrap();
        let catalog = db.create_conversation().unwrap();
        let historical_id = catalog
            .conversations
            .iter()
            .find(|c| !c.active)
            .unwrap()
            .id
            .clone();
        let active_id = catalog
            .conversations
            .iter()
            .find(|c| c.active)
            .unwrap()
            .id
            .clone();

        let shared_db = Arc::new(Mutex::new(db));
        let (tx, mut rx) = broadcast::channel(16);
        let refresh = CatalogRefresh::new(Arc::clone(&shared_db), tx);

        // Write multiple subtitles to the active conversation within one 250ms window.
        for line in ["first", "second", "third"] {
            let saved = shared_db
                .lock()
                .unwrap()
                .add_subtitle(&sample_subtitle(line))
                .unwrap();
            refresh.request_conversation(saved.conversation_id.unwrap());
        }

        let frame = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("coalesced delta frame")
            .unwrap();
        let json: serde_json::Value = serde_json::from_str(frame.payload.as_str()).unwrap();
        assert_eq!(json["type"], "conversation_updated");
        assert_eq!(json["conversation"]["id"], active_id);
        assert_eq!(json["conversation"]["subtitle_count"], 3);
        assert!(
            !frame.payload.as_str().contains(&historical_id),
            "delta payload must not include unrelated historical conversations"
        );
        assert!(matches!(
            frame.event,
            CatalogBroadcastEvent::Updated(ref c) if c.id == active_id && c.subtitle_count == 3
        ));
    }

    #[tokio::test]
    async fn catalog_refresh_emits_deleted_delta_for_missing_id_and_full_snapshot_when_requested() {
        let mut db = Database::open(Path::new(":memory:")).unwrap();
        let _ = db.add_subtitle(&sample_subtitle("history")).unwrap();
        let catalog = db.create_conversation().unwrap();
        let historical_id = catalog
            .conversations
            .iter()
            .find(|c| !c.active)
            .unwrap()
            .id
            .clone();
        assert!(db.conversation_by_id(&historical_id).unwrap().is_some());
        db.delete_conversation(&historical_id).unwrap();
        assert!(db.conversation_by_id(&historical_id).unwrap().is_none());

        let shared_db = Arc::new(Mutex::new(db));
        let (tx, mut rx) = broadcast::channel(16);
        let refresh = CatalogRefresh::new(Arc::clone(&shared_db), tx);

        refresh.request_conversation(historical_id.clone());
        let deleted = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("deleted delta frame")
            .unwrap();
        let json: serde_json::Value = serde_json::from_str(deleted.payload.as_str()).unwrap();
        assert_eq!(json["type"], "conversation_deleted");
        assert_eq!(json["id"], historical_id);
        assert!(matches!(
            deleted.event,
            CatalogBroadcastEvent::Deleted { ref id } if id == &historical_id
        ));

        // request_full supersedes dirty IDs and emits a full conversation_catalog snapshot.
        refresh.request_conversation("nonexistent");
        refresh.request_full();
        let snapshot = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("full snapshot frame")
            .unwrap();
        let json: serde_json::Value = serde_json::from_str(snapshot.payload.as_str()).unwrap();
        assert_eq!(json["type"], "conversation_catalog");
        assert!(matches!(snapshot.event, CatalogBroadcastEvent::Snapshot(_)));
    }

    #[test]
    fn catalog_broadcast_shares_preserialized_buffer_across_clones() {
        let db = Database::open(Path::new(":memory:")).unwrap();
        let active = db
            .conversation_catalog()
            .unwrap()
            .conversations
            .into_iter()
            .next()
            .unwrap();
        let frame = CatalogBroadcast::updated(&active);
        let cloned = frame.clone();
        assert_eq!(
            frame.payload.as_str().as_ptr(),
            cloned.payload.as_str().as_ptr(),
            "cloned broadcast frames must share the same pre-serialized buffer"
        );
    }
}
