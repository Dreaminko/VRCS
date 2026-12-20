//! SQLite storage: connection management and schema initialization.
//! Schema migrations, subtitle history, dictionary, and other repository
//! implementations live in sibling submodules.

use std::cell::Cell;
use std::path::Path;

use rusqlite::{Connection, params};

use crate::error::AppResult;

mod chatbox;
pub(crate) mod conversations;
mod dictionary;
mod learning;
mod migrations;
mod storage;
pub(crate) mod subtitle_search;
mod subtitles;
mod translation_context;
mod translations;

#[cfg(test)]
use migrations::{LATEST_SCHEMA_VERSION, MIGRATION_1_SCHEMA};

const SEED_ENTRIES: [(&str, &str, &str); 4] = [
    ("hello", "en", "used as a greeting"),
    ("world", "en", "the earth and all people and things on it"),
    ("こんにちは", "ja", "你好；日间问候语"),
    ("ありがとう", "ja", "谢谢"),
];

pub struct Database {
    conn: Connection,
    subtitle_history_max_bytes: u64,
    cached_subtitle_bytes: Cell<Option<u64>>,
    pending_subtitle_bytes: Cell<u64>,
    history_trimmed: Cell<bool>,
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
            #[cfg(test)]
            dbstat_query_count: Cell::new(0),
            #[cfg(test)]
            trim_count_query_count: Cell::new(0),
        };
        database.initialize()?;
        database.remove_staged_dictionary_sources()?;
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
        Ok(Self {
            conn,
            subtitle_history_max_bytes: u64::MAX,
            cached_subtitle_bytes: Cell::new(None),
            pending_subtitle_bytes: Cell::new(0),
            history_trimmed: Cell::new(false),
            #[cfg(test)]
            dbstat_query_count: Cell::new(0),
            #[cfg(test)]
            trim_count_query_count: Cell::new(0),
        })
    }

    pub(crate) fn take_history_trimmed(&self) -> bool {
        self.history_trimmed.replace(false)
    }

    pub fn set_read_only_quota(&mut self, max_bytes: u64) {
        self.subtitle_history_max_bytes = max_bytes;
    }

    fn initialize(&mut self) -> AppResult<()> {
        let initial_version = migrations::run(&mut self.conn)?;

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
