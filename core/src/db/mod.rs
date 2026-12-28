//! SQLite storage: connection management and schema initialization.
//! Schema migrations, subtitle history, dictionary, and other repository
//! implementations live in sibling submodules.

use std::cell::{Cell, RefCell};
use std::path::Path;
#[cfg(test)]
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use rusqlite::{Connection, params};

use crate::error::AppResult;

mod automations;
mod chatbox;
pub(crate) mod conversations;
mod dictionary;
pub use dictionary::{DictionaryArchiveImporter, DictionaryMetadata, DictionaryRecord};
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
    context_epochs: RefCell<translation_context::ContextEpochTracker>,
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
            context_epochs: RefCell::new(translation_context::ContextEpochTracker::default()),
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
            context_epochs: RefCell::new(translation_context::ContextEpochTracker::default()),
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

pub(crate) async fn db_call<T, F>(db: Arc<Mutex<Database>>, operation: F) -> AppResult<T>
where
    T: Send + 'static,
    F: FnOnce(&mut Database) -> AppResult<T> + Send + 'static,
{
    tokio::task::spawn_blocking(move || {
        let mut database = db
            .lock()
            .map_err(|_| crate::error::AppError::internal("Database lock is unavailable"))?;
        operation(&mut database)
    })
    .await
    .map_err(|error| {
        crate::error::AppError::internal(format!("Database task exited unexpectedly: {error}"))
    })?
}

#[cfg(test)]
mod tests;
