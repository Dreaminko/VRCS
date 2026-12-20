use rusqlite::Connection;

use super::ensure_column;
use crate::error::AppResult;

pub(super) fn migrate_to_version_4(conn: &mut Connection) -> AppResult<()> {
    let transaction = conn.transaction()?;
    transaction.execute(
        "ALTER TABLE subtitle_translations ADD COLUMN source_group TEXT",
        [],
    )?;
    transaction.pragma_update(None, "user_version", 4)?;
    transaction.commit()?;
    Ok(())
}

pub(super) fn migrate_to_version_5(conn: &mut Connection) -> AppResult<()> {
    let transaction = conn.transaction()?;
    transaction.execute("ALTER TABLE subtitles ADD COLUMN speaker TEXT", [])?;
    transaction.pragma_update(None, "user_version", 5)?;
    transaction.commit()?;
    Ok(())
}

pub(super) fn migrate_to_version_6(conn: &mut Connection) -> AppResult<()> {
    let transaction = conn.transaction()?;
    transaction.execute(
        "ALTER TABLE learning_items
         ADD COLUMN anki_sync_pending INTEGER NOT NULL DEFAULT 0",
        [],
    )?;
    transaction.pragma_update(None, "user_version", 6)?;
    transaction.commit()?;
    Ok(())
}

pub(super) fn migrate_to_version_7(conn: &mut Connection) -> AppResult<()> {
    let transaction = conn.transaction()?;
    transaction.execute_batch(
        "ALTER TABLE learning_items ADD COLUMN analysis_stale INTEGER NOT NULL DEFAULT 0;
         ALTER TABLE learning_items ADD COLUMN draft_stale INTEGER NOT NULL DEFAULT 0;",
    )?;
    transaction.pragma_update(None, "user_version", 7)?;
    transaction.commit()?;
    Ok(())
}

pub(super) fn migrate_to_version_8(conn: &mut Connection) -> AppResult<()> {
    let transaction = conn.transaction()?;
    transaction.execute_batch(
        "ALTER TABLE conversations ADD COLUMN summary_title TEXT;
         ALTER TABLE conversations ADD COLUMN title_generation_status TEXT NOT NULL DEFAULT 'idle';
         ALTER TABLE conversations ADD COLUMN title_generation_error_code TEXT;
         ALTER TABLE conversations ADD COLUMN title_generation_request_id TEXT;
         CREATE TRIGGER subtitles_title_deleted AFTER DELETE ON subtitles BEGIN
             UPDATE conversations SET summary_title = NULL,
                 title_generation_status = 'idle', title_generation_error_code = NULL,
                 title_generation_request_id = NULL
             WHERE id = old.conversation_id;
         END;",
    )?;
    transaction.pragma_update(None, "user_version", 8)?;
    transaction.commit()?;
    Ok(())
}

pub(super) fn migrate_to_version_9(conn: &mut Connection) -> AppResult<()> {
    // Quota trimming must not erase summaries; user deletions invalidate them explicitly.
    let transaction = conn.transaction()?;
    transaction.execute_batch("DROP TRIGGER IF EXISTS subtitles_title_deleted;")?;
    transaction.pragma_update(None, "user_version", 9)?;
    transaction.commit()?;
    Ok(())
}

pub(super) fn migrate_to_version_10(conn: &mut Connection) -> AppResult<()> {
    let transaction = conn.transaction()?;
    ensure_column(&transaction, "subtitles", "context_scope_id", "TEXT")?;
    ensure_column(&transaction, "subtitles", "context_sequence", "INTEGER")?;
    ensure_column(&transaction, "chatbox_messages", "context_scope_id", "TEXT")?;
    ensure_column(
        &transaction,
        "chatbox_messages",
        "context_sequence",
        "INTEGER",
    )?;
    transaction.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_subtitles_context_scope
             ON subtitles(context_scope_id, id DESC);
         CREATE INDEX IF NOT EXISTS idx_chatbox_context_scope
             ON chatbox_messages(context_scope_id, id DESC);",
    )?;
    transaction.pragma_update(None, "user_version", 10)?;
    transaction.commit()?;
    Ok(())
}

pub(super) fn migrate_to_version_11(conn: &mut Connection) -> AppResult<()> {
    let transaction = conn.transaction()?;
    transaction.execute_batch(
        "CREATE INDEX IF NOT EXISTS dictionary_entries_source_id_idx
             ON dictionary_entries(source_id);
         CREATE INDEX IF NOT EXISTS idx_subtitles_created_at
             ON subtitles(created_at DESC, id DESC);
         CREATE INDEX IF NOT EXISTS idx_subtitles_context_scope_created
             ON subtitles(context_scope_id, created_at DESC, id DESC);
         CREATE INDEX IF NOT EXISTS idx_chatbox_created_at
             ON chatbox_messages(created_at DESC, id DESC);
         CREATE INDEX IF NOT EXISTS idx_chatbox_context_scope_created
             ON chatbox_messages(context_scope_id, created_at DESC, id DESC);
         CREATE INDEX IF NOT EXISTS idx_subtitles_speaker_id
             ON subtitles(json_extract(speaker, '$.id')) WHERE speaker IS NOT NULL;",
    )?;
    transaction.pragma_update(None, "user_version", 11)?;
    transaction.commit()?;
    Ok(())
}

pub(super) fn migrate_to_version_12(conn: &mut Connection) -> AppResult<()> {
    let transaction = conn.transaction()?;
    ensure_column(
        &transaction,
        "learning_items",
        "source_translation_language",
        "TEXT",
    )?;
    transaction.pragma_update(None, "user_version", 12)?;
    transaction.commit()?;
    Ok(())
}
