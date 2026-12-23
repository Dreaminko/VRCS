//! Conversation persistence: catalog CRUD, lifecycle helpers, job state machines, and previews.

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use super::Database;
use crate::error::AppResult;
use crate::models::now_iso8601;

mod jobs;
mod preview;

pub(crate) use jobs::{SummaryJob, TitleJob, TitleRequestError};
pub use preview::ConversationPreview;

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
                title_job = jobs::register_title(&transaction, &active.id, false)?;
            }
            if auto_generate_summary && title_job.is_none() {
                summary_job = jobs::register_summary(&transaction, &active.id, false)?;
            }
            insert_active(&transaction, &now)?;
        }
        let result = catalog(&transaction)?;
        transaction.commit()?;
        Ok((result, title_job, summary_job))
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

pub(super) fn conversation_by_id_in(
    conn: &Connection,
    id: &str,
) -> AppResult<Option<Conversation>> {
    conversation_by_id(conn, id)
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

struct ActiveConversation {
    id: String,
    subtitle_count: u64,
}
