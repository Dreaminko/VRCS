use super::*;
use crate::db::dictionary::{INSERT_BATCH_SIZE, nocase_prefix_bounds};

#[test]
fn seed_dictionary_lookup_works() {
    let (_path, database) = open_temp_db("seed");
    let entries = database.lookup("こんにちは", 10).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].language, "ja");
    assert!(entries[0].dictionary.is_none());
}

#[test]
fn dictionary_prefix_treats_like_wildcards_as_text() {
    let (_path, database) = open_temp_db("like-wildcards");
    database
        .conn
        .execute(
            "INSERT INTO dictionary(term, language, definition) VALUES (?, 'en', 'test')",
            ["%literal"],
        )
        .unwrap();
    database
        .conn
        .execute(
            "INSERT INTO dictionary(term, language, definition) VALUES (?, 'en', 'test')",
            ["_literal"],
        )
        .unwrap();

    let percent = database.lookup("%", 10).unwrap();
    let underscore = database.lookup("_", 10).unwrap();

    assert_eq!(
        percent
            .iter()
            .map(|entry| entry.term.as_str())
            .collect::<Vec<_>>(),
        ["%literal"]
    );
    assert_eq!(
        underscore
            .iter()
            .map(|entry| entry.term.as_str())
            .collect::<Vec<_>>(),
        ["_literal"]
    );
}

#[test]
fn dictionary_lookup_ranks_shorter_prefixes_first_and_deinflects_queries() {
    let (_path, database) = open_temp_db("deinflect-lookup");
    let db = std::sync::Mutex::new(database);
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    writer.start_file("index.json", options).unwrap();
    writer
        .write_all(br#"{"title":"LookupDict","revision":"1","format":3,"sourceLanguage":"ja","targetLanguage":"en"}"#)
        .unwrap();
    writer.start_file("term_bank_1.json", options).unwrap();
    let entries = serde_json::json!([
        ["食べ放題", "たべほうだい", "", "", 100, ["all-you-can-eat"]],
        ["食べる", "たべる", "", "", 10, ["to eat"]],
        ["走る", "はしる", "", "", 10, ["to run"]],
        ["書く", "かく", "", "", 10, ["to write"]],
        ["高い", "たかい", "", "", 10, ["high; expensive"]],
        ["猫", "ねこ", "", "", 10, ["cat"]],
        ["食", "しょく", "", "", 10, ["meal"]],
        ["書き", "かき", "", "", 10, ["writing"]],
        ["高く", "たかく", "", "", 10, ["highly"]],
        ["話", "はなし", "", "", 10, ["story"]],
        ["話す", "はなす", "", "", 10, ["to speak"]],
        ["今日は", "こんにちは", "", "", 10, ["imported greeting"]],
        ["run", "run", "", "", 10, ["to move quickly"]]
    ]);
    writer.write_all(entries.to_string().as_bytes()).unwrap();
    let archive = writer.finish().unwrap().into_inner();
    import_yomitan(&db, &archive);
    let database = db.into_inner().unwrap();

    let prefix_hits = database.lookup("食べ", 10).unwrap();
    assert_eq!(prefix_hits[0].term, "食べる");
    assert_eq!(prefix_hits[1].term, "食べ放題");

    let imported_reading_hit = &database.lookup("こんにちは", 5).unwrap()[0];
    assert_eq!(imported_reading_hit.term, "今日は");
    assert_eq!(
        imported_reading_hit.dictionary.as_deref(),
        Some("LookupDict")
    );
    assert_eq!(database.lookup("こんに", 5).unwrap()[0].term, "今日は");

    assert_eq!(database.lookup("食べました", 5).unwrap()[0].term, "食べる");
    assert_eq!(database.lookup("走っている", 5).unwrap()[0].term, "走る");
    assert_eq!(database.lookup("書きました", 5).unwrap()[0].term, "書く");
    assert_eq!(database.lookup("話しました", 5).unwrap()[0].term, "話す");
    assert_eq!(database.lookup("高かった", 5).unwrap()[0].term, "高い");
    assert_eq!(database.lookup("猫が", 5).unwrap()[0].term, "猫");
    assert_eq!(database.lookup("running", 5).unwrap()[0].term, "run");

    // A kana headword must not hide kanji entries that share the same reading.
    database
        .conn
        .execute(
            "INSERT INTO dictionary_entries(source_id, term, reading, language, definition, score)
             VALUES ((SELECT id FROM dictionary_sources LIMIT 1), 'たべる', 'たべる', 'ja', 'kana entry', 100)",
            [],
        )
        .unwrap();
    let kana_hits = database.lookup("たべる", 5).unwrap();
    assert!(kana_hits.iter().any(|entry| entry.term == "たべる"));
    assert!(kana_hits.iter().any(|entry| entry.term == "食べる"));
}

#[test]
fn escaped_prefix_lookup_uses_the_term_index() {
    let (_path, database) = open_temp_db("like-plan");
    let (lower, upper) = nocase_prefix_bounds("term");
    let plan = database
        .conn
        .prepare(
            "EXPLAIN QUERY PLAN
             SELECT entries.term, entries.reading, entries.language, entries.definition,
                    sources.title AS dictionary
             FROM dictionary_entries AS entries
             JOIN dictionary_sources AS sources ON sources.id = entries.source_id
             WHERE sources.entry_count > 0
               AND (entries.term >= ?1 COLLATE NOCASE AND entries.term < ?2 COLLATE NOCASE)
             ORDER BY LENGTH(entries.term) ASC, entries.score DESC, entries.id ASC
             LIMIT 10",
        )
        .unwrap()
        .query_map(params![lower, upper.unwrap()], |row| {
            row.get::<_, String>(3)
        })
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap()
        .join(" ");

    assert!(plan.contains("SEARCH"), "{plan}");
    assert!(plan.contains("dictionary_entries_term_idx"), "{plan}");
}

#[test]
fn feature_switches_cancel_dictionary_replacement_without_losing_existing_entries() {
    let (_path, database) = open_temp_db("cancel-import");
    let db = std::sync::Mutex::new(database);
    let archive = dictionary_archive(INSERT_BATCH_SIZE + 1);
    let original = import_yomitan(&db, &archive);
    let cancelled = std::cell::Cell::new(false);
    let result = crate::yomitan::import_yomitan_with_progress(
        &db,
        &archive,
        |progress| {
            if progress > 0.0 {
                cancelled.set(true);
            }
        },
        || cancelled.get(),
    );
    assert!(matches!(result, Err(crate::error::AppError::Conflict(_))));
    let database = db.into_inner().unwrap();
    let sources = database.dictionary_sources().unwrap();
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].id, original.id);
    assert_eq!(sources[0].entry_count, original.entry_count);
    assert_eq!(
        database
            .conn
            .query_row("SELECT COUNT(*) FROM dictionary_entries", [], |row| row
                .get::<_, i64>(0))
            .unwrap(),
        i64::try_from(INSERT_BATCH_SIZE + 1).unwrap()
    );
}

#[test]
fn subtitles_can_be_saved_while_a_dictionary_imports() {
    let (_path, database) = open_temp_db("import-concurrency");
    let db = std::sync::Mutex::new(database);
    let archive = dictionary_archive(INSERT_BATCH_SIZE * 3);
    crate::yomitan::import_yomitan_with_progress(
        &db,
        &archive,
        |progress| {
            let database = db
                .try_lock()
                .expect("import must not hold the database lock");
            database.add_subtitle(&subtitle("during import")).unwrap();
            if progress < 1.0 {
                assert!(database.dictionary_sources().unwrap().is_empty());
            }
        },
        || false,
    )
    .unwrap();
    let database = db.into_inner().unwrap();
    assert!(!database.subtitle_history(100).unwrap().is_empty());
    assert_eq!(database.dictionary_sources().unwrap().len(), 1);
}

#[test]
fn dictionary_import_flushes_full_and_partial_batches() {
    let (_path, database) = open_temp_db("batch-import");
    let db = std::sync::Mutex::new(database);
    let archive = dictionary_archive(INSERT_BATCH_SIZE + 1);

    let mut progress = Vec::new();
    let imported = crate::yomitan::import_yomitan_with_progress(
        &db,
        &archive,
        |value| progress.push(value),
        || false,
    )
    .unwrap();
    let expected = i64::try_from(INSERT_BATCH_SIZE + 1).unwrap();
    assert_eq!(imported.entry_count, expected);
    assert_eq!(progress.first(), Some(&0.0));
    assert_eq!(progress.last(), Some(&1.0));
    assert!(progress.windows(2).all(|pair| pair[0] <= pair[1]));
    assert_eq!(
        db.lock()
            .unwrap()
            .conn
            .query_row("SELECT COUNT(*) FROM dictionary_entries", [], |row| row
                .get::<_, i64>(0))
            .unwrap(),
        expected
    );

    let reimported = import_yomitan(&db, &archive);
    assert_eq!(reimported.title, imported.title);
    assert_eq!(db.lock().unwrap().dictionary_sources().unwrap().len(), 1);
    assert_eq!(
        db.lock()
            .unwrap()
            .conn
            .query_row("SELECT COUNT(*) FROM dictionary_entries", [], |row| row
                .get::<_, i64>(0))
            .unwrap(),
        expected
    );
}
