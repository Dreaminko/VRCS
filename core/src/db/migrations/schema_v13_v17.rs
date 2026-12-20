use rusqlite::Connection;

use super::ensure_column;
use crate::error::AppResult;

pub(super) fn migrate_to_version_13(conn: &mut Connection) -> AppResult<()> {
    let transaction = conn.transaction()?;
    ensure_column(
        &transaction,
        "conversations",
        "subtitle_count",
        "INTEGER NOT NULL DEFAULT 0",
    )?;
    transaction.execute_batch(
        "UPDATE conversations
         SET subtitle_count = (
                 SELECT COUNT(*) FROM subtitles WHERE subtitles.conversation_id = conversations.id
             ),
             updated_at = COALESCE(
                 (SELECT MAX(created_at) FROM subtitles WHERE subtitles.conversation_id = conversations.id),
                 started_at
             );
         CREATE INDEX IF NOT EXISTS idx_subtitles_conversation_created_at
             ON subtitles(conversation_id, created_at DESC);
         CREATE TRIGGER IF NOT EXISTS conversations_subtitle_count_ai
         AFTER INSERT ON subtitles BEGIN
             UPDATE conversations
             SET subtitle_count = subtitle_count + 1,
                 updated_at = CASE
                     WHEN subtitle_count = 0 OR NEW.created_at > updated_at THEN NEW.created_at
                     ELSE updated_at
                 END
             WHERE id = NEW.conversation_id;
         END;
         CREATE TRIGGER IF NOT EXISTS conversations_subtitle_count_ad
         AFTER DELETE ON subtitles BEGIN
             UPDATE conversations
             SET subtitle_count = MAX(0, subtitle_count - 1),
                 updated_at = CASE
                     WHEN subtitle_count <= 1 THEN started_at
                     WHEN OLD.created_at >= updated_at THEN COALESCE(
                         (SELECT MAX(created_at) FROM subtitles WHERE conversation_id = OLD.conversation_id),
                         started_at
                     )
                     ELSE updated_at
                 END
             WHERE id = OLD.conversation_id;
         END;
         CREATE TRIGGER IF NOT EXISTS conversations_subtitle_count_au
         AFTER UPDATE OF conversation_id ON subtitles
         WHEN OLD.conversation_id <> NEW.conversation_id BEGIN
             UPDATE conversations
             SET subtitle_count = MAX(0, subtitle_count - 1),
                 updated_at = CASE
                     WHEN subtitle_count <= 1 THEN started_at
                     WHEN OLD.created_at >= updated_at THEN COALESCE(
                         (SELECT MAX(created_at) FROM subtitles WHERE conversation_id = OLD.conversation_id),
                         started_at
                     )
                     ELSE updated_at
                 END
             WHERE id = OLD.conversation_id;
             UPDATE conversations
             SET subtitle_count = subtitle_count + 1,
                 updated_at = CASE
                     WHEN subtitle_count = 0 OR NEW.created_at > updated_at THEN NEW.created_at
                     ELSE updated_at
                 END
             WHERE id = NEW.conversation_id;
         END;",
    )?;
    transaction.pragma_update(None, "user_version", 13)?;
    transaction.commit()?;
    Ok(())
}

pub(super) fn migrate_to_version_14(conn: &mut Connection) -> AppResult<()> {
    let transaction = conn.transaction()?;
    transaction.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_dictionary_entries_term_lookup
             ON dictionary_entries(term COLLATE NOCASE, LENGTH(term) ASC, score DESC, id ASC);
         CREATE INDEX IF NOT EXISTS idx_dictionary_entries_reading_lookup
             ON dictionary_entries(reading COLLATE NOCASE, LENGTH(term) ASC, score DESC, id ASC);",
    )?;
    transaction.pragma_update(None, "user_version", 14)?;
    transaction.commit()?;
    Ok(())
}

pub(super) fn migrate_to_version_15(conn: &mut Connection) -> AppResult<()> {
    let transaction = conn.transaction()?;
    ensure_column(&transaction, "conversations", "summary_icon", "TEXT")?;
    transaction.pragma_update(None, "user_version", 15)?;
    transaction.commit()?;
    Ok(())
}

pub(super) fn migrate_to_version_16(conn: &mut Connection) -> AppResult<()> {
    let transaction = conn.transaction()?;
    ensure_column(&transaction, "conversations", "summary_text", "TEXT")?;
    ensure_column(
        &transaction,
        "conversations",
        "summary_generation_status",
        "TEXT NOT NULL DEFAULT 'idle'",
    )?;
    ensure_column(
        &transaction,
        "conversations",
        "summary_generation_error_code",
        "TEXT",
    )?;
    ensure_column(
        &transaction,
        "conversations",
        "summary_generation_request_id",
        "TEXT",
    )?;
    transaction.pragma_update(None, "user_version", 16)?;
    transaction.commit()?;
    Ok(())
}

pub(super) fn migrate_to_version_17(conn: &mut Connection) -> AppResult<()> {
    let transaction = conn.transaction()?;
    transaction.execute_batch(
        "CREATE TABLE IF NOT EXISTS subtitle_language_facets (
             conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
             language TEXT NOT NULL,
             subtitle_count INTEGER NOT NULL,
             PRIMARY KEY (conversation_id, language)
         ) WITHOUT ROWID;
         CREATE INDEX IF NOT EXISTS idx_subtitle_language_facets_language
             ON subtitle_language_facets(language);

         CREATE TABLE IF NOT EXISTS subtitle_speaker_facets (
             conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
             user_id TEXT NOT NULL,
             display_name TEXT NOT NULL,
             subtitle_count INTEGER NOT NULL,
             last_subtitle_id INTEGER NOT NULL,
             PRIMARY KEY (conversation_id, user_id, display_name)
         ) WITHOUT ROWID;
         CREATE INDEX IF NOT EXISTS idx_subtitle_speaker_facets_latest
             ON subtitle_speaker_facets(last_subtitle_id DESC);

         DELETE FROM subtitle_language_facets;
         INSERT INTO subtitle_language_facets(conversation_id, language, subtitle_count)
         SELECT conversation_id, TRIM(language), COUNT(*)
         FROM subtitles
         WHERE language IS NOT NULL AND TRIM(language) <> ''
         GROUP BY conversation_id, TRIM(language);

         DELETE FROM subtitle_speaker_facets;
         INSERT INTO subtitle_speaker_facets(
             conversation_id, user_id, display_name, subtitle_count, last_subtitle_id
         )
         SELECT
             conversation_id,
             CASE WHEN json_valid(speaker)
                 THEN TRIM(COALESCE(json_extract(speaker, '$.user_id'), ''))
                 ELSE ''
             END AS user_id,
             CASE WHEN json_valid(speaker)
                 THEN TRIM(COALESCE(json_extract(speaker, '$.display_name'), ''))
                 ELSE ''
             END AS display_name,
             COUNT(*),
             MAX(id)
         FROM subtitles
         WHERE speaker IS NOT NULL
           AND json_valid(speaker)
           AND (
               CASE WHEN json_valid(speaker) THEN
                   TRIM(COALESCE(json_extract(speaker, '$.display_name'), '')) <> ''
                   OR TRIM(COALESCE(json_extract(speaker, '$.user_id'), '')) <> ''
               ELSE 0 END
           )
         GROUP BY conversation_id, user_id, display_name;

         CREATE TRIGGER IF NOT EXISTS subtitle_language_facets_ai
         AFTER INSERT ON subtitles
         WHEN NEW.language IS NOT NULL AND TRIM(NEW.language) <> ''
         BEGIN
             INSERT INTO subtitle_language_facets(conversation_id, language, subtitle_count)
             VALUES (NEW.conversation_id, TRIM(NEW.language), 1)
             ON CONFLICT(conversation_id, language) DO UPDATE SET
                 subtitle_count = subtitle_count + 1;
         END;

         CREATE TRIGGER IF NOT EXISTS subtitle_language_facets_ad
         AFTER DELETE ON subtitles
         WHEN OLD.language IS NOT NULL AND TRIM(OLD.language) <> ''
         BEGIN
             UPDATE subtitle_language_facets
             SET subtitle_count = subtitle_count - 1
             WHERE conversation_id = OLD.conversation_id
               AND language = TRIM(OLD.language);
             DELETE FROM subtitle_language_facets
             WHERE conversation_id = OLD.conversation_id
               AND language = TRIM(OLD.language)
               AND subtitle_count <= 0;
         END;

         CREATE TRIGGER IF NOT EXISTS subtitle_language_facets_au
         AFTER UPDATE OF conversation_id, language ON subtitles
         WHEN OLD.conversation_id IS NOT NEW.conversation_id
           OR COALESCE(TRIM(OLD.language), '') <> COALESCE(TRIM(NEW.language), '')
         BEGIN
             UPDATE subtitle_language_facets
             SET subtitle_count = subtitle_count - 1
             WHERE OLD.language IS NOT NULL
               AND TRIM(OLD.language) <> ''
               AND conversation_id = OLD.conversation_id
               AND language = TRIM(OLD.language);
             DELETE FROM subtitle_language_facets
             WHERE OLD.language IS NOT NULL
               AND TRIM(OLD.language) <> ''
               AND conversation_id = OLD.conversation_id
               AND language = TRIM(OLD.language)
               AND subtitle_count <= 0;
             INSERT INTO subtitle_language_facets(conversation_id, language, subtitle_count)
             SELECT NEW.conversation_id, TRIM(NEW.language), 1
             WHERE NEW.language IS NOT NULL AND TRIM(NEW.language) <> ''
             ON CONFLICT(conversation_id, language) DO UPDATE SET
                 subtitle_count = subtitle_count + 1;
         END;

         CREATE TRIGGER IF NOT EXISTS subtitle_speaker_facets_ai
         AFTER INSERT ON subtitles
         WHEN NEW.speaker IS NOT NULL
           AND json_valid(NEW.speaker)
           AND (
               CASE WHEN json_valid(NEW.speaker) THEN
                   TRIM(COALESCE(json_extract(NEW.speaker, '$.display_name'), '')) <> ''
                   OR TRIM(COALESCE(json_extract(NEW.speaker, '$.user_id'), '')) <> ''
               ELSE 0 END
           )
         BEGIN
             INSERT INTO subtitle_speaker_facets(
                 conversation_id, user_id, display_name, subtitle_count, last_subtitle_id
             )
             VALUES (
                 NEW.conversation_id,
                 CASE WHEN json_valid(NEW.speaker)
                     THEN TRIM(COALESCE(json_extract(NEW.speaker, '$.user_id'), ''))
                     ELSE ''
                 END,
                 CASE WHEN json_valid(NEW.speaker)
                     THEN TRIM(COALESCE(json_extract(NEW.speaker, '$.display_name'), ''))
                     ELSE ''
                 END,
                 1,
                 NEW.id
             )
             ON CONFLICT(conversation_id, user_id, display_name) DO UPDATE SET
                 subtitle_count = subtitle_count + 1,
                 last_subtitle_id = MAX(last_subtitle_id, excluded.last_subtitle_id);
         END;

         CREATE TRIGGER IF NOT EXISTS subtitle_speaker_facets_ad
         AFTER DELETE ON subtitles
         WHEN OLD.speaker IS NOT NULL
           AND json_valid(OLD.speaker)
           AND (
               CASE WHEN json_valid(OLD.speaker) THEN
                   TRIM(COALESCE(json_extract(OLD.speaker, '$.display_name'), '')) <> ''
                   OR TRIM(COALESCE(json_extract(OLD.speaker, '$.user_id'), '')) <> ''
               ELSE 0 END
           )
         BEGIN
             UPDATE subtitle_speaker_facets
             SET subtitle_count = subtitle_count - 1
             WHERE conversation_id = OLD.conversation_id
               AND user_id = CASE WHEN json_valid(OLD.speaker)
                   THEN TRIM(COALESCE(json_extract(OLD.speaker, '$.user_id'), ''))
                   ELSE ''
               END
               AND display_name = CASE WHEN json_valid(OLD.speaker)
                   THEN TRIM(COALESCE(json_extract(OLD.speaker, '$.display_name'), ''))
                   ELSE ''
               END;
             DELETE FROM subtitle_speaker_facets
             WHERE conversation_id = OLD.conversation_id
               AND user_id = CASE WHEN json_valid(OLD.speaker)
                   THEN TRIM(COALESCE(json_extract(OLD.speaker, '$.user_id'), ''))
                   ELSE ''
               END
               AND display_name = CASE WHEN json_valid(OLD.speaker)
                   THEN TRIM(COALESCE(json_extract(OLD.speaker, '$.display_name'), ''))
                   ELSE ''
               END
               AND subtitle_count <= 0;
         END;

         CREATE TRIGGER IF NOT EXISTS subtitle_speaker_facets_au
         AFTER UPDATE OF conversation_id, speaker ON subtitles
         WHEN OLD.conversation_id IS NOT NEW.conversation_id
           OR OLD.speaker IS NOT NEW.speaker
         BEGIN
             UPDATE subtitle_speaker_facets
             SET subtitle_count = subtitle_count - 1
             WHERE OLD.speaker IS NOT NULL
               AND json_valid(OLD.speaker)
               AND conversation_id = OLD.conversation_id
               AND user_id = CASE WHEN json_valid(OLD.speaker)
                   THEN TRIM(COALESCE(json_extract(OLD.speaker, '$.user_id'), ''))
                   ELSE ''
               END
               AND display_name = CASE WHEN json_valid(OLD.speaker)
                   THEN TRIM(COALESCE(json_extract(OLD.speaker, '$.display_name'), ''))
                   ELSE ''
               END
               AND (
                   CASE WHEN json_valid(OLD.speaker) THEN
                       TRIM(COALESCE(json_extract(OLD.speaker, '$.display_name'), '')) <> ''
                       OR TRIM(COALESCE(json_extract(OLD.speaker, '$.user_id'), '')) <> ''
                   ELSE 0 END
               );
             DELETE FROM subtitle_speaker_facets
             WHERE OLD.speaker IS NOT NULL
               AND json_valid(OLD.speaker)
               AND conversation_id = OLD.conversation_id
               AND user_id = CASE WHEN json_valid(OLD.speaker)
                   THEN TRIM(COALESCE(json_extract(OLD.speaker, '$.user_id'), ''))
                   ELSE ''
               END
               AND display_name = CASE WHEN json_valid(OLD.speaker)
                   THEN TRIM(COALESCE(json_extract(OLD.speaker, '$.display_name'), ''))
                   ELSE ''
               END
               AND subtitle_count <= 0;
             INSERT INTO subtitle_speaker_facets(
                 conversation_id, user_id, display_name, subtitle_count, last_subtitle_id
             )
             SELECT
                 NEW.conversation_id,
                 CASE WHEN json_valid(NEW.speaker)
                     THEN TRIM(COALESCE(json_extract(NEW.speaker, '$.user_id'), ''))
                     ELSE ''
                 END,
                 CASE WHEN json_valid(NEW.speaker)
                     THEN TRIM(COALESCE(json_extract(NEW.speaker, '$.display_name'), ''))
                     ELSE ''
                 END,
                 1,
                 NEW.id
             WHERE NEW.speaker IS NOT NULL
               AND json_valid(NEW.speaker)
               AND (
                   CASE WHEN json_valid(NEW.speaker) THEN
                       TRIM(COALESCE(json_extract(NEW.speaker, '$.display_name'), '')) <> ''
                       OR TRIM(COALESCE(json_extract(NEW.speaker, '$.user_id'), '')) <> ''
                   ELSE 0 END
               )
             ON CONFLICT(conversation_id, user_id, display_name) DO UPDATE SET
                 subtitle_count = subtitle_count + 1,
                 last_subtitle_id = MAX(last_subtitle_id, excluded.last_subtitle_id);
         END;",
    )?;
    transaction.pragma_update(None, "user_version", 17)?;
    transaction.commit()?;
    Ok(())
}
