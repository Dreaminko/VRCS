use serde::Serialize;

use super::Database;
use crate::error::AppResult;

const DELETE_BATCH_SIZE: u64 = 100;
const DBSTAT_RECHECK_MIN_BYTES: u64 = 32 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct DatabaseStorageStats {
    pub used_bytes: u64,
    pub allocated_bytes: u64,
    pub reclaimable_bytes: u64,
    pub max_bytes: u64,
    pub over_limit: bool,
}

impl Database {
    pub fn set_subtitle_history_max_bytes(&mut self, max_bytes: u64) -> AppResult<bool> {
        self.subtitle_history_max_bytes = max_bytes;
        self.cached_subtitle_bytes.set(None);
        self.pending_subtitle_bytes.set(0);
        self.invalidate_exact_subtitle_bytes();
        self.trim_subtitle_history_to_size()
    }

    pub fn storage_stats(&self) -> AppResult<DatabaseStorageStats> {
        let page_size = self.pragma_u64("page_size")?;
        let page_count = self.pragma_u64("page_count")?;
        let freelist_count = self.pragma_u64("freelist_count")?;
        let allocated_bytes = page_count.saturating_mul(page_size);
        let reclaimable_bytes = freelist_count.saturating_mul(page_size);
        let used_bytes = self.exact_subtitle_history_bytes()?;
        self.cached_subtitle_bytes.set(Some(used_bytes));
        self.pending_subtitle_bytes.set(0);
        Ok(DatabaseStorageStats {
            used_bytes,
            allocated_bytes,
            reclaimable_bytes,
            max_bytes: self.subtitle_history_max_bytes,
            over_limit: used_bytes > self.subtitle_history_max_bytes,
        })
    }

    pub fn clear_subtitle_history(&self) -> AppResult<DatabaseStorageStats> {
        let transaction = self.conn.unchecked_transaction()?;
        transaction.execute("DELETE FROM subtitles", [])?;
        super::conversations::reset_after_history_clear(&transaction)?;
        transaction.commit()?;
        if self.pragma_u64("auto_vacuum")? != 2 {
            // One-time transition enables future non-blocking incremental_vacuum calls.
            self.conn
                .execute_batch("PRAGMA auto_vacuum = INCREMENTAL; VACUUM;")?;
        } else {
            self.conn
                .execute_batch("PRAGMA incremental_vacuum; PRAGMA optimize;")?;
        }
        self.cached_subtitle_bytes.set(None);
        self.pending_subtitle_bytes.set(0);
        self.invalidate_exact_subtitle_bytes();
        self.storage_stats()
    }

    pub(super) fn trim_subtitle_history_after_write(
        &self,
        written_bytes_estimate: u64,
    ) -> AppResult<bool> {
        if self.subtitle_history_max_bytes == u64::MAX {
            return Ok(false);
        }
        if self.cached_subtitle_bytes.get().is_some() {
            let pending = self
                .pending_subtitle_bytes
                .get()
                .saturating_add(written_bytes_estimate);
            self.pending_subtitle_bytes.set(pending);
            if pending < DBSTAT_RECHECK_MIN_BYTES {
                return Ok(false);
            }
        }
        self.trim_subtitle_history_to_size()
    }

    pub(super) fn trim_subtitle_history_to_size(&self) -> AppResult<bool> {
        let mut catalog_changed = false;
        while self.subtitle_history_over_limit()? {
            let transaction = self.conn.unchecked_transaction()?;
            let subtitle_count =
                transaction.query_row("SELECT COUNT(*) FROM subtitles", [], |row| {
                    row.get::<_, u64>(0)
                })?;
            if subtitle_count <= 1 {
                break;
            }
            let delete_count = DELETE_BATCH_SIZE.min(subtitle_count - 1);
            let deleted = transaction.execute(
                "DELETE FROM subtitles
                 WHERE id IN (SELECT id FROM subtitles ORDER BY id ASC LIMIT ?)",
                [delete_count],
            )?;
            if deleted == 0 {
                break;
            }
            super::conversations::cleanup_empty_ended(&transaction)?;
            transaction.commit()?;
            self.cached_subtitle_bytes.set(None);
            self.pending_subtitle_bytes.set(0);
            self.invalidate_exact_subtitle_bytes();
            self.history_trimmed.set(true);
            catalog_changed = true;
        }
        Ok(catalog_changed)
    }

    fn subtitle_history_over_limit(&self) -> AppResult<bool> {
        // Subtitle pages are a subset of the used pages, so the cheap whole-file
        // check avoids walking subtitle B-trees on every insert.
        let page_size = self.pragma_u64("page_size")?;
        let used_pages = self
            .pragma_u64("page_count")?
            .saturating_sub(self.pragma_u64("freelist_count")?);
        let used_bytes = used_pages.saturating_mul(page_size);
        if used_bytes <= self.subtitle_history_max_bytes {
            self.cached_subtitle_bytes.set(Some(used_bytes));
            self.pending_subtitle_bytes.set(0);
            return Ok(false);
        }
        if let Some(cached) = self.cached_subtitle_bytes.get() {
            let estimate = cached.saturating_add(self.pending_subtitle_bytes.get());
            if estimate <= self.subtitle_history_max_bytes {
                self.cached_subtitle_bytes.set(Some(estimate));
                self.pending_subtitle_bytes.set(0);
                return Ok(false);
            }
        }
        let actual = self.exact_subtitle_history_bytes()?;
        self.cached_subtitle_bytes.set(Some(actual));
        self.pending_subtitle_bytes.set(0);
        Ok(actual > self.subtitle_history_max_bytes)
    }

    fn exact_subtitle_history_bytes(&self) -> AppResult<u64> {
        let total_changes = self.conn.total_changes();
        if total_changes != self.last_total_changes.get() {
            self.last_total_changes.set(total_changes);
            self.exact_subtitle_bytes_cache.invalidate();
        }
        if std::sync::Arc::strong_count(&self.exact_subtitle_bytes_cache) == 1 {
            let data_version = self.pragma_u64("data_version")?;
            if data_version != self.last_data_version.get() {
                self.last_data_version.set(data_version);
                self.exact_subtitle_bytes_cache.invalidate();
            }
        }
        if let Some(cached) = self.exact_subtitle_bytes_cache.get() {
            return Ok(cached);
        }
        let generation = self.exact_subtitle_bytes_cache.generation();
        let actual = self.subtitle_history_bytes()?;
        self.exact_subtitle_bytes_cache.store(generation, actual);
        Ok(actual)
    }

    /// Bytes used by subtitle tables, their indexes and search index, excluding
    /// dictionaries and learning data that share the database file.
    fn subtitle_history_bytes(&self) -> AppResult<u64> {
        #[cfg(test)]
        self.exact_subtitle_bytes_cache.record_dbstat_scan();
        let value = self.conn.query_row(
            "SELECT COALESCE(SUM(d.pgsize), 0)
             FROM sqlite_schema AS m CROSS JOIN dbstat AS d
             WHERE m.tbl_name LIKE 'subtitle%' AND d.name = m.name AND d.aggregate = 1",
            [],
            |row| row.get::<_, i64>(0),
        )?;
        Ok(value.max(0) as u64)
    }

    pub(super) fn pragma_u64(&self, name: &str) -> AppResult<u64> {
        let value = self
            .conn
            .query_row(&format!("PRAGMA {name}"), [], |row| row.get::<_, i64>(0))?;
        Ok(value.max(0) as u64)
    }
}
