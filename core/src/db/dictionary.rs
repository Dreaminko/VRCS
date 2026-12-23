use std::collections::{HashMap, HashSet};

use rusqlite::{OptionalExtension, Statement, ToSql, params, params_from_iter};

use std::sync::Mutex;

use super::Database;
use crate::error::{AppError, AppResult};
use crate::models::{DictionaryEntry, DictionarySource};

#[derive(Debug, Clone)]
pub struct DictionaryMetadata {
    pub title: String,
    pub revision: String,
    pub source_language: String,
    pub target_language: Option<String>,
}

#[derive(Debug, Clone)]
pub struct DictionaryRecord {
    pub term: String,
    pub reading: String,
    pub language: String,
    pub definition: String,
    pub score: f64,
}

pub trait DictionaryArchiveImporter {
    fn metadata(&self) -> &DictionaryMetadata;
    fn for_each_entry_with_progress(
        &self,
        process: impl FnMut(DictionaryRecord) -> AppResult<()>,
        report_progress: impl FnMut(f64),
    ) -> AppResult<u64>;
}

pub(super) const INSERT_BATCH_SIZE: usize = 2000;
const DELETE_BATCH_SIZE: usize = 5_000;
const STAGED_TITLE_PREFIX: &str = "\0importing:";
const MAX_DEINFLECT_CANDIDATES: usize = 24;

pub(super) fn like_prefix(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len() + 1);
    for character in value.chars() {
        if matches!(character, '\\' | '%' | '_') {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped.push('%');
    escaped
}

/// Computes `[lower, upper)` bounds for an index-backed `COLLATE NOCASE` prefix scan.
pub(super) fn nocase_prefix_bounds(prefix: &str) -> (String, Option<String>) {
    let lower = prefix.to_ascii_lowercase();
    let mut chars: Vec<char> = lower.chars().collect();
    let mut upper = None;
    while let Some(last) = chars.pop() {
        let next = match last {
            '@' => Some('['),
            '\u{D7FF}' => Some('\u{E000}'),
            '\u{10FFFF}' => None,
            other => char::from_u32(other as u32 + 1),
        };
        if let Some(next_char) = next {
            chars.push(next_char);
            upper = Some(chars.into_iter().collect());
            break;
        }
    }
    (lower, upper)
}

fn insert_sql(record_count: usize) -> String {
    let placeholders = (0..record_count)
        .map(|_| "(?, ?, ?, ?, ?, ?)")
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "INSERT INTO dictionary_entries(source_id, term, reading, language, definition, score) VALUES {placeholders}"
    )
}

fn insert_batch(
    statement: &mut Statement<'_>,
    source_id: i64,
    records: &mut Vec<DictionaryRecord>,
) -> AppResult<()> {
    let parameters = records.iter().flat_map(|record| {
        [
            &source_id as &dyn ToSql,
            &record.term as &dyn ToSql,
            &record.reading as &dyn ToSql,
            &record.language as &dyn ToSql,
            &record.definition as &dyn ToSql,
            &record.score as &dyn ToSql,
        ]
    });
    statement.execute(params_from_iter(parameters))?;
    records.clear();
    Ok(())
}

impl Database {
    /// Tiered lookup: exact term+reading -> built-in exact -> deinflected exact -> term prefix -> reading prefix -> built-in prefix -> truncated prefix exact.
    pub fn lookup(&self, term: &str, limit: u32) -> AppResult<Vec<DictionaryEntry>> {
        let query = term.trim();
        if query.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }
        if let Some(entries) = self.lookup_exact(query, limit)? {
            return Ok(entries);
        }
        let deinflected = deinflect_candidates(query);
        if let Some(entries) = self.lookup_exact_batch(&deinflected, limit)? {
            return Ok(entries);
        }
        let (lower, upper) = nocase_prefix_bounds(query);
        if let Some(entries) =
            self.lookup_imported_prefix("entries.term", &lower, upper.as_deref(), limit)?
        {
            return Ok(entries);
        }
        if let Some(entries) =
            self.lookup_imported_prefix("entries.reading", &lower, upper.as_deref(), limit)?
        {
            return Ok(entries);
        }
        let prefix = like_prefix(query);
        let legacy_prefix = self.lookup_legacy("term LIKE ? ESCAPE '\\'", &prefix, limit)?;
        if !legacy_prefix.is_empty() {
            return Ok(legacy_prefix);
        }
        let truncated = truncated_prefixes(query);
        if let Some(entries) = self.lookup_exact_batch(&truncated, limit)? {
            return Ok(entries);
        }
        Ok(Vec::new())
    }

    fn lookup_exact(&self, query: &str, limit: u32) -> AppResult<Option<Vec<DictionaryEntry>>> {
        let mut entries = Vec::new();
        let mut seen = HashSet::new();
        self.collect_imported(
            "entries.term = ? COLLATE NOCASE",
            &[&query],
            limit,
            &mut entries,
            &mut seen,
        )?;
        if entries.len() < limit as usize {
            self.collect_imported(
                "entries.reading = ? COLLATE NOCASE",
                &[&query],
                limit,
                &mut entries,
                &mut seen,
            )?;
        }
        if !entries.is_empty() {
            return Ok(Some(entries));
        }
        let legacy = self.lookup_legacy("term = ? COLLATE NOCASE", query, limit)?;
        Ok((!legacy.is_empty()).then_some(legacy))
    }

    fn lookup_imported_prefix(
        &self,
        column: &str,
        lower: &str,
        upper: Option<&str>,
        limit: u32,
    ) -> AppResult<Option<Vec<DictionaryEntry>>> {
        let mut entries = Vec::new();
        let mut seen = HashSet::new();
        if let Some(upper) = upper {
            let predicate = format!("{column} >= ? COLLATE NOCASE AND {column} < ? COLLATE NOCASE");
            self.collect_imported(
                &predicate,
                &[&lower, &upper],
                limit,
                &mut entries,
                &mut seen,
            )?;
        } else {
            let predicate = format!("{column} >= ? COLLATE NOCASE");
            self.collect_imported(&predicate, &[&lower], limit, &mut entries, &mut seen)?;
        }
        Ok((!entries.is_empty()).then_some(entries))
    }

    fn lookup_exact_batch(
        &self,
        candidates: &[String],
        limit: u32,
    ) -> AppResult<Option<Vec<DictionaryEntry>>> {
        if candidates.is_empty() {
            return Ok(None);
        }
        let mut candidate_rank = HashMap::with_capacity(candidates.len());
        for (index, candidate) in candidates.iter().enumerate() {
            candidate_rank
                .entry(candidate.to_ascii_lowercase())
                .or_insert(index);
        }
        let placeholders = vec!["?"; candidates.len()].join(",");
        let fetch_limit = i64::from(limit).saturating_mul(32).max(256);
        let mut hits = Vec::new();
        for (is_reading, column) in [(false, "entries.term"), (true, "entries.reading")] {
            let sql = format!(
                "SELECT entries.term, entries.reading, entries.language, entries.definition,
                        sources.title AS dictionary, entries.score, entries.id
                 FROM dictionary_entries AS entries
                 JOIN dictionary_sources AS sources ON sources.id = entries.source_id
                 WHERE sources.entry_count > 0 AND {column} COLLATE NOCASE IN ({placeholders})
                 ORDER BY LENGTH(entries.term) ASC, entries.score DESC, entries.id ASC
                 LIMIT ?"
            );
            let mut statement = self.conn.prepare(&sql)?;
            let rows = statement.query_map(
                params_from_iter(
                    candidates
                        .iter()
                        .map(|candidate| candidate as &dyn ToSql)
                        .chain([&fetch_limit as &dyn ToSql]),
                ),
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, f64>(5)?,
                        row.get::<_, i64>(6)?,
                    ))
                },
            )?;
            for row in rows {
                let (term, reading, language, definition, dictionary, score, id) = row?;
                let matched = if is_reading { &reading } else { &term };
                let Some(&rank) = candidate_rank.get(&matched.to_ascii_lowercase()) else {
                    continue;
                };
                let term_chars = term.chars().count();
                hits.push((
                    rank,
                    is_reading,
                    term_chars,
                    score,
                    id,
                    DictionaryEntry {
                        term,
                        reading: Some(reading),
                        language,
                        definition,
                        dictionary: Some(dictionary),
                    },
                ));
            }
        }
        if !hits.is_empty() {
            hits.sort_by(|left, right| {
                left.0
                    .cmp(&right.0)
                    .then_with(|| left.1.cmp(&right.1))
                    .then_with(|| left.2.cmp(&right.2))
                    .then_with(|| right.3.total_cmp(&left.3))
                    .then_with(|| left.4.cmp(&right.4))
            });
            let mut entries = Vec::new();
            let mut seen = HashSet::new();
            for (_, _, _, _, _, entry) in hits {
                let reading = entry.reading.clone().unwrap_or_default();
                let dictionary = entry.dictionary.clone().unwrap_or_default();
                if !seen.insert((
                    dictionary,
                    reading,
                    entry.language.clone(),
                    entry.definition.clone(),
                )) {
                    continue;
                }
                entries.push(entry);
                if entries.len() == limit as usize {
                    break;
                }
            }
            if !entries.is_empty() {
                return Ok(Some(entries));
            }
        }

        let sql = format!(
            "SELECT term, language, definition FROM dictionary
             WHERE term COLLATE NOCASE IN ({placeholders})
             ORDER BY LENGTH(term) ASC
             LIMIT ?"
        );
        let mut statement = self.conn.prepare(&sql)?;
        let legacy_limit = i64::from(limit).saturating_mul(8).max(64);
        let rows = statement.query_map(
            params_from_iter(
                candidates
                    .iter()
                    .map(|candidate| candidate as &dyn ToSql)
                    .chain([&legacy_limit as &dyn ToSql]),
            ),
            |row| {
                Ok(DictionaryEntry {
                    term: row.get(0)?,
                    language: row.get(1)?,
                    definition: row.get(2)?,
                    reading: None,
                    dictionary: None,
                })
            },
        )?;
        let mut legacy_hits = Vec::new();
        for row in rows {
            let entry = row?;
            if let Some(&rank) = candidate_rank.get(&entry.term.to_ascii_lowercase()) {
                legacy_hits.push((rank, entry.term.chars().count(), entry));
            }
        }
        legacy_hits.sort_by(|left, right| left.0.cmp(&right.0).then_with(|| left.1.cmp(&right.1)));
        legacy_hits.truncate(limit as usize);
        let legacy: Vec<DictionaryEntry> =
            legacy_hits.into_iter().map(|(_, _, entry)| entry).collect();
        Ok((!legacy.is_empty()).then_some(legacy))
    }

    /// Queries imported Yomitan entries and appends deduplicated matches up to `limit`.
    /// `predicate` must be a static SQL fragment from `dictionary`, never external input.
    fn collect_imported(
        &self,
        predicate: &str,
        filter_params: &[&dyn ToSql],
        limit: u32,
        entries: &mut Vec<DictionaryEntry>,
        seen: &mut HashSet<(String, String, String, String)>,
    ) -> AppResult<()> {
        if entries.len() >= limit as usize {
            return Ok(());
        }
        let sql = format!(
            "SELECT entries.term, entries.reading, entries.language, entries.definition,
                    sources.title AS dictionary
             FROM dictionary_entries AS entries
             JOIN dictionary_sources AS sources ON sources.id = entries.source_id
             WHERE sources.entry_count > 0 AND ({predicate})
             ORDER BY LENGTH(entries.term) ASC, entries.score DESC, entries.id ASC
             LIMIT ?"
        );
        let fetch_limit = i64::from(limit.saturating_sub(entries.len() as u32)).saturating_mul(8);
        let mut statement = self.conn.prepare_cached(&sql)?;
        let rows = statement.query_map(
            params_from_iter(
                filter_params
                    .iter()
                    .copied()
                    .chain([&fetch_limit as &dyn ToSql]),
            ),
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                ))
            },
        )?;
        for row in rows {
            let (term, reading, language, definition, dictionary) = row?;
            if !seen.insert((
                dictionary.clone(),
                reading.clone(),
                language.clone(),
                definition.clone(),
            )) {
                continue;
            }
            entries.push(DictionaryEntry {
                term,
                reading: Some(reading),
                language,
                definition,
                dictionary: Some(dictionary),
            });
            if entries.len() == limit as usize {
                break;
            }
        }
        Ok(())
    }

    fn lookup_legacy(
        &self,
        predicate: &str,
        value: &str,
        limit: u32,
    ) -> AppResult<Vec<DictionaryEntry>> {
        let sql = format!(
            "SELECT term, language, definition FROM dictionary
             WHERE {predicate}
             ORDER BY LENGTH(term) ASC
             LIMIT ?"
        );
        let mut statement = self.conn.prepare_cached(&sql)?;
        let rows = statement.query_map(params![value, limit], |row| {
            Ok(DictionaryEntry {
                term: row.get(0)?,
                language: row.get(1)?,
                definition: row.get(2)?,
                reading: None,
                dictionary: None,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Imports a dictionary archive via a `db`-owned importer trait, replacing any existing dictionary with the same title.
    /// Entries are written in batches to a hidden staged source, holding the lock briefly per batch to avoid blocking subtitle writes.
    pub fn import_dictionary_with_progress(
        db: &Mutex<Database>,
        importer: &impl DictionaryArchiveImporter,
        mut report_progress: impl FnMut(f64),
        should_cancel: impl Fn() -> bool,
    ) -> AppResult<DictionarySource> {
        let check_cancelled = || {
            if should_cancel() {
                Err(AppError::Conflict("Dictionary import was cancelled".into()))
            } else {
                Ok(())
            }
        };
        let lock = || {
            db.lock()
                .map_err(|_| AppError::internal("Database lock is unavailable"))
        };
        check_cancelled()?;
        report_progress(0.0);
        let metadata = importer.metadata();
        let staged_id = lock()?.stage_dictionary_source(metadata)?;
        let result = (|| -> AppResult<(DictionarySource, Option<i64>)> {
            let mut records = Vec::with_capacity(INSERT_BATCH_SIZE);
            let count = importer.for_each_entry_with_progress(
                |record| {
                    check_cancelled()?;
                    records.push(record);
                    if records.len() == INSERT_BATCH_SIZE {
                        lock()?.insert_dictionary_records(staged_id, &mut records)?;
                    }
                    Ok(())
                },
                |progress| report_progress(progress * 0.99),
            )? as i64;
            if !records.is_empty() {
                lock()?.insert_dictionary_records(staged_id, &mut records)?;
            }
            if count == 0 {
                return Err(AppError::validation(
                    "The Yomitan dictionary contains no importable text entries",
                ));
            }
            check_cancelled()?;
            lock()?.publish_dictionary_source(staged_id, &metadata.title, count)
        })();
        match result {
            Ok((source, old_id)) => {
                if let Some(old_id) = old_id
                    && let Err(purge_error) = Self::purge_dictionary_source_batched(db, old_id)
                {
                    tracing::warn!(
                        old_id,
                        %purge_error,
                        "Failed to purge replaced Yomitan dictionary source"
                    );
                }
                report_progress(1.0);
                Ok(source)
            }
            Err(error) => {
                if let Err(cleanup_error) = Self::purge_dictionary_source_batched(db, staged_id) {
                    tracing::warn!(
                        staged_id,
                        %cleanup_error,
                        "Failed to delete staged Yomitan dictionary source after import error"
                    );
                }
                Err(error)
            }
        }
    }

    /// Staged sources have `entry_count = 0`, keeping them hidden from lookups and listings.
    fn stage_dictionary_source(&self, metadata: &DictionaryMetadata) -> AppResult<i64> {
        self.conn.execute(
            "INSERT INTO dictionary_sources(
                 title, revision, source_language, target_language, entry_count, imported_at
             ) VALUES (?, ?, ?, ?, 0, ?)",
            params![
                format!("{STAGED_TITLE_PREFIX}{}", uuid::Uuid::new_v4()),
                metadata.revision,
                metadata.source_language,
                metadata.target_language,
                crate::models::now_iso8601(),
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    fn insert_dictionary_records(
        &self,
        source_id: i64,
        records: &mut Vec<DictionaryRecord>,
    ) -> AppResult<()> {
        let sql = insert_sql(records.len());
        if records.len() == INSERT_BATCH_SIZE {
            let mut statement = self.conn.prepare_cached(&sql)?;
            insert_batch(&mut statement, source_id, records)
        } else {
            let mut statement = self.conn.prepare(&sql)?;
            insert_batch(&mut statement, source_id, records)
        }
    }

    fn publish_dictionary_source(
        &mut self,
        staged_id: i64,
        title: &str,
        entry_count: i64,
    ) -> AppResult<(DictionarySource, Option<i64>)> {
        let transaction = self.conn.transaction()?;
        let old_id = transaction
            .query_row(
                "SELECT id FROM dictionary_sources WHERE title = ?",
                params![title],
                |row| row.get::<_, i64>(0),
            )
            .optional()?;
        if let Some(old_id) = old_id {
            let hidden_title = format!(
                "{STAGED_TITLE_PREFIX}replaced:{old_id}:{}",
                uuid::Uuid::new_v4()
            );
            transaction.execute(
                "UPDATE dictionary_sources SET title = ?, entry_count = 0 WHERE id = ?",
                params![hidden_title, old_id],
            )?;
        }
        transaction.execute(
            "UPDATE dictionary_sources SET title = ?, entry_count = ? WHERE id = ?",
            params![title, entry_count, staged_id],
        )?;
        transaction.commit()?;
        Ok((self.dictionary_source(staged_id)?, old_id))
    }

    pub fn hide_dictionary_source(&self, source_id: i64) -> AppResult<bool> {
        let hidden_title = format!(
            "{STAGED_TITLE_PREFIX}deleting:{source_id}:{}",
            uuid::Uuid::new_v4()
        );
        let affected = self.conn.execute(
            "UPDATE dictionary_sources SET title = ?, entry_count = 0 WHERE id = ? AND entry_count > 0",
            params![hidden_title, source_id],
        )?;
        Ok(affected > 0)
    }

    fn delete_dictionary_entries_batch(&self, source_id: i64, limit: usize) -> AppResult<usize> {
        Ok(self.conn.execute(
            "DELETE FROM dictionary_entries
             WHERE id IN (SELECT id FROM dictionary_entries WHERE source_id = ?1 LIMIT ?2)",
            params![source_id, limit as i64],
        )?)
    }

    pub fn purge_dictionary_source_batched(db: &Mutex<Database>, source_id: i64) -> AppResult<()> {
        loop {
            let deleted = {
                let guard = db
                    .lock()
                    .map_err(|_| AppError::internal("Database lock is unavailable"))?;
                guard.delete_dictionary_entries_batch(source_id, DELETE_BATCH_SIZE)?
            };
            if deleted < DELETE_BATCH_SIZE {
                break;
            }
            std::thread::yield_now();
        }
        let guard = db
            .lock()
            .map_err(|_| AppError::internal("Database lock is unavailable"))?;
        guard.delete_dictionary_source(source_id)?;
        Ok(())
    }

    /// Removes leftover staged sources from interrupted imports.
    pub(super) fn remove_staged_dictionary_sources(&self) -> AppResult<()> {
        self.conn
            .execute("DELETE FROM dictionary_sources WHERE entry_count = 0", [])?;
        Ok(())
    }

    pub fn dictionary_source(&self, source_id: i64) -> AppResult<DictionarySource> {
        Ok(self.conn.query_row(
            "SELECT id, title, revision, source_language, target_language, entry_count, imported_at
                 FROM dictionary_sources WHERE id = ?",
            params![source_id],
            |row| {
                Ok(DictionarySource {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    revision: row.get(2)?,
                    source_language: row.get(3)?,
                    target_language: row.get(4)?,
                    entry_count: row.get(5)?,
                    imported_at: row.get(6)?,
                })
            },
        )?)
    }

    pub fn dictionary_sources(&self) -> AppResult<Vec<DictionarySource>> {
        let mut statement = self.conn.prepare_cached(
            "SELECT id, title, revision, source_language, target_language, entry_count, imported_at
                 FROM dictionary_sources WHERE entry_count > 0
                 ORDER BY imported_at DESC, id DESC",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(DictionarySource {
                id: row.get(0)?,
                title: row.get(1)?,
                revision: row.get(2)?,
                source_language: row.get(3)?,
                target_language: row.get(4)?,
                entry_count: row.get(5)?,
                imported_at: row.get(6)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn delete_dictionary_source(&self, source_id: i64) -> AppResult<bool> {
        let affected = self.conn.execute(
            "DELETE FROM dictionary_sources WHERE id = ?",
            params![source_id],
        )?;
        Ok(affected > 0)
    }
}

fn katakana_to_hiragana(value: &str) -> Option<String> {
    let mut changed = false;
    let converted: String = value
        .chars()
        .map(|character| match character {
            '\u{30A1}'..='\u{30F6}' => {
                changed = true;
                char::from_u32(character as u32 - 0x60).unwrap_or(character)
            }
            other => other,
        })
        .collect();
    changed.then_some(converted)
}

fn collect_japanese_deinflections(
    query: &str,
    push: &mut impl FnMut(String),
    bare_stems: &mut Vec<String>,
) {
    for (suffix, replacements) in [
        ("かった", &["い"][..]),
        ("くない", &["い"]),
        ("くて", &["い"]),
        ("ければ", &["い"]),
        ("ませんでした", &["る", ""]),
        ("ました", &["る", ""]),
        ("ません", &["る", ""]),
        ("ます", &["る", ""]),
        ("ていなかった", &["る", ""]),
        ("ていない", &["る", ""]),
        ("てなかった", &["る", ""]),
        ("てない", &["る", ""]),
        ("たくなかった", &["る", ""]),
        ("たくない", &["る", ""]),
        ("させられた", &["る", ""]),
        ("させられる", &["る", ""]),
        ("ちゃった", &["る", ""]),
        ("じゃった", &["る", ""]),
        ("ないで", &["る", ""]),
        ("なかった", &["る", "い", ""]),
        ("ない", &["る", "い", ""]),
        ("たかった", &["る", ""]),
        ("たい", &["る", ""]),
        ("ている", &["る", ""]),
        ("てる", &["る", ""]),
        ("ていた", &["る", ""]),
        ("てた", &["る", ""]),
        ("てしまう", &["る", ""]),
        ("ちゃう", &["る", ""]),
        ("られる", &["る", ""]),
        ("させる", &["る", ""]),
        ("って", &["う", "つ", "る"]),
        ("った", &["う", "つ", "る"]),
        ("いて", &["く", "る"]),
        ("いた", &["く", "る"]),
        ("いで", &["ぐ", "る"]),
        ("いだ", &["ぐ", "る"]),
        ("んで", &["む", "ぶ", "ぬ"]),
        ("んだ", &["む", "ぶ", "ぬ"]),
        ("して", &["す", "する", ""]),
        ("した", &["す", "する", ""]),
        ("て", &["る", ""]),
        ("た", &["る", ""]),
    ] {
        if let Some(stem) = query.strip_suffix(suffix)
            && !stem.is_empty()
        {
            for replacement in replacements {
                if replacement.is_empty() {
                    bare_stems.push(stem.to_owned());
                } else {
                    push(format!("{stem}{replacement}"));
                }
            }
            push_godan_bases(stem, push);
        }
    }
}

fn deinflect_candidates(query: &str) -> Vec<String> {
    let mut candidates = Vec::new();
    let mut seen = HashSet::new();
    seen.insert(query.to_owned());
    let mut push = |candidate: String| {
        if !candidate.is_empty() && seen.insert(candidate.clone()) {
            candidates.push(candidate);
        }
    };

    // Adjective rules must precede `った`/`た`/`て`; bare stems with stripped suffixes are often standalone nouns, so try them last.
    let mut bare_stems = Vec::new();
    collect_japanese_deinflections(query, &mut push, &mut bare_stems);
    if let Some(hiragana) = katakana_to_hiragana(query) {
        push(hiragana.clone());
        collect_japanese_deinflections(&hiragana, &mut push, &mut bare_stems);
    }
    for stem in bare_stems {
        push(stem);
    }

    if query.is_ascii() && query.len() >= 4 {
        let lower = query.to_ascii_lowercase();
        for (suffix, replacements) in [
            ("ies", &["y"][..]),
            ("ied", &["y"]),
            ("ing", &["", "e"]),
            ("ed", &["", "e"]),
            ("es", &["", "e"]),
            ("s", &[""]),
        ] {
            if let Some(stem) = lower.strip_suffix(suffix)
                && stem.len() >= 2
            {
                for replacement in replacements {
                    // Skip implausible candidates like `glass` -> `glas` or `makes` -> `mak` to reduce SQL queries.
                    let implausible = match (suffix, *replacement) {
                        ("es", "") => !["s", "x", "z", "ch", "sh", "o"]
                            .iter()
                            .any(|ending| stem.ends_with(ending)),
                        ("s", "") => stem.ends_with('s'),
                        _ => false,
                    };
                    if !implausible {
                        push(format!("{stem}{replacement}"));
                    }
                }
                if matches!(suffix, "ing" | "ed") && has_doubled_trailing_consonant(stem) {
                    push(stem[..stem.len() - 1].to_owned());
                }
            }
        }
    }

    // Each candidate can trigger up to 3 exact queries; cap the list to avoid dozens of SQL queries on misses.
    candidates.truncate(MAX_DEINFLECT_CANDIDATES);
    candidates
}

/// Truncated prefixes for non-ASCII queries (up to 3), used only when all prefix searches return no results.
fn truncated_prefixes(query: &str) -> Vec<String> {
    if query.is_ascii() {
        return Vec::new();
    }
    let chars: Vec<char> = query.chars().collect();
    (1..chars.len())
        .rev()
        .take(3)
        .map(|len| chars[..len].iter().collect::<String>())
        .filter(|prefix| prefix.chars().count() >= 2 || prefix.chars().all(is_kanji))
        .collect()
}

fn push_godan_bases(stem: &str, push: &mut impl FnMut(String)) {
    if let Some(root) = stem.strip_suffix('っ') {
        if !root.is_empty() {
            for ending in ['る', 'う', 'つ'] {
                push(format!("{root}{ending}"));
            }
        }
        return;
    }
    let Some(last) = stem.chars().last() else {
        return;
    };
    let root = &stem[..stem.len() - last.len_utf8()];
    if root.is_empty() {
        return;
    }
    let mapped = match last {
        'き' | 'か' => Some('く'),
        'ぎ' | 'が' => Some('ぐ'),
        'し' | 'さ' => Some('す'),
        'ち' | 'た' => Some('つ'),
        'に' | 'な' => Some('ぬ'),
        'び' | 'ば' => Some('ぶ'),
        'み' | 'ま' => Some('む'),
        'り' | 'ら' => Some('る'),
        'い' | 'わ' => Some('う'),
        _ => None,
    };
    if let Some(ending) = mapped {
        push(format!("{root}{ending}"));
    }
    if last == 'し' {
        push(format!("{root}する"));
        push(root.to_owned());
    }
}

fn has_doubled_trailing_consonant(stem: &str) -> bool {
    let bytes = stem.as_bytes();
    if bytes.len() < 3 {
        return false;
    }
    let last = bytes[bytes.len() - 1];
    last == bytes[bytes.len() - 2]
        && last.is_ascii_alphabetic()
        && !matches!(last, b'a' | b'e' | b'i' | b'o' | b'u')
}

fn is_kanji(character: char) -> bool {
    matches!(character, '\u{4E00}'..='\u{9FFF}' | '\u{3400}'..='\u{4DBF}')
}

#[cfg(test)]
mod deinflect_tests {
    use super::*;

    #[test]
    fn english_rules_skip_implausible_stems() {
        assert_eq!(deinflect_candidates("glasses"), ["glass", "glasse"]);
        assert_eq!(deinflect_candidates("makes"), ["make"]);
        assert_eq!(deinflect_candidates("goes"), ["go", "goe"]);
        assert!(deinflect_candidates("glass").is_empty());
    }

    #[test]
    fn candidate_count_is_bounded() {
        for query in ["書きました", "食べませんでした", "高かった", "studied"] {
            let candidates = deinflect_candidates(query);
            assert!(!candidates.is_empty());
            assert!(candidates.len() <= MAX_DEINFLECT_CANDIDATES);
        }
    }
}
