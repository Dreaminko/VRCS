//! Title and summary generation job state machines and transcript sampling.

use rusqlite::{Connection, OptionalExtension, params};

use super::{ConversationCatalog, canonical_conversation_icon, catalog, new_public_id};
use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::room_context::sanitize_display_name;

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

impl Database {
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
}

pub(super) fn register_title(
    conn: &Connection,
    id: &str,
    regenerate: bool,
) -> AppResult<Option<TitleJob>> {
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

pub(super) fn register_summary(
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
