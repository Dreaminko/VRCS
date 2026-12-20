//! SQLite storage: connection management and schema initialization.
//! Subtitle history, dictionary, and other repository implementations live in sibling submodules.

use std::cell::Cell;
use std::path::Path;
#[cfg(test)]
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use rusqlite::{Connection, params};

use crate::error::AppResult;

mod chatbox;
pub(crate) mod conversations;
mod dictionary;
mod learning;
mod storage;
pub(crate) mod subtitle_search;
mod subtitles;
mod translation_context;
mod translations;

const SEED_ENTRIES: [(&str, &str, &str); 4] = [
    ("hello", "en", "used as a greeting"),
    ("world", "en", "the earth and all people and things on it"),
    ("こんにちは", "ja", "你好；日间问候语"),
    ("ありがとう", "ja", "谢谢"),
];

const LATEST_SCHEMA_VERSION: u32 = 18;

const MIGRATION_1_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS subtitles (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    text TEXT NOT NULL,
    language TEXT,
    started_at REAL,
    ended_at REAL,
    source TEXT NOT NULL DEFAULT 'speaker',
    created_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS subtitle_translations (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    subtitle_id INTEGER NOT NULL REFERENCES subtitles(id) ON DELETE CASCADE,
    text TEXT NOT NULL,
    source_language TEXT,
    target_language TEXT NOT NULL,
    provider TEXT NOT NULL,
    model TEXT,
    created_at TEXT NOT NULL,
    UNIQUE(subtitle_id, target_language)
);
CREATE TABLE IF NOT EXISTS chatbox_messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    source TEXT NOT NULL,
    original TEXT NOT NULL,
    translation TEXT,
    source_language TEXT,
    target_language TEXT,
    send_mode TEXT NOT NULL,
    message_format TEXT NOT NULL,
    custom_format TEXT,
    rendered_text TEXT NOT NULL,
    char_count INTEGER NOT NULL,
    truncated INTEGER NOT NULL,
    status TEXT NOT NULL,
    error_code TEXT,
    error_detail TEXT,
    resent_from_id INTEGER REFERENCES chatbox_messages(id) ON DELETE SET NULL,
    created_at TEXT NOT NULL,
    sent_at TEXT
);
CREATE TABLE IF NOT EXISTS dictionary (
    term TEXT NOT NULL,
    language TEXT NOT NULL,
    definition TEXT NOT NULL,
    PRIMARY KEY (term, language)
);
CREATE VIRTUAL TABLE IF NOT EXISTS dictionary_fts USING fts5(
    term, definition, content='dictionary', content_rowid='rowid'
);
CREATE TRIGGER IF NOT EXISTS dictionary_ai AFTER INSERT ON dictionary BEGIN
    INSERT INTO dictionary_fts(rowid, term, definition)
    VALUES (new.rowid, new.term, new.definition);
END;
CREATE TABLE IF NOT EXISTS dictionary_sources (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    title TEXT NOT NULL UNIQUE,
    revision TEXT NOT NULL,
    source_language TEXT NOT NULL,
    target_language TEXT,
    entry_count INTEGER NOT NULL DEFAULT 0,
    imported_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS dictionary_entries (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    source_id INTEGER NOT NULL REFERENCES dictionary_sources(id) ON DELETE CASCADE,
    term TEXT NOT NULL,
    reading TEXT NOT NULL DEFAULT '',
    language TEXT NOT NULL,
    definition TEXT NOT NULL,
    score REAL NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS dictionary_entries_term_idx
    ON dictionary_entries(term COLLATE NOCASE);
CREATE INDEX IF NOT EXISTS dictionary_entries_reading_idx
    ON dictionary_entries(reading COLLATE NOCASE);
CREATE TABLE IF NOT EXISTS learning_items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    kind TEXT NOT NULL,
    status TEXT NOT NULL,
    source_text TEXT NOT NULL,
    working_text TEXT NOT NULL,
    selected_text TEXT,
    source_translation TEXT,
    source_language TEXT,
    source_subtitle_ids TEXT NOT NULL DEFAULT '[]',
    dictionary_entries TEXT NOT NULL DEFAULT '[]',
    analysis TEXT,
    draft TEXT,
    anki_note_id INTEGER,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS learning_items_status_id_idx
    ON learning_items(status, id DESC);
CREATE TABLE IF NOT EXISTS learning_capture_keys (
    key TEXT PRIMARY KEY,
    item_id INTEGER NOT NULL REFERENCES learning_items(id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS learning_capture_keys_item_id_idx
    ON learning_capture_keys(item_id);
";

#[derive(Debug, Default)]
struct ExactSubtitleBytesState {
    generation: u64,
    cached: Option<(u64, u64)>,
}

#[derive(Debug, Default)]
pub(crate) struct ExactSubtitleBytesCache {
    state: Mutex<ExactSubtitleBytesState>,
    #[cfg(test)]
    dbstat_scan_count: AtomicU64,
}

impl ExactSubtitleBytesCache {
    pub(super) fn get(&self) -> Option<u64> {
        let state = self.state.lock().unwrap_or_else(|err| err.into_inner());
        state
            .cached
            .and_then(|(generation, bytes)| (generation == state.generation).then_some(bytes))
    }

    pub(super) fn generation(&self) -> u64 {
        self.state
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .generation
    }

    pub(super) fn store(&self, expected_generation: u64, exact_bytes: u64) {
        let mut state = self.state.lock().unwrap_or_else(|err| err.into_inner());
        if state.generation == expected_generation {
            state.cached = Some((expected_generation, exact_bytes));
        }
    }

    pub(super) fn invalidate(&self) {
        let mut state = self.state.lock().unwrap_or_else(|err| err.into_inner());
        state.generation = state.generation.wrapping_add(1);
        state.cached = None;
    }

    #[cfg(test)]
    pub(super) fn record_dbstat_scan(&self) {
        self.dbstat_scan_count.fetch_add(1, Ordering::Relaxed);
    }

    #[cfg(test)]
    pub(crate) fn dbstat_scan_count(&self) -> u64 {
        self.dbstat_scan_count.load(Ordering::Relaxed)
    }

    #[cfg(test)]
    pub(crate) fn reset_dbstat_scan_count(&self) {
        self.dbstat_scan_count.store(0, Ordering::Relaxed);
    }
}

pub struct Database {
    conn: Connection,
    subtitle_history_max_bytes: u64,
    cached_subtitle_bytes: Cell<Option<u64>>,
    pending_subtitle_bytes: Cell<u64>,
    history_trimmed: Cell<bool>,
    exact_subtitle_bytes_cache: Arc<ExactSubtitleBytesCache>,
    last_total_changes: Cell<u64>,
    last_data_version: Cell<u64>,
    #[cfg(test)]
    dbstat_query_count: Cell<u64>,
    #[cfg(test)]
    trim_count_query_count: Cell<u64>,
}

impl Database {
    pub fn open(path: &Path) -> AppResult<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        #[cfg(unix)]
        if path != Path::new(":memory:") {
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            let file = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .mode(0o600)
                .open(path)?;
            file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
            tighten_wal_sidecar_permissions(path)?;
        }
        let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE
            | rusqlite::OpenFlags::SQLITE_OPEN_CREATE
            | rusqlite::OpenFlags::SQLITE_OPEN_URI
            | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = Connection::open_with_flags(path, flags)?;
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             PRAGMA auto_vacuum = INCREMENTAL;
             PRAGMA journal_mode = WAL;
             PRAGMA journal_size_limit = 67108864;
             PRAGMA synchronous = NORMAL;
             PRAGMA temp_store = MEMORY;
             PRAGMA cache_size = -16000;
             PRAGMA mmap_size = 268435456;
             PRAGMA busy_timeout = 5000;",
        )?;
        #[cfg(unix)]
        if path != Path::new(":memory:") {
            tighten_wal_sidecar_permissions(path)?;
        }
        let mut database = Self {
            conn,
            subtitle_history_max_bytes: u64::MAX,
            cached_subtitle_bytes: Cell::new(None),
            pending_subtitle_bytes: Cell::new(0),
            history_trimmed: Cell::new(false),
            exact_subtitle_bytes_cache: Arc::new(ExactSubtitleBytesCache::default()),
            last_total_changes: Cell::new(0),
            last_data_version: Cell::new(0),
            #[cfg(test)]
            dbstat_query_count: Cell::new(0),
            #[cfg(test)]
            trim_count_query_count: Cell::new(0),
        };
        database.initialize()?;
        database.remove_staged_dictionary_sources()?;
        database.sync_local_change_trackers()?;
        Ok(database)
    }

    pub fn open_read_only(path: &Path) -> AppResult<Self> {
        let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
            | rusqlite::OpenFlags::SQLITE_OPEN_URI
            | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = Connection::open_with_flags(path, flags)?;
        conn.execute_batch(
            "PRAGMA query_only = ON;
             PRAGMA temp_store = MEMORY;
             PRAGMA cache_size = -8000;
             PRAGMA mmap_size = 268435456;
             PRAGMA busy_timeout = 5000;",
        )?;
        let database = Self {
            conn,
            subtitle_history_max_bytes: u64::MAX,
            cached_subtitle_bytes: Cell::new(None),
            pending_subtitle_bytes: Cell::new(0),
            history_trimmed: Cell::new(false),
            exact_subtitle_bytes_cache: Arc::new(ExactSubtitleBytesCache::default()),
            last_total_changes: Cell::new(0),
            last_data_version: Cell::new(0),
            #[cfg(test)]
            dbstat_query_count: Cell::new(0),
            #[cfg(test)]
            trim_count_query_count: Cell::new(0),
        };
        database.sync_local_change_trackers()?;
        Ok(database)
    }

    pub(crate) fn exact_subtitle_bytes_cache(&self) -> Arc<ExactSubtitleBytesCache> {
        Arc::clone(&self.exact_subtitle_bytes_cache)
    }

    pub(crate) fn set_exact_subtitle_bytes_cache(&mut self, cache: Arc<ExactSubtitleBytesCache>) {
        self.exact_subtitle_bytes_cache = cache;
    }

    pub(super) fn invalidate_exact_subtitle_bytes(&self) {
        self.exact_subtitle_bytes_cache.invalidate();
        self.last_total_changes.set(self.conn.total_changes());
    }

    fn sync_local_change_trackers(&self) -> AppResult<()> {
        self.last_total_changes.set(self.conn.total_changes());
        self.last_data_version.set(self.pragma_u64("data_version")?);
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn dbstat_scan_count(&self) -> u64 {
        self.exact_subtitle_bytes_cache.dbstat_scan_count()
    }

    #[cfg(test)]
    pub(crate) fn reset_dbstat_scan_count(&self) {
        self.exact_subtitle_bytes_cache.reset_dbstat_scan_count();
    }

    pub(crate) fn take_history_trimmed(&self) -> bool {
        self.history_trimmed.replace(false)
    }

    pub fn set_read_only_quota(&mut self, max_bytes: u64) {
        self.subtitle_history_max_bytes = max_bytes;
    }

    fn initialize(&mut self) -> AppResult<()> {
        let mut version = self
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get::<_, u32>(0))?;
        if version > LATEST_SCHEMA_VERSION {
            return Err(crate::error::AppError::internal(format!(
                "Database schema version {version} is newer than supported version {LATEST_SCHEMA_VERSION}"
            )));
        }
        if version < 1 {
            self.migrate_to_version_1()?;
            version = 1;
        }
        if version < 2 {
            self.migrate_to_version_2()?;
            version = 2;
        }
        if version < 3 {
            self.migrate_to_version_3()?;
        }
        if version < 4 {
            let transaction = self.conn.transaction()?;
            transaction.execute(
                "ALTER TABLE subtitle_translations ADD COLUMN source_group TEXT",
                [],
            )?;
            transaction.pragma_update(None, "user_version", 4)?;
            transaction.commit()?;
        }

        if version < 5 {
            let transaction = self.conn.transaction()?;
            transaction.execute("ALTER TABLE subtitles ADD COLUMN speaker TEXT", [])?;
            transaction.pragma_update(None, "user_version", 5)?;
            transaction.commit()?;
        }

        if version < 6 {
            let transaction = self.conn.transaction()?;
            transaction.execute(
                "ALTER TABLE learning_items
                 ADD COLUMN anki_sync_pending INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
            transaction.pragma_update(None, "user_version", 6)?;
            transaction.commit()?;
        }

        if version < 7 {
            let transaction = self.conn.transaction()?;
            transaction.execute_batch(
                "ALTER TABLE learning_items ADD COLUMN analysis_stale INTEGER NOT NULL DEFAULT 0;
                 ALTER TABLE learning_items ADD COLUMN draft_stale INTEGER NOT NULL DEFAULT 0;",
            )?;
            transaction.pragma_update(None, "user_version", 7)?;
            transaction.commit()?;
        }

        if version < 8 {
            let transaction = self.conn.transaction()?;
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
        }

        if version < 9 {
            // Quota trimming must not erase summaries; user deletions invalidate them explicitly.
            let transaction = self.conn.transaction()?;
            transaction.execute_batch("DROP TRIGGER IF EXISTS subtitles_title_deleted;")?;
            transaction.pragma_update(None, "user_version", 9)?;
            transaction.commit()?;
        }

        if version < 10 {
            let transaction = self.conn.transaction()?;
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
        }

        let initial_version = version;
        if version < 11 {
            let transaction = self.conn.transaction()?;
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
        }

        if version < 12 {
            let transaction = self.conn.transaction()?;
            ensure_column(
                &transaction,
                "learning_items",
                "source_translation_language",
                "TEXT",
            )?;
            transaction.pragma_update(None, "user_version", 12)?;
            transaction.commit()?;
        }

        if version < 13 {
            let transaction = self.conn.transaction()?;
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
        }

        if version < 14 {
            let transaction = self.conn.transaction()?;
            transaction.execute_batch(
                "CREATE INDEX IF NOT EXISTS idx_dictionary_entries_term_lookup
                     ON dictionary_entries(term COLLATE NOCASE, LENGTH(term) ASC, score DESC, id ASC);
                 CREATE INDEX IF NOT EXISTS idx_dictionary_entries_reading_lookup
                     ON dictionary_entries(reading COLLATE NOCASE, LENGTH(term) ASC, score DESC, id ASC);",
            )?;
            transaction.pragma_update(None, "user_version", 14)?;
            transaction.commit()?;
        }

        if version < 15 {
            let transaction = self.conn.transaction()?;
            ensure_column(&transaction, "conversations", "summary_icon", "TEXT")?;
            transaction.pragma_update(None, "user_version", 15)?;
            transaction.commit()?;
        }

        if version < 16 {
            let transaction = self.conn.transaction()?;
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
        }

        if version < 17 {
            let transaction = self.conn.transaction()?;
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
        }

        if version < 18 {
            let transaction = self.conn.transaction()?;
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
        }

        self.conn.execute(
            "UPDATE conversations SET title_generation_status = 'failed',
                 title_generation_error_code = 'conversations.title_interrupted',
                 title_generation_request_id = NULL
             WHERE title_generation_status IN ('pending', 'running')",
            [],
        )?;
        self.conn.execute(
            "UPDATE conversations SET summary_generation_status = 'failed',
                 summary_generation_error_code = 'conversations.summary_interrupted',
                 summary_generation_request_id = NULL
             WHERE summary_generation_status IN ('pending', 'running')",
            [],
        )?;
        if initial_version < 11 {
            self.initialize_learning_storage()?;
        }
        self.initialize_subtitle_search()?;
        conversations::initialize_conversations(&self.conn)?;
        let seed_tx = self.conn.transaction()?;
        for (term, language, definition) in SEED_ENTRIES {
            seed_tx.execute(
                "INSERT OR IGNORE INTO dictionary(term, language, definition) VALUES (?, ?, ?)",
                params![term, language, definition],
            )?;
        }
        seed_tx.commit()?;
        Ok(())
    }

    fn migrate_to_version_1(&mut self) -> AppResult<()> {
        let transaction = self.conn.transaction()?;
        transaction.execute_batch(MIGRATION_1_SCHEMA)?;
        let has_source = transaction
            .prepare("PRAGMA table_info(subtitles)")?
            .query_map([], |row| row.get::<_, String>(1))?
            .any(|name| name.as_deref() == Ok("source"));
        if !has_source {
            transaction.execute(
                "ALTER TABLE subtitles ADD COLUMN source TEXT NOT NULL DEFAULT 'speaker'",
                [],
            )?;
        }
        transaction.pragma_update(None, "user_version", 1)?;
        transaction.commit()?;
        Ok(())
    }

    fn migrate_to_version_2(&mut self) -> AppResult<()> {
        let transaction = self.conn.transaction()?;
        transaction.execute_batch(
            "CREATE TABLE conversations (
                id TEXT PRIMARY KEY,
                started_at TEXT NOT NULL,
                ended_at TEXT,
                automatic_title TEXT,
                custom_title TEXT,
                icon TEXT,
                updated_at TEXT NOT NULL,
                provisional INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE conversation_metadata (
                singleton INTEGER PRIMARY KEY CHECK(singleton = 1),
                legacy_imported INTEGER NOT NULL DEFAULT 0
             );
             INSERT INTO conversation_metadata(singleton, legacy_imported) VALUES (1, 0);",
        )?;

        let subtitle_count =
            transaction.query_row("SELECT COUNT(*) FROM subtitles", [], |row| {
                row.get::<_, u64>(0)
            })?;
        let started_at = transaction
            .query_row("SELECT MIN(created_at) FROM subtitles", [], |row| {
                row.get::<_, Option<String>>(0)
            })?
            .unwrap_or_else(crate::models::now_iso8601);
        let conversation_id = conversations::new_public_id(if subtitle_count > 0 {
            "legacy"
        } else {
            "conversation"
        });
        transaction.execute(
            "INSERT INTO conversations(
                id, started_at, ended_at, automatic_title, custom_title, icon,
                updated_at, provisional
             ) VALUES (?1, ?2, NULL, NULL, NULL, NULL, ?2, ?3)",
            params![conversation_id, started_at, subtitle_count > 0],
        )?;
        transaction.execute(
            "ALTER TABLE subtitles
             ADD COLUMN conversation_id TEXT REFERENCES conversations(id) ON DELETE CASCADE",
            [],
        )?;
        transaction.execute(
            "UPDATE subtitles SET conversation_id = ?1",
            [&conversation_id],
        )?;
        if subtitle_count > 0 {
            let first_text = transaction.query_row(
                "SELECT text FROM subtitles ORDER BY id ASC LIMIT 1",
                [],
                |row| row.get::<_, String>(0),
            )?;
            let updated_at =
                transaction.query_row("SELECT MAX(created_at) FROM subtitles", [], |row| {
                    row.get::<_, String>(0)
                })?;
            transaction.execute(
                "UPDATE conversations SET automatic_title = ?1, updated_at = ?2 WHERE id = ?3",
                params![
                    conversations::automatic_title(&first_text),
                    updated_at,
                    conversation_id
                ],
            )?;
        }
        transaction.execute_batch(
            "CREATE INDEX subtitles_conversation_id_id_idx
                 ON subtitles(conversation_id, id DESC);
             CREATE UNIQUE INDEX conversations_single_active_idx
                 ON conversations((1)) WHERE ended_at IS NULL;
             CREATE TRIGGER subtitles_conversation_required_insert
             BEFORE INSERT ON subtitles
             WHEN NEW.conversation_id IS NULL
             BEGIN
                 SELECT RAISE(ABORT, 'subtitles.conversation_id is required');
             END;
             CREATE TRIGGER subtitles_conversation_required_update
             BEFORE UPDATE OF conversation_id ON subtitles
             WHEN NEW.conversation_id IS NULL
             BEGIN
                 SELECT RAISE(ABORT, 'subtitles.conversation_id is required');
             END;",
        )?;
        transaction.pragma_update(None, "user_version", 2)?;
        transaction.commit()?;
        Ok(())
    }

    fn migrate_to_version_3(&mut self) -> AppResult<()> {
        let transaction = self.conn.transaction()?;
        transaction.execute("DELETE FROM subtitles", [])?;
        transaction.execute("DELETE FROM conversations", [])?;
        transaction.execute("DROP TABLE IF EXISTS conversation_metadata", [])?;
        conversations::insert_active(&transaction, &crate::models::now_iso8601())?;
        transaction.pragma_update(None, "user_version", 3)?;
        transaction.commit()?;
        Ok(())
    }
}

fn ensure_column(
    transaction: &rusqlite::Transaction<'_>,
    table: &str,
    column: &str,
    definition: &str,
) -> AppResult<()> {
    let exists = transaction
        .prepare(&format!("PRAGMA table_info({table})"))?
        .query_map([], |row| row.get::<_, String>(1))?
        .any(|name| name.as_deref() == Ok(column));
    if !exists {
        transaction.execute(
            &format!("ALTER TABLE {table} ADD COLUMN {column} {definition}"),
            [],
        )?;
    }
    Ok(())
}

#[cfg(unix)]
fn tighten_wal_sidecar_permissions(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    for suffix in ["-wal", "-shm"] {
        let mut sidecar = path.as_os_str().to_os_string();
        sidecar.push(suffix);
        match std::fs::set_permissions(Path::new(&sidecar), std::fs::Permissions::from_mode(0o600))
        {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
