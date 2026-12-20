use rusqlite::Connection;

use crate::error::AppResult;

pub(super) fn migrate_to_version_18(conn: &mut Connection) -> AppResult<()> {
    let transaction = conn.transaction()?;
    transaction.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_subtitles_language_nocase
             ON subtitles(language COLLATE NOCASE, id DESC)
             WHERE language IS NOT NULL;
         DROP INDEX IF EXISTS idx_subtitles_speaker_id;
         CREATE INDEX IF NOT EXISTS idx_subtitles_speaker_id
             ON subtitles(json_extract(speaker, '$.id'), id DESC)
             WHERE speaker IS NOT NULL AND json_valid(speaker);
         CREATE INDEX IF NOT EXISTS idx_subtitles_speaker_user_id
             ON subtitles(json_extract(speaker, '$.user_id'), id DESC)
             WHERE speaker IS NOT NULL AND json_valid(speaker);
         CREATE INDEX IF NOT EXISTS idx_subtitles_speaker_display_name_nocase
             ON subtitles(
                 TRIM(COALESCE(json_extract(speaker, '$.display_name'), '')) COLLATE NOCASE,
                 id DESC
             )
             WHERE speaker IS NOT NULL AND json_valid(speaker);
         CREATE INDEX IF NOT EXISTS idx_subtitle_translations_target_language_nocase
             ON subtitle_translations(target_language COLLATE NOCASE, subtitle_id DESC);",
    )?;
    transaction.pragma_update(None, "user_version", 18)?;
    transaction.commit()?;
    Ok(())
}
