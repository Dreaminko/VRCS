use rusqlite::params;
use serde::Serialize;

use super::Database;
use super::conversations::{Conversation, active_conversation_title_state, automatic_title};
use crate::error::AppResult;
use crate::models::{Subtitle, SubtitleTranslation};

const HISTORY_SQL: &str = "SELECT recent.id, recent.conversation_id, recent.text, recent.language,
            recent.started_at, recent.ended_at, recent.source, recent.created_at, recent.speaker,
            translation.id, translation.text, translation.source_language,
            translation.target_language, translation.provider,
            translation.model, translation.created_at, translation.source_group
     FROM (
         SELECT id, conversation_id, text, language, started_at, ended_at, source, created_at, speaker
         FROM subtitles
         ORDER BY id DESC LIMIT ?1
     ) AS recent
     LEFT JOIN subtitle_translations AS translation
       ON translation.subtitle_id = recent.id
     ORDER BY recent.id DESC, translation.id";

const HISTORY_BEFORE_SQL: &str =
    "SELECT recent.id, recent.conversation_id, recent.text, recent.language,
            recent.started_at, recent.ended_at, recent.source, recent.created_at, recent.speaker,
            translation.id, translation.text, translation.source_language,
            translation.target_language, translation.provider,
            translation.model, translation.created_at, translation.source_group
     FROM (
         SELECT id, conversation_id, text, language, started_at, ended_at, source, created_at, speaker
         FROM subtitles
         WHERE id < ?1
         ORDER BY id DESC LIMIT ?2
     ) AS recent
     LEFT JOIN subtitle_translations AS translation
       ON translation.subtitle_id = recent.id
     ORDER BY recent.id DESC, translation.id";

const CONVERSATION_HISTORY_SQL: &str =
    "SELECT recent.id, recent.conversation_id, recent.text, recent.language,
            recent.started_at, recent.ended_at, recent.source, recent.created_at, recent.speaker,
            translation.id, translation.text, translation.source_language,
            translation.target_language, translation.provider,
            translation.model, translation.created_at, translation.source_group
     FROM (
         SELECT id, conversation_id, text, language, started_at, ended_at, source, created_at, speaker
         FROM subtitles
         WHERE conversation_id = ?1
         ORDER BY id DESC LIMIT ?2
     ) AS recent
     LEFT JOIN subtitle_translations AS translation
       ON translation.subtitle_id = recent.id
     ORDER BY recent.id DESC, translation.id";

const CONVERSATION_HISTORY_BEFORE_SQL: &str =
    "SELECT recent.id, recent.conversation_id, recent.text, recent.language,
            recent.started_at, recent.ended_at, recent.source, recent.created_at, recent.speaker,
            translation.id, translation.text, translation.source_language,
            translation.target_language, translation.provider,
            translation.model, translation.created_at, translation.source_group
     FROM (
         SELECT id, conversation_id, text, language, started_at, ended_at, source, created_at, speaker
         FROM subtitles
         WHERE conversation_id = ?1 AND id < ?2
         ORDER BY id DESC LIMIT ?3
     ) AS recent
     LEFT JOIN subtitle_translations AS translation
       ON translation.subtitle_id = recent.id
     ORDER BY recent.id DESC, translation.id";

const CONVERSATION_EXPORT_SUBTITLES_SQL: &str =
    "SELECT subtitle.id, subtitle.conversation_id, subtitle.text, subtitle.language,
            subtitle.started_at, subtitle.ended_at, subtitle.source, subtitle.created_at, subtitle.speaker,
            translation.id, translation.text, translation.source_language,
            translation.target_language, translation.provider,
            translation.model, translation.created_at, translation.source_group
     FROM subtitles AS subtitle
     LEFT JOIN subtitle_translations AS translation
       ON translation.subtitle_id = subtitle.id
     WHERE subtitle.conversation_id = ?1
     ORDER BY subtitle.id ASC, translation.id ASC";

#[derive(Debug, Clone, Serialize)]
pub struct ConversationExport {
    pub conversation: Conversation,
    pub subtitles: Vec<Subtitle>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConversationSubtitlePage {
    pub items: Vec<Subtitle>,
    pub has_more: bool,
    pub next_before_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConversationSubtitleContext {
    pub items: Vec<Subtitle>,
    pub target_id: i64,
    pub has_older: bool,
}

impl Database {
    #[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
    pub(crate) fn update_speaker_identity(
        &self,
        speaker: &crate::models::SpeakerIdentity,
    ) -> AppResult<()> {
        self.conn.execute(
            "UPDATE subtitles SET speaker = json_set(speaker, '$.display_name', ?2, '$.user_id', ?3)
             WHERE speaker IS NOT NULL AND json_extract(speaker, '$.id') = ?1 AND json_valid(speaker)",
            params![speaker.id, speaker.display_name, speaker.user_id],
        )?;
        self.invalidate_exact_subtitle_bytes();
        Ok(())
    }

    /// Persists a subtitle, resolving the active conversation while holding the database lock.
    pub fn add_subtitle(&self, subtitle: &Subtitle) -> AppResult<Subtitle> {
        self.add_subtitle_in_scope(subtitle, None, None)
    }

    pub(crate) fn add_subtitle_in_scope(
        &self,
        subtitle: &Subtitle,
        context_scope_id: Option<&str>,
        context_sequence: Option<i64>,
    ) -> AppResult<Subtitle> {
        let transaction = self.conn.unchecked_transaction()?;
        let (conversation_id, needs_auto_title) = active_conversation_title_state(&transaction)?;
        let set_auto_title = needs_auto_title
            && subtitle.source != "world"
            && !transaction.query_row(
                "SELECT EXISTS(SELECT 1 FROM subtitles WHERE conversation_id = ?1 AND source <> 'world')",
                [&conversation_id],
                |row| row.get::<_, bool>(0),
            )?;
        transaction.execute(
            "INSERT INTO subtitles(
                conversation_id, text, language, started_at, ended_at, source, created_at, speaker,
                context_scope_id, context_sequence
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                conversation_id,
                subtitle.text,
                subtitle.language,
                subtitle.started_at,
                subtitle.ended_at,
                subtitle.source,
                subtitle.created_at,
                subtitle
                    .speaker
                    .as_ref()
                    .map(|speaker| serde_json::to_string(speaker)
                        .expect("serializable speaker identity")),
                context_scope_id,
                context_sequence,
            ],
        )?;
        let id = transaction.last_insert_rowid();
        if set_auto_title {
            transaction.execute(
                "UPDATE conversations
                 SET automatic_title = ?1
                 WHERE id = ?2",
                params![automatic_title(&subtitle.text), conversation_id],
            )?;
        }
        transaction.commit()?;
        self.invalidate_exact_subtitle_bytes();
        let write_estimate = (subtitle.text.len() as u64)
            .saturating_mul(4)
            .saturating_add(4096);
        if let Err(error) = self.trim_subtitle_history_after_write(write_estimate) {
            tracing::warn!(%error, "subtitle saved but history quota maintenance failed");
        }

        let mut saved = subtitle.clone();
        saved.id = Some(id);
        saved.conversation_id = Some(conversation_id);
        saved.translations.clear();
        Ok(saved)
    }

    /// Returns subtitle history ordered by `id` descending (newest first).
    pub fn subtitle_history(&self, limit: u32) -> AppResult<Vec<Subtitle>> {
        let mut statement = self.conn.prepare_cached(HISTORY_SQL)?;
        collect_subtitles(&mut statement, [limit])
    }

    pub fn subtitle_history_before(&self, limit: u32, before_id: i64) -> AppResult<Vec<Subtitle>> {
        let mut statement = self.conn.prepare_cached(HISTORY_BEFORE_SQL)?;
        collect_subtitles(&mut statement, params![before_id, limit])
    }

    pub fn conversation_subtitles(
        &self,
        conversation_id: &str,
        limit: u32,
        before_id: Option<i64>,
    ) -> AppResult<Option<ConversationSubtitlePage>> {
        let exists = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM conversations WHERE id = ?1)",
            [conversation_id],
            |row| row.get::<_, bool>(0),
        )?;
        if !exists {
            return Ok(None);
        }

        let fetch_limit = limit.saturating_add(1);
        let mut items = match before_id {
            Some(before_id) => {
                let mut statement = self.conn.prepare_cached(CONVERSATION_HISTORY_BEFORE_SQL)?;
                collect_subtitles(
                    &mut statement,
                    params![conversation_id, before_id, fetch_limit],
                )?
            }
            None => {
                let mut statement = self.conn.prepare_cached(CONVERSATION_HISTORY_SQL)?;
                collect_subtitles(&mut statement, params![conversation_id, fetch_limit])?
            }
        };
        let has_more = items.len() > limit as usize;
        if has_more {
            items.truncate(limit as usize);
        }
        let next_before_id = has_more
            .then(|| items.last().and_then(|item| item.id))
            .flatten();
        Ok(Some(ConversationSubtitlePage {
            items,
            has_more,
            next_before_id,
        }))
    }

    pub fn conversation_export(
        &mut self,
        conversation_id: &str,
    ) -> AppResult<Option<ConversationExport>> {
        let transaction = self.conn.transaction()?;
        let Some(conversation) =
            super::conversations::conversation_by_id_in(&transaction, conversation_id)?
        else {
            return Ok(None);
        };
        let subtitles = {
            let mut statement = transaction.prepare_cached(CONVERSATION_EXPORT_SUBTITLES_SQL)?;
            collect_subtitles(&mut statement, [conversation_id])?
        };
        Ok(Some(ConversationExport {
            conversation,
            subtitles,
        }))
    }

    pub fn conversation_subtitle_context(
        &self,
        conversation_id: &str,
        subtitle_id: i64,
        radius: u32,
    ) -> AppResult<Option<ConversationSubtitleContext>> {
        let belongs = self.conn.query_row(
            "SELECT EXISTS(
                SELECT 1 FROM subtitles WHERE id = ?1 AND conversation_id = ?2
             )",
            params![subtitle_id, conversation_id],
            |row| row.get::<_, bool>(0),
        )?;
        if !belongs {
            return Ok(None);
        }

        let side_limit = radius.saturating_add(1);
        let lower_id = self.conn.query_row(
            "SELECT MIN(id) FROM (
                SELECT id FROM subtitles
                WHERE conversation_id = ?1 AND id <= ?2
                ORDER BY id DESC LIMIT ?3
             )",
            params![conversation_id, subtitle_id, side_limit],
            |row| row.get::<_, i64>(0),
        )?;
        let upper_id = self.conn.query_row(
            "SELECT MAX(id) FROM (
                SELECT id FROM subtitles
                WHERE conversation_id = ?1 AND id >= ?2
                ORDER BY id ASC LIMIT ?3
             )",
            params![conversation_id, subtitle_id, side_limit],
            |row| row.get::<_, i64>(0),
        )?;
        let mut statement = self.conn.prepare_cached(
            "SELECT subtitle.id, subtitle.conversation_id, subtitle.text, subtitle.language,
                    subtitle.started_at, subtitle.ended_at, subtitle.source, subtitle.created_at, subtitle.speaker,
                    translation.id, translation.text, translation.source_language,
                    translation.target_language, translation.provider,
                    translation.model, translation.created_at, translation.source_group
             FROM subtitles AS subtitle
             LEFT JOIN subtitle_translations AS translation
               ON translation.subtitle_id = subtitle.id
             WHERE subtitle.conversation_id = ?1
               AND subtitle.id BETWEEN ?2 AND ?3
             ORDER BY subtitle.id DESC, translation.id",
        )?;
        let items =
            collect_subtitles(&mut statement, params![conversation_id, lower_id, upper_id])?;
        let has_older = self.conn.query_row(
            "SELECT EXISTS(
                SELECT 1 FROM subtitles WHERE conversation_id = ?1 AND id < ?2
             )",
            params![conversation_id, lower_id],
            |row| row.get::<_, bool>(0),
        )?;
        Ok(Some(ConversationSubtitleContext {
            items,
            target_id: subtitle_id,
            has_older,
        }))
    }

    #[cfg(test)]
    pub(crate) fn subtitle_context_meta(
        &self,
        subtitle_id: i64,
    ) -> AppResult<(Option<String>, Option<i64>)> {
        use rusqlite::OptionalExtension;
        Ok(self
            .conn
            .query_row(
                "SELECT context_scope_id, context_sequence FROM subtitles WHERE id = ?1",
                params![subtitle_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .unwrap_or((None, None)))
    }

    pub fn subtitle(&self, id: i64) -> AppResult<Option<Subtitle>> {
        let mut statement = self.conn.prepare_cached(
            "SELECT id, conversation_id, text, language, started_at, ended_at, source, created_at, speaker
             FROM subtitles WHERE id = ?",
        )?;
        let mut rows = statement.query(params![id])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        let mut subtitle = subtitle_from_row(row)?;
        drop(rows);
        drop(statement);
        subtitle.translations = self.translations_for_subtitle(id)?;
        Ok(Some(subtitle))
    }

    pub(super) fn subtitles_by_ids(
        &self,
        ids: &[i64],
    ) -> AppResult<std::collections::HashMap<i64, Subtitle>> {
        let mut subtitles = std::collections::HashMap::with_capacity(ids.len());
        for chunk in ids.chunks(500) {
            let placeholders = vec!["?"; chunk.len()].join(", ");
            let sql = format!(
                "SELECT s.id, s.conversation_id, s.text, s.language,
                        s.started_at, s.ended_at, s.source, s.created_at, s.speaker,
                        t.id, t.text, t.source_language,
                        t.target_language, t.provider,
                        t.model, t.created_at, t.source_group
                 FROM subtitles AS s
                 LEFT JOIN subtitle_translations AS t
                   ON t.subtitle_id = s.id
                 WHERE s.id IN ({placeholders})
                 ORDER BY s.id ASC, t.id ASC"
            );
            let mut statement = self.conn.prepare(&sql)?;
            for subtitle in collect_subtitles(&mut statement, rusqlite::params_from_iter(chunk))? {
                if let Some(id) = subtitle.id {
                    subtitles.insert(id, subtitle);
                }
            }
        }
        Ok(subtitles)
    }
}

fn collect_subtitles<P>(
    statement: &mut rusqlite::Statement<'_>,
    params: P,
) -> AppResult<Vec<Subtitle>>
where
    P: rusqlite::Params,
{
    let rows = statement.query_map(params, |row| {
        let subtitle = subtitle_from_row(row)?;
        let translation = if row.get::<_, Option<i64>>(9)?.is_some() {
            Some(SubtitleTranslation {
                source_group: super::translations::read_source_group(row, 16)?,
                text: row.get(10)?,
                source_language: row.get(11)?,
                target_language: row.get(12)?,
                provider: row.get(13)?,
                model: row.get(14)?,
                created_at: row.get(15)?,
            })
        } else {
            None
        };
        Ok((subtitle, translation))
    })?;

    let mut subtitles: Vec<Subtitle> = Vec::new();
    for row in rows {
        let (mut subtitle, translation) = row?;
        if let Some(current) = subtitles
            .last_mut()
            .filter(|current| current.id == subtitle.id)
        {
            if let Some(translation) = translation {
                current.translations.push(translation);
            }
        } else {
            if let Some(translation) = translation {
                subtitle.translations.push(translation);
            }
            subtitles.push(subtitle);
        }
    }
    Ok(subtitles)
}

fn subtitle_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Subtitle> {
    Ok(Subtitle {
        speaker: row
            .get::<_, Option<String>>(8)?
            .map(|json| {
                serde_json::from_str(&json).map_err(|error| {
                    rusqlite::Error::FromSqlConversionFailure(
                        8,
                        rusqlite::types::Type::Text,
                        Box::new(error),
                    )
                })
            })
            .transpose()?,
        id: Some(row.get(0)?),
        conversation_id: Some(row.get(1)?),
        text: row.get(2)?,
        language: row.get(3)?,
        started_at: row.get(4)?,
        ended_at: row.get(5)?,
        source: row.get(6)?,
        created_at: row.get(7)?,
        translations: Vec::new(),
    })
}
