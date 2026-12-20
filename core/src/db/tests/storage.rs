use super::*;
use crate::models::SubtitleTranslation;

#[cfg(unix)]
#[test]
fn database_is_private_on_creation_and_reopen() {
    use std::os::unix::fs::PermissionsExt;

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("history.db");
    let database = Database::open(&path).unwrap();
    database.add_subtitle(&subtitle("saved history")).unwrap();
    assert_eq!(
        std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    drop(database);
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    let database = Database::open(&path).unwrap();
    assert_eq!(
        std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(
        database.subtitle_history(1).unwrap()[0].text,
        "saved history"
    );
}

#[test]
fn subtitles_are_trimmed_by_database_usage_and_returned_newest_first() {
    let (_path, mut database) = open_temp_db("history");
    let baseline = database.storage_stats().unwrap().used_bytes;
    database
        .set_subtitle_history_max_bytes(baseline + 4 * 1024)
        .unwrap();
    for index in 0..5 {
        let text = format!("line {index} {}", "x".repeat(20_000));
        database.add_subtitle(&subtitle(&text)).unwrap();
    }
    let history = database.subtitle_history(500).unwrap();
    assert_eq!(history.len(), 1);
    assert!(history[0].text.starts_with("line 4 "));
}

#[test]
fn subtitle_history_can_load_older_pages() {
    let (_path, database) = open_temp_db("history-pages");
    for index in 0..5 {
        database
            .add_subtitle(&subtitle(&format!("line {index}")))
            .unwrap();
    }

    let latest = database.subtitle_history(2).unwrap();
    assert_eq!(
        latest
            .iter()
            .map(|item| item.text.as_str())
            .collect::<Vec<_>>(),
        ["line 4", "line 3"]
    );

    let older = database
        .subtitle_history_before(2, latest.last().and_then(|item| item.id).unwrap())
        .unwrap();
    assert_eq!(
        older
            .iter()
            .map(|item| item.text.as_str())
            .collect::<Vec<_>>(),
        ["line 2", "line 1"]
    );
}

#[test]
fn subtitle_quota_ignores_dictionary_data() {
    let (_path, mut database) = open_temp_db("history-dictionary");
    database
        .conn
        .execute(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 1000)
             INSERT INTO dictionary (term, language, definition)
             SELECT 'term-' || i, 'ja', printf('%.2000c', 'x') FROM n",
            [],
        )
        .unwrap();
    let quota = 512 * 1024;
    assert!(database.storage_stats().unwrap().allocated_bytes > quota);
    database.set_subtitle_history_max_bytes(quota).unwrap();
    for index in 0..5 {
        database
            .add_subtitle(&subtitle(&format!("line {index}")))
            .unwrap();
    }

    let stats = database.storage_stats().unwrap();
    assert_eq!(database.subtitle_history(10).unwrap().len(), 5);
    assert!(!stats.over_limit);
    assert!(stats.used_bytes < quota);
}

#[test]
fn subtitle_history_clear_reclaims_database_pages() {
    let (_path, mut database) = open_temp_db("history-clear");
    for index in 0..4 {
        let text = format!("line {index} {}", "x".repeat(20_000));
        database.add_subtitle(&subtitle(&text)).unwrap();
    }
    database.create_conversation().unwrap();
    let before = database.storage_stats().unwrap();
    let after = database.clear_subtitle_history().unwrap();
    let catalog = database.conversation_catalog().unwrap();

    assert!(database.subtitle_history(10).unwrap().is_empty());
    assert_eq!(catalog.conversations.len(), 1);
    assert!(catalog.conversations[0].active);
    assert_eq!(catalog.conversations[0].automatic_title, None);
    assert_eq!(catalog.conversations[0].subtitle_count, 0);
    assert!(after.allocated_bytes < before.allocated_bytes);
    assert!(after.used_bytes <= after.allocated_bytes);
}

#[test]
fn storage_stats_caches_exact_subtitle_bytes_across_pool_and_invalidates_on_mutations() {
    let (path, mut writer) = open_temp_db("storage-stats-cache");
    let mut reader_a = Database::open_read_only(&path).unwrap();
    let mut reader_b = Database::open_read_only(&path).unwrap();
    let standalone_reader = Database::open_read_only(&path).unwrap();
    let shared_cache = writer.exact_subtitle_bytes_cache();
    reader_a.set_exact_subtitle_bytes_cache(std::sync::Arc::clone(&shared_cache));
    reader_b.set_exact_subtitle_bytes_cache(shared_cache);

    // Populate large dictionary data to verify whole-file upper-bound shortcuts
    // in subtitle_history_over_limit never pollute exact subtitle-only used_bytes.
    writer
        .conn
        .execute(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 400)
             INSERT INTO dictionary (term, language, definition)
             SELECT 'dict-' || i, 'ja', printf('%.1000c', 'd') FROM n",
            [],
        )
        .unwrap();
    let saved = writer
        .add_subtitle(&subtitle(&format!("initial {}", "a".repeat(2_000))))
        .unwrap();

    // Set a quota large enough that whole-file bytes are below quota, triggering
    // subtitle_history_over_limit's whole-file shortcut on subsequent writes.
    let large_quota = 64 * 1024 * 1024;
    writer.set_subtitle_history_max_bytes(large_quota).unwrap();
    reader_a.set_read_only_quota(large_quota);
    reader_b.set_read_only_quota(large_quota);
    writer.reset_dbstat_scan_count();

    let first = reader_a.storage_stats().unwrap();
    assert_eq!(writer.dbstat_scan_count(), 1);
    assert!(
        first.used_bytes < first.allocated_bytes / 2,
        "expected subtitle-only used_bytes ({}) to exclude dictionary pages ({})",
        first.used_bytes,
        first.allocated_bytes
    );

    // Repeated reads across both read-only pool connections and writer must reuse
    // the cached exact byte count with zero additional dbstat scans.
    for _ in 0..4 {
        assert_eq!(
            reader_b.storage_stats().unwrap().used_bytes,
            first.used_bytes
        );
        assert_eq!(
            reader_a.storage_stats().unwrap().used_bytes,
            first.used_bytes
        );
        assert_eq!(writer.storage_stats().unwrap().used_bytes, first.used_bytes);
    }
    assert_eq!(writer.dbstat_scan_count(), 1);

    // Standalone unshared reader also caches until PRAGMA data_version changes.
    standalone_reader.reset_dbstat_scan_count();
    let standalone_first = standalone_reader.storage_stats().unwrap();
    assert_eq!(standalone_first.used_bytes, first.used_bytes);
    assert_eq!(standalone_reader.dbstat_scan_count(), 1);
    assert_eq!(
        standalone_reader.storage_stats().unwrap().used_bytes,
        first.used_bytes
    );
    assert_eq!(standalone_reader.dbstat_scan_count(), 1);

    // Adding subtitles invalidates the shared cache immediately.
    for index in 0..8 {
        writer
            .add_subtitle(&subtitle(&format!("sub {index} {}", "s".repeat(4_000))))
            .unwrap();
    }
    let after_insert = reader_b.storage_stats().unwrap();
    assert_eq!(writer.dbstat_scan_count(), 2);
    assert!(after_insert.used_bytes > first.used_bytes);
    assert_eq!(
        reader_a.storage_stats().unwrap().used_bytes,
        after_insert.used_bytes
    );
    assert_eq!(writer.dbstat_scan_count(), 2);

    // Standalone unshared reader detects the writer's commit via PRAGMA data_version.
    let standalone_after_insert = standalone_reader.storage_stats().unwrap();
    assert_eq!(standalone_after_insert.used_bytes, after_insert.used_bytes);
    assert_eq!(standalone_reader.dbstat_scan_count(), 2);

    // Saving a translation invalidates the shared cache.
    let translation = SubtitleTranslation {
        source_group: None,
        text: "t".repeat(16_000),
        source_language: Some("en".into()),
        target_language: "ja".into(),
        provider: "deepl".into(),
        model: None,
        created_at: now_iso8601(),
    };
    writer
        .save_translation(saved.id.unwrap(), &translation)
        .unwrap();
    let after_translation = reader_a.storage_stats().unwrap();
    assert_eq!(writer.dbstat_scan_count(), 3);
    assert!(after_translation.used_bytes >= after_insert.used_bytes);
    assert_eq!(
        reader_b.storage_stats().unwrap().used_bytes,
        after_translation.used_bytes
    );
    assert_eq!(writer.dbstat_scan_count(), 3);

    // Clearing subtitle history invalidates and refreshes the shared cache.
    let after_clear = writer.clear_subtitle_history().unwrap();
    assert_eq!(writer.dbstat_scan_count(), 4);
    assert!(after_clear.used_bytes < after_insert.used_bytes);
    // Subsequent pool reads reuse the post-clear exact measurement with 0 extra scans.
    assert_eq!(
        reader_a.storage_stats().unwrap().used_bytes,
        after_clear.used_bytes
    );
    assert_eq!(
        reader_b.storage_stats().unwrap().used_bytes,
        after_clear.used_bytes
    );
    assert_eq!(writer.dbstat_scan_count(), 4);
}

#[test]
fn storage_stats_repeated_unchanged_reads_avoid_dbstat_scans_and_stay_fast() {
    let (path, writer) = open_temp_db("storage-stats-benchmark");
    let mut reader = Database::open_read_only(&path).unwrap();
    reader.set_exact_subtitle_bytes_cache(writer.exact_subtitle_bytes_cache());
    for index in 0..200 {
        writer
            .add_subtitle(&subtitle(&format!(
                "benchmark line {index} {}",
                "word ".repeat(40)
            )))
            .unwrap();
    }
    writer.reset_dbstat_scan_count();

    let first = reader.storage_stats().unwrap();
    assert_eq!(writer.dbstat_scan_count(), 1);
    assert!(first.used_bytes > 0);

    let start = std::time::Instant::now();
    for _ in 0..100 {
        let stats = reader.storage_stats().unwrap();
        assert_eq!(stats.used_bytes, first.used_bytes);
    }
    let elapsed = start.elapsed();
    assert_eq!(writer.dbstat_scan_count(), 1);
    assert!(
        elapsed < std::time::Duration::from_secs(2),
        "expected 100 cached storage_stats calls to stay O(1), took {elapsed:?}"
    );
}

#[test]
fn subtitle_translation_is_saved_and_loaded() {
    let (_path, database) = open_temp_db("translation");
    let saved = database.add_subtitle(&subtitle("hello")).unwrap();
    let translation = SubtitleTranslation {
        source_group: None,
        text: "你好".into(),
        source_language: Some("en".into()),
        target_language: "zh-Hans".into(),
        provider: "deepl".into(),
        model: None,
        created_at: now_iso8601(),
    };
    let catalog_changed = database
        .save_translation(saved.id.unwrap(), &translation)
        .unwrap();

    assert!(!catalog_changed);
    let loaded = database.subtitle(saved.id.unwrap()).unwrap().unwrap();
    assert_eq!(loaded.translations, vec![translation]);
}

#[test]
fn subtitle_history_keeps_batched_translations_with_their_subtitles() {
    let (_path, database) = open_temp_db("history-translations");
    let older = database.add_subtitle(&subtitle("older")).unwrap();
    let older_translation = SubtitleTranslation {
        source_group: None,
        text: "旧".into(),
        source_language: Some("en".into()),
        target_language: "zh-Hans".into(),
        provider: "deepl".into(),
        model: None,
        created_at: now_iso8601(),
    };
    database
        .save_translation(older.id.unwrap(), &older_translation)
        .unwrap();

    let newer = database.add_subtitle(&subtitle("newer")).unwrap();
    let newer_translations = [
        SubtitleTranslation {
            source_group: None,
            text: "新".into(),
            source_language: Some("en".into()),
            target_language: "zh-Hans".into(),
            provider: "deepl".into(),
            model: None,
            created_at: now_iso8601(),
        },
        SubtitleTranslation {
            source_group: None,
            text: "nouveau".into(),
            source_language: Some("en".into()),
            target_language: "fr".into(),
            provider: "openai".into(),
            model: Some("test-model".into()),
            created_at: now_iso8601(),
        },
    ];
    for translation in &newer_translations {
        database
            .save_translation(newer.id.unwrap(), translation)
            .unwrap();
    }

    let history = database.subtitle_history(10).unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].text, "newer");
    assert_eq!(history[0].translations, newer_translations);
    assert_eq!(history[1].text, "older");
    assert_eq!(history[1].translations, vec![older_translation]);
}

#[test]
fn grouped_translation_roundtrips_and_rolls_back_all_members_on_failure() {
    let dir = tempfile::tempdir().unwrap();
    let db = Database::open(&dir.path().join("group.db")).unwrap();
    let first = db.add_subtitle(&subtitle("First.")).unwrap();
    let second = db.add_subtitle(&subtitle("Second.")).unwrap();
    let ids = vec![first.id.unwrap(), second.id.unwrap()];
    let mut translation = SubtitleTranslation {
        text: "Combined translation".into(),
        source_language: Some("en".into()),
        target_language: "zh-Hans".into(),
        provider: "openai".into(),
        model: None,
        created_at: now_iso8601(),
        source_group: Some(crate::models::TranslationSourceGroup {
            subtitle_ids: ids.clone(),
            text: "First. Second.".into(),
        }),
    };
    db.save_translation_group(&ids, &translation).unwrap();
    for row in db.subtitle_history(10).unwrap() {
        assert_eq!(row.translations, vec![translation.clone()]);
    }
    assert_eq!(
        db.subtitle(ids[0]).unwrap().unwrap().translations,
        vec![translation.clone()]
    );
    db.conn.execute_batch(&format!("CREATE TRIGGER fail_second BEFORE INSERT ON subtitle_translations WHEN NEW.subtitle_id = {} BEGIN SELECT RAISE(FAIL, 'test failure'); END;", ids[1])).unwrap();
    translation.text = "Must roll back".into();
    assert!(db.save_translation_group(&ids, &translation).is_err());
    for row in db.subtitle_history(10).unwrap() {
        assert_eq!(row.translations[0].text, "Combined translation");
    }
}

#[test]
#[ignore = "repeatable 10k subtitle quota trim benchmark"]
fn benchmark_subtitle_quota_trim_10k() {
    use std::time::Instant;

    let (_path, mut db) = open_temp_db("subtitle-trim-bench-10k");
    let conv_id = db.conversation_catalog().unwrap().conversations[0]
        .id
        .clone();

    let total_rows: usize = 10_000;
    let tx = db.conn.unchecked_transaction().unwrap();
    {
        let mut insert_sub = tx
            .prepare(
                "INSERT INTO subtitles(conversation_id, text, language, source, created_at)
                 VALUES (?1, ?2, ?3, 'speaker', ?4)",
            )
            .unwrap();
        let mut insert_tr = tx
            .prepare(
                "INSERT INTO subtitle_translations(
                    subtitle_id, text, source_language, target_language, provider, created_at
                 ) VALUES (?1, ?2, ?3, ?4, 'local', ?5)",
            )
            .unwrap();

        for i in 0..total_rows {
            let text = format!(
                "バーチャルマーケットに行きましょう、音楽が流れていて心地いい空間です #{}",
                i
            );
            let tr_text = format!(
                "Let us visit the virtual market together, the ambient music feels very relaxing #{}",
                i
            );
            let ts = format!("2026-12-10T10:{:02}:{:02}Z", (i / 60) % 60, i % 60);
            insert_sub
                .execute(rusqlite::params![&conv_id, &text, "ja", &ts])
                .unwrap();
            let sub_id = tx.last_insert_rowid();
            insert_tr
                .execute(rusqlite::params![sub_id, &tr_text, "ja", "en", &ts])
                .unwrap();
        }
    }
    tx.commit().unwrap();

    let stats_before = db.storage_stats().unwrap();
    let target_quota = stats_before.used_bytes / 2;
    db.reset_storage_query_counts();

    let trim_start = Instant::now();
    let trimmed = db.set_subtitle_history_max_bytes(target_quota).unwrap();
    let trim_elapsed = trim_start.elapsed();
    let dbstat_calls = db.dbstat_query_count();
    let count_calls = db.trim_count_query_count();

    let stats_after = db.storage_stats().unwrap();
    let remaining: u64 = db
        .conn
        .query_row("SELECT COUNT(*) FROM subtitles", [], |row| row.get(0))
        .unwrap();

    println!(
        "trim 10k rows to half: trimmed={trimmed} elapsed={:?} dbstat_calls={dbstat_calls} count_calls={count_calls} used_before={} used_after={} target_quota={target_quota} remaining_rows={remaining}",
        trim_elapsed, stats_before.used_bytes, stats_after.used_bytes
    );

    assert!(trimmed);
    assert!(!stats_after.over_limit);
}

#[test]
fn adaptive_delete_batch_size_respects_bounds_and_preserves_last_row() {
    use crate::db::storage::adaptive_delete_batch_size;

    assert_eq!(adaptive_delete_batch_size(100_000, 10_000, 0), 0);
    assert_eq!(adaptive_delete_batch_size(100_000, 10_000, 1), 0);
    // Preserves at least one row when remaining_rows <= DELETE_BATCH_SIZE.
    assert_eq!(adaptive_delete_batch_size(100_000, 10_000, 5), 4);
    // Small excess is clamped up to DELETE_BATCH_SIZE (100).
    assert_eq!(adaptive_delete_batch_size(5_010_000, 5_000_000, 5_000), 100);
    // Middle range scales proportionally to byte excess.
    assert_eq!(adaptive_delete_batch_size(5_500_000, 5_000_000, 5_500), 500);
    // Large excess is clamped to MAX_DELETE_BATCH_SIZE (2_000).
    assert_eq!(
        adaptive_delete_batch_size(10_000_000, 5_000_000, 10_000),
        2_000
    );
}

#[test]
fn large_quota_trim_bounds_dbstat_and_count_queries_and_preserves_invariants() {
    let (_path, mut db) = open_temp_db("large-trim-bounded-dbstat");
    let ended_conv_id = db.conversation_catalog().unwrap().conversations[0]
        .id
        .clone();

    // Populate 1,000 rows in the first conversation, then start a new active conversation
    // with another 2,000 rows so trimming to half removes the entire ended conversation.
    let tx = db.conn.unchecked_transaction().unwrap();
    {
        let mut insert_sub = tx
            .prepare(
                "INSERT INTO subtitles(conversation_id, text, language, source, created_at)
                 VALUES (?1, ?2, 'ja', 'speaker', ?3)",
            )
            .unwrap();
        let mut insert_tr = tx
            .prepare(
                "INSERT INTO subtitle_translations(
                    subtitle_id, text, source_language, target_language, provider, created_at
                 ) VALUES (?1, ?2, 'ja', 'en', 'local', ?3)",
            )
            .unwrap();

        for i in 0..1_000usize {
            let text = format!("バーチャルマーケットに行きましょう、今日も元気です #{i}");
            let tr = format!("Let us visit the virtual market together today #{i}");
            let ts = format!("2026-12-10T09:{:02}:{:02}Z", (i / 60) % 60, i % 60);
            insert_sub
                .execute(rusqlite::params![&ended_conv_id, &text, &ts])
                .unwrap();
            let sub_id = tx.last_insert_rowid();
            insert_tr
                .execute(rusqlite::params![sub_id, &tr, &ts])
                .unwrap();
        }
    }
    tx.commit().unwrap();

    let active_conv_id = db
        .create_conversation()
        .unwrap()
        .conversations
        .into_iter()
        .find(|conv| conv.active)
        .unwrap()
        .id;
    let tx = db.conn.unchecked_transaction().unwrap();
    {
        let mut insert_sub = tx
            .prepare(
                "INSERT INTO subtitles(conversation_id, text, language, source, created_at)
                 VALUES (?1, ?2, 'ja', 'speaker', ?3)",
            )
            .unwrap();
        let mut insert_tr = tx
            .prepare(
                "INSERT INTO subtitle_translations(
                    subtitle_id, text, source_language, target_language, provider, created_at
                 ) VALUES (?1, ?2, 'ja', 'en', 'local', ?3)",
            )
            .unwrap();

        for i in 1_000..3_000usize {
            let text = format!("音楽が流れていて心地いい空間です、写真を撮りました #{i}");
            let tr = format!("Ambient music feels relaxing here and we took photos #{i}");
            let ts = format!("2026-12-10T10:{:02}:{:02}Z", (i / 60) % 60, i % 60);
            insert_sub
                .execute(rusqlite::params![&active_conv_id, &text, &ts])
                .unwrap();
            let sub_id = tx.last_insert_rowid();
            insert_tr
                .execute(rusqlite::params![sub_id, &tr, &ts])
                .unwrap();
        }
    }
    tx.commit().unwrap();

    let stats_before = db.storage_stats().unwrap();
    let target_quota = stats_before.used_bytes / 2;
    db.take_history_trimmed();
    db.reset_storage_query_counts();

    let trimmed = db.set_subtitle_history_max_bytes(target_quota).unwrap();
    assert!(trimmed, "expected quota reduction to trim subtitle history");
    assert!(
        db.take_history_trimmed(),
        "expected history_trimmed flag to be set after trimming"
    );

    let dbstat_calls = db.dbstat_query_count();
    let count_calls = db.trim_count_query_count();
    assert!(
        dbstat_calls <= 6,
        "expected bounded dbstat calls during 3k-row trim, got {dbstat_calls}"
    );
    assert_eq!(
        count_calls, 1,
        "expected SELECT COUNT(*) FROM subtitles to run at most once per trim, got {count_calls}"
    );

    // Final measured bytes must remain cached so the next small write does not trigger dbstat.
    assert!(
        db.cached_subtitle_bytes.get().is_some(),
        "expected cached_subtitle_bytes to be retained after trim"
    );
    assert_eq!(db.pending_subtitle_bytes.get(), 0);

    db.reset_storage_query_counts();
    db.add_subtitle(&subtitle("small follow-up subtitle"))
        .unwrap();
    assert_eq!(
        db.dbstat_query_count(),
        0,
        "expected next small write after trim to avoid an immediate dbstat cache miss"
    );

    let stats_after = db.storage_stats().unwrap();
    assert!(
        !stats_after.over_limit,
        "expected storage_stats().over_limit to be false after trim ({} <= {})",
        stats_after.used_bytes, stats_after.max_bytes
    );

    let orphaned_grams: i64 = db
        .conn
        .query_row(
            "SELECT COUNT(*)
             FROM subtitle_search_grams AS g
             LEFT JOIN subtitles AS s ON s.id = g.subtitle_id
             WHERE s.id IS NULL",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(
        orphaned_grams, 0,
        "expected zero orphaned subtitle_search_grams rows after trimming"
    );

    let catalog = db.conversation_catalog().unwrap();
    assert!(
        catalog
            .conversations
            .iter()
            .all(|conv| conv.id != ended_conv_id),
        "expected ended conversation emptied by trim to be removed"
    );
}

#[test]
fn single_row_retention_still_retains_cached_subtitle_bytes() {
    let (_path, mut db) = open_temp_db("single-row-cache-retention");
    for index in 0..4 {
        let text = format!("line {index} {}", "x".repeat(16_000));
        db.add_subtitle(&subtitle(&text)).unwrap();
    }
    db.reset_storage_query_counts();

    let trimmed = db.set_subtitle_history_max_bytes(1).unwrap();
    assert!(trimmed);
    assert_eq!(db.subtitle_history(10).unwrap().len(), 1);
    assert_eq!(db.trim_count_query_count(), 1);
    assert!(db.cached_subtitle_bytes.get().is_some());
    assert_eq!(db.pending_subtitle_bytes.get(), 0);
}
