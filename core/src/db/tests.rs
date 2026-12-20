use super::conversations::TitleRequestError;
use super::dictionary::{INSERT_BATCH_SIZE, nocase_prefix_bounds};
use super::*;
use crate::models::{DictionarySource, Subtitle, SubtitleTranslation, now_iso8601};
use std::io::{Cursor, Write};

fn open_temp_db(name: &str) -> (std::path::PathBuf, Database) {
    let dir = std::env::temp_dir().join(format!("vrcs-db-{}-{}", name, std::process::id()));
    let path = dir.join("vrcs.db");
    let _ = std::fs::remove_file(&path);
    let database = Database::open(&path).unwrap();
    (path, database)
}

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

fn subtitle(text: &str) -> Subtitle {
    Subtitle {
        speaker: None,
        id: None,
        conversation_id: None,
        text: text.into(),
        language: Some("ja".into()),
        started_at: None,
        ended_at: None,
        source: "speaker".into(),
        created_at: now_iso8601(),
        translations: Vec::new(),
    }
}

fn import_yomitan(db: &std::sync::Mutex<Database>, archive: &[u8]) -> DictionarySource {
    Database::import_yomitan_with_progress(db, archive, |_| {}, || false).unwrap()
}

fn dictionary_archive(count: usize) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    writer.start_file("index.json", options).unwrap();
    writer
        .write_all(br#"{"title":"BatchDict","revision":"1","format":3}"#)
        .unwrap();
    writer.start_file("term_bank_1.json", options).unwrap();
    let entries = (0..count)
        .map(|index| serde_json::json!([format!("term-{index}"), "", "", "", 0, ["definition"]]))
        .collect::<Vec<_>>();
    writer
        .write_all(serde_json::to_string(&entries).unwrap().as_bytes())
        .unwrap();
    writer.finish().unwrap().into_inner()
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
fn version_3_clears_old_conversations_but_preserves_learning_and_dictionary_data() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("version-1.db");
    let connection = Connection::open(&path).unwrap();
    connection.execute_batch(MIGRATION_1_SCHEMA).unwrap();
    connection
        .execute(
            "INSERT INTO subtitles(text, source, created_at)
             VALUES ('old subtitle', 'speaker', '2026-01-01T00:00:00.000000Z')",
            [],
        )
        .unwrap();
    let subtitle_id = connection.last_insert_rowid();
    connection
        .execute(
            "INSERT INTO subtitle_translations(
                subtitle_id, text, target_language, provider, created_at
             ) VALUES (?1, '旧字幕', 'zh-Hans', 'local', '2026-01-01T00:00:01.000000Z')",
            [subtitle_id],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO dictionary(term, language, definition)
             VALUES ('preserved-term', 'en', 'preserved definition')",
            [],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO learning_items(
                kind, status, source_text, working_text, source_language,
                source_subtitle_ids, dictionary_entries, created_at, updated_at
             ) VALUES (
                'sentence', 'collected', 'preserved learning item',
                'preserved learning item', 'en', ?1, '[]',
                '2026-01-01T00:00:02.000000Z', '2026-01-01T00:00:02.000000Z'
             )",
            [format!("[{subtitle_id}]")],
        )
        .unwrap();
    connection.pragma_update(None, "user_version", 1).unwrap();
    drop(connection);

    let database = Database::open(&path).unwrap();
    let version = database
        .conn
        .query_row("PRAGMA user_version", [], |row| row.get::<_, u32>(0))
        .unwrap();
    let subtitle_count = database
        .conn
        .query_row("SELECT COUNT(*) FROM subtitles", [], |row| {
            row.get::<_, u64>(0)
        })
        .unwrap();
    let translation_count = database
        .conn
        .query_row("SELECT COUNT(*) FROM subtitle_translations", [], |row| {
            row.get::<_, u64>(0)
        })
        .unwrap();
    let metadata_table_count = database
        .conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master
             WHERE type = 'table' AND name = 'conversation_metadata'",
            [],
            |row| row.get::<_, u64>(0),
        )
        .unwrap();
    let definition = database
        .conn
        .query_row(
            "SELECT definition FROM dictionary WHERE term = 'preserved-term'",
            [],
            |row| row.get::<_, String>(0),
        )
        .unwrap();
    let learning_snapshot = database
        .conn
        .query_row(
            "SELECT source_text, source_subtitle_ids FROM learning_items LIMIT 1",
            [],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )
        .unwrap();
    let catalog = database.conversation_catalog().unwrap();

    assert_eq!(version, LATEST_SCHEMA_VERSION);
    assert_eq!(subtitle_count, 0);
    assert_eq!(translation_count, 0);
    assert_eq!(metadata_table_count, 0);
    assert_eq!(definition, "preserved definition");
    assert_eq!(learning_snapshot.0, "preserved learning item");
    assert_eq!(learning_snapshot.1, format!("[{subtitle_id}]"));
    assert_eq!(catalog.conversations.len(), 1);
    assert!(catalog.conversations[0].active);
    assert_eq!(catalog.conversations[0].subtitle_count, 0);
    assert_eq!(catalog.conversations[0].automatic_title, None);
}

#[test]
fn conversation_title_freezes_and_subtitles_use_keyset_pages() {
    let (_path, database) = open_temp_db("conversation-pages");
    let mut first = subtitle("  hello   world from elsewhere  ");
    first.created_at = "2026-01-01T00:00:00.000000Z".into();
    let first = database.add_subtitle(&first).unwrap();
    for index in 1..5 {
        let mut item = subtitle(&format!("line {index}"));
        item.created_at = format!("2026-01-01T00:00:0{index}.000000Z");
        database.add_subtitle(&item).unwrap();
    }

    let catalog = database.conversation_catalog().unwrap();
    let conversation = &catalog.conversations[0];
    assert_eq!(
        conversation.automatic_title.as_deref(),
        Some("hello world fr")
    );
    assert_eq!(conversation.subtitle_count, 5);
    assert_eq!(
        first.conversation_id.as_deref(),
        Some(conversation.id.as_str())
    );

    let latest = database
        .conversation_subtitles(&conversation.id, 2, None)
        .unwrap()
        .unwrap();
    assert_eq!(
        latest
            .items
            .iter()
            .map(|item| item.text.as_str())
            .collect::<Vec<_>>(),
        ["line 4", "line 3"]
    );
    assert!(latest.has_more);
    let older = database
        .conversation_subtitles(&conversation.id, 2, latest.next_before_id)
        .unwrap()
        .unwrap();
    assert_eq!(
        older
            .items
            .iter()
            .map(|item| item.text.as_str())
            .collect::<Vec<_>>(),
        ["line 2", "line 1"]
    );
    assert!(older.has_more);
}

#[test]
fn world_markers_are_stored_without_seeding_titles_or_title_input() {
    let (_path, database) = open_temp_db("world-markers");
    let marker = Subtitle {
        source: "world".into(),
        language: None,
        text: "Cozy Cafe".into(),
        ..subtitle("Cozy Cafe")
    };
    let saved = database.add_subtitle(&marker).unwrap();
    assert_eq!(saved.source, "world");
    let conversation = database
        .conversation_catalog()
        .unwrap()
        .conversations
        .into_iter()
        .find(|conversation| conversation.active)
        .unwrap();
    assert_eq!(conversation.automatic_title, None);
    assert_eq!(
        database
            .conversation_title_input(&conversation.id, true)
            .unwrap(),
        ""
    );

    database.add_subtitle(&subtitle("hello")).unwrap();
    let conversation = database
        .conversation_catalog()
        .unwrap()
        .conversations
        .into_iter()
        .find(|conversation| conversation.active)
        .unwrap();
    assert_eq!(conversation.automatic_title.as_deref(), Some("hello"));
    let title_input = database
        .conversation_title_input(&conversation.id, true)
        .unwrap();
    assert!(title_input.contains("hello"));
    assert!(!title_input.contains("Cozy Cafe"));
    let history = database
        .conversation_subtitles(&conversation.id, 10, None)
        .unwrap()
        .unwrap();
    assert!(
        history
            .items
            .iter()
            .any(|subtitle| subtitle.source == "world" && subtitle.text == "Cozy Cafe")
    );
}

#[test]
fn creating_a_conversation_switches_subsequent_subtitle_ownership() {
    let (_path, mut database) = open_temp_db("conversation-switch");
    let initial_id = database
        .conversation_catalog()
        .unwrap()
        .conversations
        .into_iter()
        .find(|conversation| conversation.active)
        .unwrap()
        .id;
    let reused = database.create_conversation().unwrap();
    assert_eq!(
        reused
            .conversations
            .iter()
            .find(|conversation| conversation.active)
            .unwrap()
            .id,
        initial_id
    );

    let first = database.add_subtitle(&subtitle("first")).unwrap();
    let first_id = first.conversation_id.unwrap();
    let catalog = database.create_conversation().unwrap();
    let active = catalog
        .conversations
        .iter()
        .find(|conversation| conversation.active)
        .unwrap();
    assert_ne!(active.id, first_id);
    let second = database.add_subtitle(&subtitle("second")).unwrap();
    assert_eq!(second.conversation_id.as_deref(), Some(active.id.as_str()));
}

#[test]
fn conversation_titles_are_deduplicated_and_preserve_custom_titles_and_previous_results() {
    let (_path, mut database) = open_temp_db("conversation-titles");
    assert!(
        database
            .create_conversation_with_title(true, false)
            .unwrap()
            .1
            .is_none()
    );
    database
        .add_subtitle(&subtitle("Japanese interview practice"))
        .unwrap();
    let (_, job, _) = database
        .create_conversation_with_title(true, false)
        .unwrap();
    let job = job.unwrap();
    let id = &job.conversation_id;
    assert!(
        database
            .request_conversation_title(id, true, true)
            .unwrap()
            .unwrap()
            .unwrap()
            .1
            .is_none()
    );
    assert!(database.start_conversation_title(&job).unwrap());
    assert!(!database.start_conversation_title(&job).unwrap());
    database
        .update_conversation(id, Some(Some("My title")), Some(Some("star")))
        .unwrap();
    assert!(
        database
            .finish_conversation_title(&job, Ok(("Interview practice", Some("study"), None)))
            .unwrap()
    );
    let catalog = database.conversation_catalog().unwrap();
    let saved = catalog
        .conversations
        .iter()
        .find(|item| &item.id == id)
        .unwrap();
    assert_eq!(saved.custom_title.as_deref(), Some("My title"));
    assert_eq!(saved.summary_title.as_deref(), Some("Interview practice"));
    assert_eq!(saved.summary_icon.as_deref(), Some("study"));
    assert_eq!(saved.icon.as_deref(), Some("star"));
    assert!(matches!(
        database.request_conversation_title(id, true, true),
        Err(crate::error::AppError::Conflict(_))
    ));
    database.update_conversation(id, Some(None), None).unwrap();
    assert!(
        database
            .request_conversation_title(id, false, false)
            .unwrap()
            .unwrap()
            .unwrap()
            .1
            .is_none()
    );
    let retry = database
        .request_conversation_title(id, true, true)
        .unwrap()
        .unwrap()
        .unwrap()
        .1
        .unwrap();
    assert!(database.start_conversation_title(&retry).unwrap());
    assert!(
        !database
            .finish_conversation_title(&job, Ok(("Stale result", Some("game"), None)))
            .unwrap()
    );
    assert!(
        database
            .finish_conversation_title(&retry, Err("conversations.title_timeout"))
            .unwrap()
    );
    let catalog = database.conversation_catalog().unwrap();
    let saved = catalog
        .conversations
        .iter()
        .find(|item| &item.id == id)
        .unwrap();
    assert_eq!(saved.summary_title.as_deref(), Some("Interview practice"));
    assert_eq!(saved.summary_icon.as_deref(), Some("study"));
    assert_eq!(saved.title_generation_status, "failed");

    // Tasks that fail before starting must not leave the conversation pending.
    let queued = database
        .request_conversation_title(id, true, true)
        .unwrap()
        .unwrap()
        .unwrap()
        .1
        .unwrap();
    assert!(
        database
            .finish_conversation_title(&queued, Err("conversations.title_service_failed"))
            .unwrap()
    );
    let catalog = database.conversation_catalog().unwrap();
    let saved = catalog
        .conversations
        .iter()
        .find(|item| &item.id == id)
        .unwrap();
    assert_eq!(saved.title_generation_status, "failed");
    assert_eq!(saved.summary_icon.as_deref(), Some("study"));

    // Regenerating updates summary_icon (including back to "message") without overwriting manual icon.
    let updated_job = database
        .request_conversation_title(id, true, true)
        .unwrap()
        .unwrap()
        .unwrap()
        .1
        .unwrap();
    assert!(database.start_conversation_title(&updated_job).unwrap());
    assert!(
        database
            .finish_conversation_title(&updated_job, Ok(("General chat", Some("message"), None)))
            .unwrap()
    );
    let catalog = database.conversation_catalog().unwrap();
    let saved = catalog
        .conversations
        .iter()
        .find(|item| &item.id == id)
        .unwrap();
    assert_eq!(saved.summary_title.as_deref(), Some("General chat"));
    assert_eq!(saved.summary_icon.as_deref(), Some("message"));
    assert_eq!(saved.icon.as_deref(), Some("star"));
    assert!(
        database
            .request_conversation_title(id, true, true)
            .unwrap()
            .unwrap()
            .unwrap()
            .1
            .is_some()
    );
}

#[test]
fn user_deletions_invalidate_title_jobs_but_quota_trimming_keeps_them() {
    for deletion in ["conversation", "clear", "quota"] {
        let (_path, mut database) = open_temp_db("title-deletion");
        database.add_subtitle(&subtitle("First excerpt")).unwrap();
        database.add_subtitle(&subtitle("Last excerpt")).unwrap();
        let (_, job, _) = database
            .create_conversation_with_title(true, false)
            .unwrap();
        let job = job.unwrap();
        assert!(database.start_conversation_title(&job).unwrap());
        database
            .finish_conversation_title(&job, Ok(("Saved title", None, None)))
            .unwrap();
        let job = database
            .request_conversation_title(&job.conversation_id, true, true)
            .unwrap()
            .unwrap()
            .unwrap()
            .1
            .unwrap();
        assert!(database.start_conversation_title(&job).unwrap());
        match deletion {
            "conversation" => {
                database.delete_conversation(&job.conversation_id).unwrap();
            }
            "clear" => {
                database.clear_subtitle_history().unwrap();
            }
            _ => {
                assert!(database.set_subtitle_history_max_bytes(1).unwrap());
            }
        }
        if deletion == "quota" {
            let catalog = database.conversation_catalog().unwrap();
            let item = catalog
                .conversations
                .iter()
                .find(|item| item.id == job.conversation_id)
                .unwrap();
            assert_eq!(item.title_generation_status, "running");
            assert!(item.summary_title.is_some());
        }
        assert_eq!(
            database
                .finish_conversation_title(&job, Ok(("Late title", None, None)))
                .unwrap(),
            deletion == "quota"
        );
    }
}

#[test]
fn title_input_samples_first_and_last_originals_with_a_strict_unicode_budget() {
    let (_path, mut database) = open_temp_db("title-input");
    let mut source = subtitle("");
    source.speaker = Some(crate::models::SpeakerIdentity {
        id: "private-session-id".into(),
        index: 0,
        display_name: None,
        user_id: None,
    });
    for index in 0..250 {
        source.text = format!("excerpt-{index} {}", "界".repeat(400));
        database.add_subtitle(&source).unwrap();
    }
    let (_, job, _) = database
        .create_conversation_with_title(true, false)
        .unwrap();
    let input = database
        .conversation_title_input(&job.unwrap().conversation_id, true)
        .unwrap();
    assert_eq!(input.lines().count(), 200);
    assert!(input.contains("excerpt-0 ") && input.contains("excerpt-249 "));
    assert!(input.contains("[speaker speaker-1]"));
    assert!(!input.contains("private-session-id"));
    assert!(input.chars().count() <= 24_000);
}

#[test]
fn title_input_ignores_malformed_speaker_indexes() {
    let (_path, mut database) = open_temp_db("title-speakers");
    for speaker in [
        r#"{"id":"a","index":-1}"#,
        r#"{"id":"b","index":1.5}"#,
        r#"{"id":"c","index":"2"}"#,
        r#"{"id":"d","index":3}"#,
    ] {
        let id = database
            .add_subtitle(&subtitle(speaker))
            .unwrap()
            .id
            .unwrap();
        database
            .conn
            .execute(
                "UPDATE subtitles SET speaker = ?1 WHERE id = ?2",
                params![speaker, id],
            )
            .unwrap();
    }
    let (_, job, _) = database
        .create_conversation_with_title(true, false)
        .unwrap();
    let input = database
        .conversation_title_input(&job.unwrap().conversation_id, true)
        .unwrap();
    assert_eq!(input.matches("[speaker] ").count(), 3);
    assert!(input.contains("[speaker speaker-4] "));
}

#[test]
fn empty_transcripts_never_register_title_requests() {
    let (_path, mut database) = open_temp_db("title-empty");
    database.add_subtitle(&subtitle(" \t\n\r ")).unwrap();
    let (catalog, job, _) = database
        .create_conversation_with_title(true, false)
        .unwrap();
    assert!(job.is_none());
    let ended = catalog
        .conversations
        .iter()
        .find(|item| !item.active)
        .unwrap();
    assert!(
        database
            .conversation_title_input(&ended.id, true)
            .unwrap()
            .is_empty()
    );
    assert!(matches!(
        database.request_conversation_title(&ended.id, false, true),
        Ok(Some(Err(TitleRequestError::Empty)))
    ));
    assert!(matches!(
        database.request_conversation_title(&ended.id, false, false),
        Ok(Some(Err(TitleRequestError::Empty)))
    ));
}

#[test]
fn version_8_adds_idle_title_state_without_changing_existing_conversations() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("version-7.db");
    let mut database = Database::open(&path).unwrap();
    let saved = database
        .add_subtitle(&subtitle("Original transcript"))
        .unwrap();
    let id = saved.conversation_id.as_deref().unwrap();
    database
        .update_conversation(id, Some(Some("My title")), Some(Some("star")))
        .unwrap();
    database.create_conversation().unwrap();
    let before = database.conversation_catalog().unwrap();
    database
        .conn
        .execute_batch(
            "ALTER TABLE conversations DROP COLUMN summary_title;
         ALTER TABLE conversations DROP COLUMN title_generation_status;
         ALTER TABLE conversations DROP COLUMN title_generation_error_code;
         ALTER TABLE conversations DROP COLUMN title_generation_request_id;
         PRAGMA user_version = 7;",
        )
        .unwrap();
    drop(database);

    let database = Database::open(&path).unwrap();
    let after = database.conversation_catalog().unwrap();
    assert_eq!(after.conversations.len(), before.conversations.len());
    for (after, before) in after.conversations.iter().zip(&before.conversations) {
        assert_eq!(after.id, before.id);
        assert_eq!(after.custom_title, before.custom_title);
        assert_eq!(after.automatic_title, before.automatic_title);
        assert_eq!(after.icon, before.icon);
        assert_eq!(after.ended_at, before.ended_at);
        assert_eq!(after.subtitle_count, before.subtitle_count);
        assert!(after.summary_title.is_none());
        assert_eq!(after.title_generation_status, "idle");
        assert!(after.title_generation_error_code.is_none());
    }
    assert_eq!(
        database.subtitle(saved.id.unwrap()).unwrap().unwrap().text,
        saved.text
    );
    assert_eq!(
        database
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get::<_, u32>(0))
            .unwrap(),
        super::LATEST_SCHEMA_VERSION
    );
}

#[test]
fn restarting_marks_title_jobs_interrupted_without_removing_successful_titles() {
    let (path, mut database) = open_temp_db("title-restart");
    database.add_subtitle(&subtitle("Original")).unwrap();
    let (_, job, _) = database
        .create_conversation_with_title(true, false)
        .unwrap();
    let job = job.unwrap();
    database.start_conversation_title(&job).unwrap();
    database
        .finish_conversation_title(&job, Ok(("Saved title", Some("coffee"), None)))
        .unwrap();
    database
        .request_conversation_title(&job.conversation_id, true, true)
        .unwrap();
    drop(database);
    let database = Database::open(&path).unwrap();
    let catalog = database.conversation_catalog().unwrap();
    let item = catalog
        .conversations
        .iter()
        .find(|item| item.id == job.conversation_id)
        .unwrap();
    assert_eq!(item.summary_title.as_deref(), Some("Saved title"));
    assert_eq!(item.summary_icon.as_deref(), Some("coffee"));
    assert_eq!(item.title_generation_status, "failed");
    assert_eq!(
        item.title_generation_error_code.as_deref(),
        Some("conversations.title_interrupted")
    );
}

#[test]
fn deleting_active_creates_replacement_before_waiting_writes_continue() {
    let (_path, database) = open_temp_db("conversation-delete-active");
    let shared = std::sync::Arc::new(std::sync::Mutex::new(database));
    let mut database = shared.lock().unwrap();
    let saved = database.add_subtitle(&subtitle("old active")).unwrap();
    let deleted_id = saved.conversation_id.unwrap();
    let writer_database = std::sync::Arc::clone(&shared);
    let writer = std::thread::spawn(move || {
        writer_database
            .lock()
            .unwrap()
            .add_subtitle(&subtitle("after delete"))
            .unwrap()
    });

    database.delete_conversation(&deleted_id).unwrap().unwrap();
    drop(database);
    let saved = writer.join().unwrap();
    let database = shared.lock().unwrap();
    let active_id = database
        .conversation_catalog()
        .unwrap()
        .conversations
        .into_iter()
        .find(|conversation| conversation.active)
        .unwrap()
        .id;
    assert_ne!(saved.conversation_id.as_deref(), Some(deleted_id.as_str()));
    assert_eq!(saved.conversation_id.as_deref(), Some(active_id.as_str()));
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
fn subtitle_search_finds_originals_and_translations_without_duplicates() {
    let (_path, database) = open_temp_db("subtitle-search");
    let first = database
        .add_subtitle(&subtitle("今日は Virtual Market に行きます"))
        .unwrap();
    let second = database
        .add_subtitle(&subtitle("Virtual Market starts soon"))
        .unwrap();
    database
        .save_translation(
            first.id.unwrap(),
            &SubtitleTranslation {
                source_group: None,
                text: "I am going to the virtual market today".into(),
                source_language: Some("ja".into()),
                target_language: "en".into(),
                provider: "local".into(),
                model: None,
                created_at: now_iso8601(),
            },
        )
        .unwrap();

    let page = database.search_subtitles("Virtual Market", 50, 0).unwrap();
    assert_eq!(page.items.len(), 2);
    assert!(!page.has_more);
    assert_eq!(
        page.items
            .iter()
            .map(|hit| hit.subtitle.id.unwrap())
            .collect::<std::collections::HashSet<_>>(),
        [first.id.unwrap(), second.id.unwrap()]
            .into_iter()
            .collect::<std::collections::HashSet<_>>()
    );
    let translated = database.search_subtitles("going to the", 50, 0).unwrap();
    assert_eq!(translated.items.len(), 1);
    assert_eq!(translated.items[0].matched_field, "translation");

    let single_character = database.search_subtitles("今", 50, 0).unwrap();
    assert_eq!(single_character.items.len(), 1);
    assert_eq!(single_character.items[0].subtitle.id, first.id);

    let single_character_translation = database.search_subtitles("g", 50, 0).unwrap();
    assert_eq!(single_character_translation.items.len(), 1);
    assert_eq!(
        single_character_translation.items[0].matched_field,
        "translation"
    );
}

#[test]
fn subtitle_search_index_tracks_updates_and_deletes() {
    let (_path, database) = open_temp_db("subtitle-search-lifecycle");
    let saved = database
        .add_subtitle(&subtitle("searchable phrase"))
        .unwrap();
    let subtitle_id = saved.id.unwrap();
    assert_eq!(
        database
            .search_subtitles("searchable", 10, 0)
            .unwrap()
            .items
            .len(),
        1
    );

    database
        .conn
        .execute(
            "UPDATE subtitles SET text = 'replacement phrase' WHERE id = ?1",
            [subtitle_id],
        )
        .unwrap();
    assert!(
        database
            .search_subtitles("searchable", 10, 0)
            .unwrap()
            .items
            .is_empty()
    );
    assert_eq!(
        database
            .search_subtitles("replacement", 10, 0)
            .unwrap()
            .items
            .len(),
        1
    );

    database
        .conn
        .execute("DELETE FROM subtitles WHERE id = ?1", [subtitle_id])
        .unwrap();
    assert!(
        database
            .search_subtitles("replacement", 10, 0)
            .unwrap()
            .items
            .is_empty()
    );
}

#[test]
fn conversation_context_centers_the_target_and_reports_both_directions() {
    let (_path, database) = open_temp_db("subtitle-context");
    let saved = (0..7)
        .map(|index| {
            database
                .add_subtitle(&subtitle(&format!("context line {index}")))
                .unwrap()
        })
        .collect::<Vec<_>>();
    let conversation_id = saved[0].conversation_id.as_deref().unwrap();
    let target_id = saved[3].id.unwrap();

    let context = database
        .conversation_subtitle_context(conversation_id, target_id, 2)
        .unwrap()
        .unwrap();
    assert_eq!(
        context
            .items
            .iter()
            .map(|item| item.id.unwrap())
            .collect::<Vec<_>>(),
        saved[1..=5]
            .iter()
            .rev()
            .map(|item| item.id.unwrap())
            .collect::<Vec<_>>()
    );
    assert!(context.has_older);
    assert_eq!(context.target_id, target_id);
    assert!(
        database
            .conversation_subtitle_context(conversation_id, saved[6].id.unwrap() + 100, 2)
            .unwrap()
            .is_none()
    );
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
    let result = Database::import_yomitan_with_progress(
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
    Database::import_yomitan_with_progress(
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
    let imported = Database::import_yomitan_with_progress(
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
fn version_4_preserves_existing_version_3_subtitles() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("migration.db");
    let db = Database::open(&path).unwrap();
    let original = db.add_subtitle(&subtitle("Keep existing history")).unwrap();
    db.conn
        .execute_batch(
            "DROP TRIGGER IF EXISTS subtitle_speaker_facets_ai; DROP TRIGGER IF EXISTS subtitle_speaker_facets_ad; DROP TRIGGER IF EXISTS subtitle_speaker_facets_au; DROP INDEX IF EXISTS idx_subtitles_speaker_id; DROP INDEX IF EXISTS idx_subtitles_speaker_user_id; DROP INDEX IF EXISTS idx_subtitles_speaker_display_name_nocase; ALTER TABLE subtitle_translations DROP COLUMN source_group; ALTER TABLE subtitles DROP COLUMN speaker; ALTER TABLE learning_items DROP COLUMN anki_sync_pending; ALTER TABLE learning_items DROP COLUMN analysis_stale; ALTER TABLE learning_items DROP COLUMN draft_stale; ALTER TABLE conversations DROP COLUMN summary_title; ALTER TABLE conversations DROP COLUMN title_generation_status; ALTER TABLE conversations DROP COLUMN title_generation_error_code; ALTER TABLE conversations DROP COLUMN title_generation_request_id; PRAGMA user_version = 3;",
        )
        .unwrap();
    drop(db);
    let db = Database::open(&path).unwrap();
    assert_eq!(
        db.subtitle(original.id.unwrap()).unwrap().unwrap().text,
        original.text
    );
    assert_eq!(
        db.conn
            .query_row("PRAGMA user_version", [], |row| row.get::<_, u32>(0))
            .unwrap(),
        LATEST_SCHEMA_VERSION
    );
}

#[test]
fn version_6_adds_anki_sync_pending_without_touching_exported_items() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("anki-sync.db");
    let db = Database::open(&path).unwrap();
    db.conn
        .execute(
            "INSERT INTO learning_items(
                kind, status, source_text, working_text, anki_note_id, created_at, updated_at
             ) VALUES ('word', 'exported', '学ぶ', '学ぶ', 42, 'now', 'now')",
            [],
        )
        .unwrap();
    db.conn
        .execute_batch(
            "ALTER TABLE learning_items DROP COLUMN anki_sync_pending; ALTER TABLE learning_items DROP COLUMN analysis_stale; ALTER TABLE learning_items DROP COLUMN draft_stale; ALTER TABLE conversations DROP COLUMN summary_title; ALTER TABLE conversations DROP COLUMN title_generation_status; ALTER TABLE conversations DROP COLUMN title_generation_error_code; ALTER TABLE conversations DROP COLUMN title_generation_request_id; PRAGMA user_version = 5;",
        )
        .unwrap();
    drop(db);
    let db = Database::open(&path).unwrap();
    let (note_id, pending) = db
        .conn
        .query_row(
            "SELECT anki_note_id, anki_sync_pending FROM learning_items",
            [],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, bool>(1)?)),
        )
        .unwrap();
    assert_eq!(note_id, 42);
    assert!(!pending);
}

#[test]
fn version_5_preserves_history_and_round_trips_session_scoped_speakers() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("speakers.db");
    let db = Database::open(&path).unwrap();
    let legacy = db.add_subtitle(&subtitle("Legacy history")).unwrap();
    db.conn
        .execute_batch(
            "DROP TRIGGER IF EXISTS subtitle_speaker_facets_ai; DROP TRIGGER IF EXISTS subtitle_speaker_facets_ad; DROP TRIGGER IF EXISTS subtitle_speaker_facets_au; DROP INDEX IF EXISTS idx_subtitles_speaker_id; DROP INDEX IF EXISTS idx_subtitles_speaker_user_id; DROP INDEX IF EXISTS idx_subtitles_speaker_display_name_nocase; ALTER TABLE subtitles DROP COLUMN speaker; ALTER TABLE learning_items DROP COLUMN anki_sync_pending; ALTER TABLE learning_items DROP COLUMN analysis_stale; ALTER TABLE learning_items DROP COLUMN draft_stale; ALTER TABLE conversations DROP COLUMN summary_title; ALTER TABLE conversations DROP COLUMN title_generation_status; ALTER TABLE conversations DROP COLUMN title_generation_error_code; ALTER TABLE conversations DROP COLUMN title_generation_request_id; PRAGMA user_version = 4;",
        )
        .unwrap();
    drop(db);
    let db = Database::open(&path).unwrap();
    assert!(
        db.subtitle(legacy.id.unwrap())
            .unwrap()
            .unwrap()
            .speaker
            .is_none()
    );
    let mut item = subtitle("Two speakers");
    item.speaker = Some(crate::models::SpeakerIdentity {
        id: "qwen-session-1".into(),
        index: 1,
        display_name: None,
        user_id: None,
    });
    let saved = db.add_subtitle(&item).unwrap();
    let id = saved.id.unwrap();
    let conversation = saved.conversation_id.as_deref().unwrap();
    // Late names update persisted rows without touching unlabelled history.
    item.speaker.as_mut().unwrap().display_name = Some("测试玩家 <VRC>".into());
    item.speaker.as_mut().unwrap().user_id =
        Some("usr_00000000-0000-4000-8000-000000000007".into());
    db.update_speaker_identity(item.speaker.as_ref().unwrap())
        .unwrap();
    assert!(
        db.subtitle(legacy.id.unwrap())
            .unwrap()
            .unwrap()
            .speaker
            .is_none()
    );
    assert_eq!(db.subtitle(id).unwrap().unwrap().speaker, item.speaker);
    assert_eq!(db.subtitle_history(10).unwrap()[0].speaker, item.speaker);
    assert_eq!(
        db.conversation_subtitles(conversation, 10, None)
            .unwrap()
            .unwrap()
            .items[0]
            .speaker,
        item.speaker
    );
    assert_eq!(
        db.conversation_subtitle_context(conversation, id, 1)
            .unwrap()
            .unwrap()
            .items[0]
            .speaker,
        item.speaker
    );
    assert_eq!(
        db.search_subtitles("speakers", 10, 0).unwrap().items[0]
            .subtitle
            .speaker,
        item.speaker
    );
    drop(db);
    assert_eq!(
        Database::open(&path)
            .unwrap()
            .subtitle(id)
            .unwrap()
            .unwrap()
            .speaker,
        item.speaker
    );
}

#[test]
fn version_13_maintains_conversation_subtitle_count_and_updated_at() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("v13-catalog.db");
    let db = Database::open(&path).unwrap();

    let mut first = subtitle("First line");
    first.created_at = "2026-12-06T10:00:00Z".into();
    let saved_first = db.add_subtitle(&first).unwrap();

    let mut second = subtitle("Second line");
    second.created_at = "2026-12-06T10:05:00Z".into();
    let saved_second = db.add_subtitle(&second).unwrap();

    let mut older = subtitle("Out of order older line");
    older.created_at = "2026-12-06T09:59:00Z".into();
    let saved_older = db.add_subtitle(&older).unwrap();

    let catalog = db.conversation_catalog().unwrap();
    assert_eq!(catalog.conversations[0].subtitle_count, 3);
    assert_eq!(catalog.conversations[0].updated_at, "2026-12-06T10:05:00Z");

    // Simulate a v12 database without subtitle_count/triggers and verify upgrade backfill.
    db.conn
        .execute_batch(
            "DROP TRIGGER IF EXISTS conversations_subtitle_count_ai;
             DROP TRIGGER IF EXISTS conversations_subtitle_count_ad;
             DROP TRIGGER IF EXISTS conversations_subtitle_count_au;
             DROP INDEX IF EXISTS idx_subtitles_conversation_created_at;
             ALTER TABLE conversations DROP COLUMN subtitle_count;
             UPDATE conversations SET updated_at = 'stale';
             PRAGMA user_version = 12;",
        )
        .unwrap();
    drop(db);

    let mut db = Database::open(&path).unwrap();
    let catalog = db.conversation_catalog().unwrap();
    assert_eq!(catalog.conversations[0].subtitle_count, 3);
    assert_eq!(catalog.conversations[0].updated_at, "2026-12-06T10:05:00Z");

    // Deleting the newest row recomputes updated_at from remaining rows.
    db.conn
        .execute(
            "DELETE FROM subtitles WHERE id = ?1",
            [saved_second.id.unwrap()],
        )
        .unwrap();
    let catalog = db.conversation_catalog().unwrap();
    assert_eq!(catalog.conversations[0].subtitle_count, 2);
    assert_eq!(catalog.conversations[0].updated_at, "2026-12-06T10:00:00Z");

    // Deleting an older row keeps updated_at unchanged.
    db.conn
        .execute(
            "DELETE FROM subtitles WHERE id = ?1",
            [saved_older.id.unwrap()],
        )
        .unwrap();
    let catalog = db.conversation_catalog().unwrap();
    assert_eq!(catalog.conversations[0].subtitle_count, 1);
    assert_eq!(catalog.conversations[0].updated_at, "2026-12-06T10:00:00Z");

    // Switching conversations starts the new active conversation with 0 count.
    let catalog = db.create_conversation().unwrap();
    assert_eq!(catalog.conversations.len(), 2);
    assert_eq!(catalog.conversations[0].subtitle_count, 0);
    assert_eq!(catalog.conversations[1].subtitle_count, 1);
    assert_eq!(
        saved_first.conversation_id.as_deref(),
        Some(catalog.conversations[1].id.as_str())
    );

    // Clearing history resets subtitle_count to 0.
    db.clear_subtitle_history().unwrap();
    let catalog = db.conversation_catalog().unwrap();
    assert_eq!(catalog.conversations.len(), 1);
    assert_eq!(catalog.conversations[0].subtitle_count, 0);
}

#[test]
fn version_14_adds_dictionary_lookup_covering_indexes() {
    let db = Database::open(std::path::Path::new(":memory:")).unwrap();
    let version: u32 = db
        .conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, super::LATEST_SCHEMA_VERSION);
    let mut stmt = db
        .conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'index' AND tbl_name = 'dictionary_entries'")
        .unwrap();
    let names: Vec<String> = stmt
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert!(
        names
            .iter()
            .any(|n| n == "idx_dictionary_entries_term_lookup")
    );
    assert!(
        names
            .iter()
            .any(|n| n == "idx_dictionary_entries_reading_lookup")
    );
}

#[test]
fn version_15_adds_summary_icon_column() {
    let (path, mut db) = open_temp_db("schema-v15");
    db.add_subtitle(&subtitle("Existing conversation")).unwrap();
    db.create_conversation().unwrap();
    let before = db.conversation_catalog().unwrap();
    db.conn
        .execute_batch(
            "ALTER TABLE conversations DROP COLUMN summary_icon;
             PRAGMA user_version = 14;",
        )
        .unwrap();
    drop(db);

    let db = Database::open(&path).unwrap();
    let version: u32 = db
        .conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, super::LATEST_SCHEMA_VERSION);
    let after = db.conversation_catalog().unwrap();
    assert_eq!(after.conversations.len(), before.conversations.len());
    for (after, before) in after.conversations.iter().zip(&before.conversations) {
        assert_eq!(after.id, before.id);
        assert_eq!(after.automatic_title, before.automatic_title);
        assert_eq!(after.summary_icon, None);
    }
}

#[test]
fn filtered_subtitle_search_supports_tokens_metadata_and_facets() {
    use crate::db::subtitle_search::{
        SubtitleMatchField, SubtitleSearchRequest, SubtitleSearchSort,
    };
    use crate::models::SpeakerIdentity;

    let (_path, mut db) = open_temp_db("subtitle-search-filtered");
    let first = db
        .add_subtitle(&Subtitle {
            id: None,
            conversation_id: None,
            text: "Let's visit the cozy coffee shop".into(),
            language: Some("en".into()),
            started_at: None,
            ended_at: None,
            source: "speaker".into(),
            created_at: "2026-12-10T10:00:00Z".into(),
            speaker: Some(SpeakerIdentity {
                id: "sp-alice".into(),
                index: 0,
                display_name: Some("Alice".into()),
                user_id: Some("usr_alice".into()),
            }),
            translations: Vec::new(),
        })
        .unwrap();
    let first_conv = first.conversation_id.clone().unwrap();
    db.save_translation(
        first.id.unwrap(),
        &SubtitleTranslation {
            source_group: None,
            text: "居心地の良いカフェに行こう".into(),
            source_language: Some("en".into()),
            target_language: "ja".into(),
            provider: "local".into(),
            model: None,
            created_at: "2026-12-10T10:00:01Z".into(),
        },
    )
    .unwrap();

    db.add_subtitle(&Subtitle {
        id: None,
        conversation_id: Some(first_conv.clone()),
        text: "Unidentified room chatter".into(),
        language: Some("en".into()),
        started_at: None,
        ended_at: None,
        source: "speaker".into(),
        created_at: "2026-12-10T10:05:00Z".into(),
        speaker: Some(SpeakerIdentity {
            id: "qwen-session-1".into(),
            index: 2,
            display_name: None,
            user_id: None,
        }),
        translations: Vec::new(),
    })
    .unwrap();

    db.create_conversation().unwrap();
    let second = db
        .add_subtitle(&Subtitle {
            id: None,
            conversation_id: None,
            text: "Busy coffee bar noise".into(),
            language: Some("en".into()),
            started_at: None,
            ended_at: None,
            source: "microphone".into(),
            created_at: "2026-12-12T12:00:00Z".into(),
            speaker: Some(SpeakerIdentity {
                id: "sp-bob".into(),
                index: 1,
                display_name: Some("Bob".into()),
                user_id: Some("usr_bob".into()),
            }),
            translations: Vec::new(),
        })
        .unwrap();

    // Multi-word AND + exclusion
    let page = db
        .search_subtitles_filtered(&SubtitleSearchRequest {
            query: Some("coffee -noise".into()),
            limit: 10,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].subtitle.id, first.id);

    // Quoted phrase
    let phrase = db
        .search_subtitles_filtered(&SubtitleSearchRequest {
            query: Some("\"cozy coffee\"".into()),
            limit: 10,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(phrase.items.len(), 1);

    // Short token + match_in translation + target_language
    let trans_only = db
        .search_subtitles_filtered(&SubtitleSearchRequest {
            query: Some("カ".into()),
            match_in: SubtitleMatchField::Translation,
            target_language: Some("ja".into()),
            limit: 10,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(trans_only.items.len(), 1);
    assert_eq!(trans_only.items[0].matched_field, "translation");

    // Filter-only by source + date + sort
    let filter_only = db
        .search_subtitles_filtered(&SubtitleSearchRequest {
            sources: vec!["microphone".into()],
            from: Some("2026-12-11T00:00:00Z".into()),
            sort: SubtitleSearchSort::Oldest,
            limit: 10,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(filter_only.items.len(), 1);
    assert_eq!(filter_only.items[0].subtitle.id, second.id);

    // Conversation + speaker filter
    let by_speaker = db
        .search_subtitles_filtered(&SubtitleSearchRequest {
            conversation_id: Some(first_conv.clone()),
            speaker_id: Some("sp-alice".into()),
            limit: 10,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(by_speaker.items.len(), 1);

    // Facets global vs scoped
    let all_facets = db.subtitle_search_facets(None).unwrap();
    assert_eq!(all_facets.speakers.len(), 2);
    assert_eq!(all_facets.languages, vec!["en"]);

    let scoped_facets = db.subtitle_search_facets(Some(&first_conv)).unwrap();
    assert_eq!(scoped_facets.speakers.len(), 1);
    assert_eq!(scoped_facets.speakers[0].id, "usr_alice");
    assert_eq!(
        scoped_facets.speakers[0].display_name.as_deref(),
        Some("Alice")
    );

    let by_facet_id = db
        .search_subtitles_filtered(&SubtitleSearchRequest {
            speaker_id: Some(scoped_facets.speakers[0].id.clone()),
            limit: 10,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(by_facet_id.items.len(), 1);
    assert_eq!(by_facet_id.items[0].subtitle.id, first.id);
}

#[test]
fn replace_translations_overwrites_old_languages_and_updates_search_index() {
    let (_path, database) = open_temp_db("replace-translations");
    let saved = database
        .add_subtitle(&subtitle("おはようございます"))
        .unwrap();
    let subtitle_id = saved.id.unwrap();
    let initial_en = SubtitleTranslation {
        source_group: None,
        text: "Good morning alpha".into(),
        source_language: Some("ja".into()),
        target_language: "en".into(),
        provider: "deepl".into(),
        model: None,
        created_at: now_iso8601(),
    };
    let initial_ko = SubtitleTranslation {
        source_group: None,
        text: "좋은 아침 beta".into(),
        source_language: Some("ja".into()),
        target_language: "ko".into(),
        provider: "deepl".into(),
        model: None,
        created_at: now_iso8601(),
    };
    database.save_translation(subtitle_id, &initial_en).unwrap();
    database.save_translation(subtitle_id, &initial_ko).unwrap();
    assert_eq!(
        database
            .search_subtitles("alpha", 10, 0)
            .unwrap()
            .items
            .len(),
        1
    );
    assert_eq!(
        database
            .search_subtitles("beta", 10, 0)
            .unwrap()
            .items
            .len(),
        1
    );

    let replacement = SubtitleTranslation {
        source_group: None,
        text: "早上好 gamma".into(),
        source_language: Some("ja".into()),
        target_language: "zh-Hans".into(),
        provider: "openai".into(),
        model: Some("gpt".into()),
        created_at: now_iso8601(),
    };
    database
        .replace_translations(subtitle_id, std::slice::from_ref(&replacement))
        .unwrap();

    let loaded = database.subtitle(subtitle_id).unwrap().unwrap();
    assert_eq!(loaded.translations, vec![replacement]);
    assert!(
        database
            .search_subtitles("alpha", 10, 0)
            .unwrap()
            .items
            .is_empty()
    );
    assert!(
        database
            .search_subtitles("beta", 10, 0)
            .unwrap()
            .items
            .is_empty()
    );
    let matched = database.search_subtitles("gamma", 10, 0).unwrap();
    assert_eq!(matched.items.len(), 1);
    assert_eq!(matched.items[0].matched_field, "translation");
}

#[test]
fn version_16_adds_summary_columns_and_conversation_preview_aggregates_players_and_worlds() {
    use crate::models::SpeakerIdentity;

    let (path, db) = open_temp_db("schema-v16-preview");
    let first = db
        .add_subtitle(&Subtitle {
            id: None,
            conversation_id: None,
            text: "Hello everyone".into(),
            language: Some("en".into()),
            started_at: None,
            ended_at: None,
            source: "speaker".into(),
            created_at: "2026-12-10T10:00:00Z".into(),
            speaker: Some(SpeakerIdentity {
                id: "track-alice-1".into(),
                index: 0,
                display_name: Some("Alice".into()),
                user_id: Some("usr_11111111-1111-4111-8111-111111111111".into()),
            }),
            translations: Vec::new(),
        })
        .unwrap();
    let conv_id = first.conversation_id.clone().unwrap();

    // Same player on chatbox without user_id merges by name; different track merges by user_id.
    db.add_subtitle(&Subtitle {
        id: None,
        conversation_id: Some(conv_id.clone()),
        text: "Typed message".into(),
        language: Some("en".into()),
        started_at: None,
        ended_at: None,
        source: "vrchat_chatbox".into(),
        created_at: "2026-12-10T10:01:00Z".into(),
        speaker: Some(SpeakerIdentity {
            id: "chatbox-alice".into(),
            index: 0,
            display_name: Some("Alice".into()),
            user_id: None,
        }),
        translations: Vec::new(),
    })
    .unwrap();
    db.add_subtitle(&Subtitle {
        id: None,
        conversation_id: Some(conv_id.clone()),
        text: "Unidentified voice".into(),
        language: Some("ja".into()),
        started_at: None,
        ended_at: None,
        source: "speaker".into(),
        created_at: "2026-12-10T10:02:00Z".into(),
        speaker: Some(SpeakerIdentity {
            id: "track-anon-1".into(),
            index: 1,
            display_name: None,
            user_id: None,
        }),
        translations: Vec::new(),
    })
    .unwrap();
    db.add_subtitle(&Subtitle {
        id: None,
        conversation_id: Some(conv_id.clone()),
        text: "Cozy Cafe".into(),
        language: None,
        started_at: None,
        ended_at: None,
        source: "world".into(),
        created_at: "2026-12-10T10:02:30Z".into(),
        speaker: None,
        translations: Vec::new(),
    })
    .unwrap();
    db.add_subtitle(&Subtitle {
        id: None,
        conversation_id: Some(conv_id.clone()),
        text: "Cozy Cafe".into(),
        language: None,
        started_at: None,
        ended_at: None,
        source: "world".into(),
        created_at: "2026-12-10T10:02:40Z".into(),
        speaker: None,
        translations: Vec::new(),
    })
    .unwrap();
    let mic = db
        .add_subtitle(&Subtitle {
            id: None,
            conversation_id: Some(conv_id.clone()),
            text: "My mic reply".into(),
            language: Some("zh".into()),
            started_at: None,
            ended_at: None,
            source: "microphone".into(),
            created_at: "2026-12-10T10:03:00Z".into(),
            speaker: None,
            translations: Vec::new(),
        })
        .unwrap();

    let preview = db.conversation_preview(&conv_id).unwrap().unwrap();
    assert_eq!(preview.total_player_count, 1);
    assert_eq!(preview.players[0].display_name.as_deref(), Some("Alice"));
    assert_eq!(preview.players[0].subtitle_count, 2);
    assert_eq!(
        preview.players[0].sources,
        vec!["speaker", "vrchat_chatbox"]
    );
    assert_eq!(preview.unidentified_speaker_count, 1);
    assert_eq!(preview.self_subtitle_count, 1);
    assert_eq!(preview.worlds, vec!["Cozy Cafe"]);
    assert_eq!(
        preview.recent_excerpt.as_ref().map(|e| e.text.as_str()),
        Some("My mic reply")
    );
    assert_eq!(mic.conversation_id.as_deref(), Some(conv_id.as_str()));

    // Verify v15 -> v16 migration defaults and active summary request.
    db.conn
        .execute_batch(
            "ALTER TABLE conversations DROP COLUMN summary_text;
             ALTER TABLE conversations DROP COLUMN summary_generation_status;
             ALTER TABLE conversations DROP COLUMN summary_generation_error_code;
             ALTER TABLE conversations DROP COLUMN summary_generation_request_id;
             PRAGMA user_version = 15;",
        )
        .unwrap();
    drop(db);

    let reopened = Database::open(&path).unwrap();
    let version: u32 = reopened
        .conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, super::LATEST_SCHEMA_VERSION);
    let catalog = reopened.conversation_catalog().unwrap();
    assert_eq!(catalog.conversations[0].summary_text, None);
    assert_eq!(catalog.conversations[0].summary_generation_status, "idle");
}

#[test]
fn conversation_preview_handles_languages_caps_and_malformed_speaker_json() {
    let (_path, db) = open_temp_db("preview-edge-cases");
    assert!(db.conversation_preview("missing-conv").unwrap().is_none());

    let first = db
        .add_subtitle(&Subtitle {
            id: None,
            conversation_id: None,
            text: "First line".into(),
            language: Some("en".into()),
            started_at: None,
            ended_at: None,
            source: "speaker".into(),
            created_at: "2026-12-10T10:00:00Z".into(),
            speaker: None,
            translations: Vec::new(),
        })
        .unwrap();
    let conv_id = first.conversation_id.clone().unwrap();

    // Drop the expression index on json_extract(speaker, '$.id') so the test can insert
    // malformed speaker JSON rows (e.g., legacy or corrupted rows) and verify graceful fallback.
    db.conn
        .execute_batch("DROP INDEX IF EXISTS idx_subtitles_speaker_id; BEGIN IMMEDIATE;")
        .unwrap();
    {
        let mut insert = db
            .conn
            .prepare(
                "INSERT INTO subtitles (conversation_id, text, speaker, language, source, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )
            .unwrap();

        // World row with non-empty language must NOT appear in preview.languages.
        insert
            .execute(params![
                &conv_id,
                "World With Lang",
                Option::<&str>::None,
                Some("world-only-lang"),
                "world",
                "2026-12-10T10:00:01Z"
            ])
            .unwrap();

        // Malformed speaker JSON, non-object JSON, and null speaker all map to unidentified.
        insert
            .execute(params![
                &conv_id,
                "Broken json",
                Some("{not valid json"),
                Some("   "),
                "speaker",
                "2026-12-10T10:00:02Z"
            ])
            .unwrap();
        insert
            .execute(params![
                &conv_id,
                "Array json",
                Some("[1, 2, 3]"),
                Some(""),
                "vrchat_chatbox",
                "2026-12-10T10:00:03Z"
            ])
            .unwrap();
        // Partial speaker JSON with only `id` (missing `index`, `display_name`, `user_id`).
        insert
            .execute(params![
                &conv_id,
                "Id only",
                Some(r#"{"id":"track-only-id"}"#),
                Some(" ja "),
                "speaker",
                "2026-12-10T10:00:04Z"
            ])
            .unwrap();
        // Partial speaker JSON with `display_name` only (missing `id` and `index`).
        insert
            .execute(params![
                &conv_id,
                "Partial named",
                Some(r#"{"display_name":"Partial Bob"}"#),
                Some("ja"),
                "speaker",
                "2026-12-10T10:00:05Z"
            ])
            .unwrap();
        // Speaker JSON with non-string `id` should still extract `display_name` cleanly.
        insert
            .execute(params![
                &conv_id,
                "Typed id named",
                Some(r#"{"id":42,"display_name":"Partial Bob"}"#),
                Some("ja"),
                "vrchat_chatbox",
                "2026-12-10T10:00:05.5Z"
            ])
            .unwrap();
        // Malformed speaker JSON on microphone/chatbox/world should be ignored cleanly.
        insert
            .execute(params![
                &conv_id,
                "Mic line",
                Some("{ignored"),
                Some("ko"),
                "microphone",
                "2026-12-10T10:00:06Z"
            ])
            .unwrap();
        insert
            .execute(params![
                &conv_id,
                "Chatbox line",
                Some("{ignored"),
                Some("fr"),
                "chatbox",
                "2026-12-10T10:00:07Z"
            ])
            .unwrap();

        // Add more distinct languages to exceed the 10-language cap (we already have:
        // "en", " ja ", "ja", "ko", "fr" = 5).
        for idx in 0..8 {
            let lang = format!("lang-{idx:02}");
            insert
                .execute(params![
                    &conv_id,
                    format!("Lang line {idx}"),
                    Option::<&str>::None,
                    Some(lang),
                    "microphone",
                    format!("2026-12-10T10:01:{idx:02}Z")
                ])
                .unwrap();
        }

        // Add 105 distinct worlds (plus duplicates and blank world text) to exceed the 100-world cap.
        // Note: "World With Lang" was already added above, so we have 106 unique valid worlds total.
        insert
            .execute(params![
                &conv_id,
                "   ",
                Option::<&str>::None,
                Option::<&str>::None,
                "world",
                "2026-12-10T10:02:00Z"
            ])
            .unwrap();
        for idx in 1..=105 {
            let world_name = format!("World {idx:03}");
            insert
                .execute(params![
                    &conv_id,
                    &world_name,
                    Option::<&str>::None,
                    Some("ignored-world-lang"),
                    "world",
                    format!("2026-12-10T10:03:{:02}Z", idx % 60)
                ])
                .unwrap();
            // Duplicate immediately to verify deduplication before cap.
            if idx <= 5 {
                insert
                    .execute(params![
                        &conv_id,
                        format!("  {world_name}  "),
                        Option::<&str>::None,
                        Option::<&str>::None,
                        "world",
                        format!("2026-12-10T10:04:{:02}Z", idx % 60)
                    ])
                    .unwrap();
            }
        }
    }
    db.conn.execute_batch("COMMIT;").unwrap();

    let preview = db.conversation_preview(&conv_id).unwrap().unwrap();
    assert_eq!(preview.total_player_count, 1);
    assert_eq!(
        preview.players[0].display_name.as_deref(),
        Some("Partial Bob")
    );
    assert_eq!(preview.players[0].subtitle_count, 2);
    assert_eq!(
        preview.players[0].sources,
        vec!["speaker", "vrchat_chatbox"]
    );
    // Two distinct unidentified buckets: "other:unidentified" and "track-only-id".
    assert_eq!(preview.unidentified_speaker_count, 2);
    // 2 initial mic/chatbox + 8 language mic rows = 10.
    assert_eq!(preview.self_subtitle_count, 10);

    // Languages: capped at 10, excludes "world-only-lang"/"ignored-world-lang" and blanks,
    // preserves raw untrimmed " ja ".
    assert_eq!(preview.languages.len(), 10);
    assert!(!preview.languages.iter().any(|l| l.contains("world")));
    assert!(!preview.languages.iter().any(|l| l.trim().is_empty()));
    assert!(preview.languages.contains(&"en".to_owned()));
    assert!(preview.languages.contains(&" ja ".to_owned()));
    assert!(preview.languages.contains(&"ja".to_owned()));
    assert!(preview.languages.contains(&"ko".to_owned()));
    assert!(preview.languages.contains(&"fr".to_owned()));

    // Worlds: capped at 100 in first-seen id ASC order, deduplicated after sanitization.
    assert_eq!(preview.worlds.len(), 100);
    assert_eq!(preview.worlds[0], "World With Lang");
    assert_eq!(preview.worlds[1], "World 001");
    assert_eq!(preview.worlds[99], "World 099");
}

#[test]
fn conversation_preview_large_conversation_parity_and_latency() {
    let (_path, db) = open_temp_db("preview-large-latency");
    let first = db
        .add_subtitle(&Subtitle {
            id: None,
            conversation_id: None,
            text: "Seed line".into(),
            language: Some("en".into()),
            started_at: None,
            ended_at: None,
            source: "microphone".into(),
            created_at: "2026-12-10T10:00:00Z".into(),
            speaker: None,
            translations: Vec::new(),
        })
        .unwrap();
    let conv_id = first.conversation_id.clone().unwrap();

    let total_rows = 6_000usize;
    db.conn.execute_batch("BEGIN IMMEDIATE;").unwrap();
    {
        let mut insert = db
            .conn
            .prepare(
                "INSERT INTO subtitles (conversation_id, text, speaker, language, source, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )
            .unwrap();
        for i in 0..total_rows {
            let ts = format!(
                "2026-12-10T{:02}:{:02}:{:02}Z",
                10 + (i / 3600),
                (i / 60) % 60,
                i % 60
            );
            match i % 10 {
                0 => {
                    insert
                        .execute(params![
                            &conv_id,
                            format!("World {:02}", i % 15),
                            Option::<&str>::None,
                            Some("world-lang-ignored"),
                            "world",
                            &ts
                        ])
                        .unwrap();
                }
                1 | 2 => {
                    insert
                        .execute(params![
                            &conv_id,
                            format!("Self line {i}"),
                            Option::<&str>::None,
                            Some(if i % 2 == 0 { "en" } else { "ja" }),
                            if i % 10 == 1 { "microphone" } else { "chatbox" },
                            &ts
                        ])
                        .unwrap();
                }
                3 => {
                    insert
                        .execute(params![
                            &conv_id,
                            format!("Anon line {i}"),
                            Some(r#"{"id":"anon-track","index":9}"#),
                            Some("zh"),
                            "speaker",
                            &ts
                        ])
                        .unwrap();
                }
                _ => {
                    let player_idx = i % 25;
                    let speaker_json = format!(
                        r#"{{"id":"track-{player_idx}","index":{player_idx},"display_name":"Player {player_idx:02}","user_id":"usr_{player_idx:08}-1111-4111-8111-111111111111"}}"#
                    );
                    let source = if i % 10 == 4 {
                        "vrchat_chatbox"
                    } else {
                        "speaker"
                    };
                    let lang = match i % 4 {
                        0 => "en",
                        1 => "ja",
                        2 => "ko",
                        _ => "es",
                    };
                    insert
                        .execute(params![
                            &conv_id,
                            format!("Spoken line {i}"),
                            Some(speaker_json),
                            Some(lang),
                            source,
                            &ts
                        ])
                        .unwrap();
                }
            }
        }
    }
    db.conn.execute_batch("COMMIT;").unwrap();

    // Reference baseline implementation mirroring the previous 5-query / 3-scan path
    // to verify exact parity and measure before-vs-after latency on the same dataset.
    let run_baseline_three_scans = || -> (u64, u64, u64, Vec<String>, Vec<String>) {
        use std::collections::{HashMap, HashSet};
        let mut by_user_id: HashMap<String, u64> = HashMap::new();
        let mut unidentified: HashSet<String> = HashSet::new();
        let mut self_count = 0u64;
        {
            let mut stmt = db
                .conn
                .prepare_cached(
                    "SELECT source,
                            CASE WHEN json_valid(speaker) THEN json_extract(speaker, '$.id') END,
                            CASE WHEN json_valid(speaker) THEN json_extract(speaker, '$.display_name') END,
                            CASE WHEN json_valid(speaker) THEN json_extract(speaker, '$.user_id') END,
                            created_at
                     FROM subtitles
                     WHERE conversation_id = ?1
                     ORDER BY id ASC",
                )
                .unwrap();
            let mut rows = stmt.query([&conv_id]).unwrap();
            while let Some(row) = rows.next().unwrap() {
                let source = row.get::<_, String>(0).unwrap();
                if matches!(source.as_str(), "microphone" | "chatbox") {
                    self_count += 1;
                    continue;
                }
                if !matches!(source.as_str(), "speaker" | "vrchat_chatbox") {
                    continue;
                }
                let speaker_id = row
                    .get::<_, Option<String>>(1)
                    .unwrap()
                    .map(|v| v.trim().to_owned())
                    .filter(|v| !v.is_empty());
                let display_name = row
                    .get::<_, Option<String>>(2)
                    .unwrap()
                    .as_deref()
                    .and_then(crate::room_context::sanitize_display_name);
                let user_id = row
                    .get::<_, Option<String>>(3)
                    .unwrap()
                    .map(|v| v.trim().to_owned())
                    .filter(|v| crate::models::is_vrchat_user_id(v));
                let _created_at = row.get::<_, String>(4).unwrap();
                if display_name.is_none() && user_id.is_none() {
                    unidentified.insert(speaker_id.unwrap_or_else(|| "other:unidentified".into()));
                    continue;
                }
                if let Some(uid) = user_id {
                    *by_user_id.entry(uid).or_default() += 1;
                }
            }
        }
        let mut worlds = Vec::new();
        let mut seen_worlds = HashSet::new();
        {
            let mut stmt = db
                .conn
                .prepare_cached(
                    "SELECT text FROM subtitles
                     WHERE conversation_id = ?1 AND source = 'world'
                     ORDER BY id ASC",
                )
                .unwrap();
            let mut rows = stmt.query([&conv_id]).unwrap();
            while let Some(row) = rows.next().unwrap() {
                let raw = row.get::<_, String>(0).unwrap();
                if let Some(world) = crate::room_context::sanitize_world_name(&raw)
                    && seen_worlds.insert(world.clone())
                {
                    worlds.push(world);
                    if worlds.len() >= 100 {
                        break;
                    }
                }
            }
        }
        let languages = {
            let mut stmt = db
                .conn
                .prepare_cached(
                    "SELECT DISTINCT language FROM subtitles
                     WHERE conversation_id = ?1 AND source <> 'world'
                       AND language IS NOT NULL AND trim(language) <> ''
                     LIMIT 10",
                )
                .unwrap();
            stmt.query_map([&conv_id], |row| row.get::<_, String>(0))
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };
        (
            by_user_id.len() as u64,
            unidentified.len() as u64,
            self_count,
            worlds,
            languages,
        )
    };

    // Warm up prepared statements once, then measure before vs after over 10 runs.
    let baseline = run_baseline_three_scans();
    let preview = db.conversation_preview(&conv_id).unwrap().unwrap();
    let iterations = 10u32;

    let baseline_start = std::time::Instant::now();
    for _ in 0..iterations {
        let _ = run_baseline_three_scans();
    }
    let baseline_avg_ms = baseline_start.elapsed().as_secs_f64() * 1000.0 / f64::from(iterations);

    let optimized_start = std::time::Instant::now();
    for _ in 0..iterations {
        let _ = db.conversation_preview(&conv_id).unwrap().unwrap();
    }
    let optimized_avg_ms = optimized_start.elapsed().as_secs_f64() * 1000.0 / f64::from(iterations);

    eprintln!(
        "conversation_preview ({} rows): baseline(3-scan) avg {:.2} ms vs consolidated(1-scan) avg {:.2} ms ({:.2}x)",
        total_rows + 1,
        baseline_avg_ms,
        optimized_avg_ms,
        baseline_avg_ms / optimized_avg_ms.max(0.001)
    );

    assert_eq!(preview.total_player_count, baseline.0);
    assert_eq!(preview.unidentified_speaker_count, baseline.1);
    assert_eq!(preview.self_subtitle_count, baseline.2);
    assert_eq!(preview.worlds, baseline.3);
    let mut actual_langs = preview.languages.clone();
    let mut baseline_langs = baseline.4;
    actual_langs.sort();
    baseline_langs.sort();
    assert_eq!(actual_langs, baseline_langs);

    assert_eq!(preview.total_player_count, 25);
    assert_eq!(preview.unidentified_speaker_count, 1);
    // 1 seed microphone + 1200 (i % 10 in {1, 2}) = 1201
    assert_eq!(preview.self_subtitle_count, 1201);
    assert_eq!(preview.worlds.len(), 3); // i % 10 == 0 => i % 15 in {0, 10, 5}
    assert_eq!(preview.languages.len(), 5); // en, ja, zh, ko, es
    assert!(!preview.languages.contains(&"world-lang-ignored".to_owned()));
    assert_eq!(
        preview.recent_excerpt.as_ref().map(|e| e.text.as_str()),
        Some("Spoken line 5999")
    );
}

fn active_conversation_id(catalog: &super::conversations::ConversationCatalog) -> String {
    catalog
        .conversations
        .iter()
        .find(|conversation| conversation.active)
        .unwrap()
        .id
        .clone()
}

/// Reference baseline implementation that scans `subtitles` directly,
/// used to assert exact output equivalence and measure benchmark speedup.
fn baseline_subtitle_search_facets(
    conn: &Connection,
    conversation_id: Option<&str>,
) -> super::subtitle_search::SubtitleSearchFacets {
    use super::subtitle_search::{SubtitleSearchFacets, SubtitleSearchSpeakerFacet};
    use std::collections::{BTreeSet, HashMap, HashSet};

    let conv = conversation_id.map(str::trim).filter(|v| !v.is_empty());
    let mut by_user_id: HashMap<String, SubtitleSearchSpeakerFacet> = HashMap::new();
    let mut by_name: HashMap<String, SubtitleSearchSpeakerFacet> = HashMap::new();
    let speaker_sql = if conv.is_some() {
        "SELECT
             json_extract(speaker, '$.display_name') AS sp_name,
             json_extract(speaker, '$.user_id') AS sp_uid
         FROM subtitles
         WHERE conversation_id = ?1
           AND speaker IS NOT NULL
           AND json_valid(speaker)
           AND (
               TRIM(COALESCE(json_extract(speaker, '$.display_name'), '')) <> ''
               OR TRIM(COALESCE(json_extract(speaker, '$.user_id'), '')) <> ''
           )
         ORDER BY id DESC"
    } else {
        "SELECT
             json_extract(speaker, '$.display_name') AS sp_name,
             json_extract(speaker, '$.user_id') AS sp_uid
         FROM subtitles
         WHERE speaker IS NOT NULL
           AND json_valid(speaker)
           AND (
               TRIM(COALESCE(json_extract(speaker, '$.display_name'), '')) <> ''
               OR TRIM(COALESCE(json_extract(speaker, '$.user_id'), '')) <> ''
           )
         ORDER BY id DESC"
    };
    let mut statement = conn.prepare(speaker_sql).unwrap();
    let mut rows = if let Some(cid) = conv {
        statement.query([cid]).unwrap()
    } else {
        statement.query([]).unwrap()
    };
    while let Some(row) = rows.next().unwrap() {
        let display_name = row
            .get::<_, Option<String>>(0)
            .unwrap()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty());
        let user_id = row
            .get::<_, Option<String>>(1)
            .unwrap()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty());
        if display_name.is_none()
            && !user_id
                .as_deref()
                .is_some_and(crate::models::is_vrchat_user_id)
        {
            continue;
        }
        if let Some(uid) = user_id {
            by_user_id
                .entry(uid.clone())
                .and_modify(|existing| {
                    if existing.display_name.is_none() {
                        existing.display_name = display_name.clone();
                    }
                })
                .or_insert(SubtitleSearchSpeakerFacet {
                    id: uid.clone(),
                    display_name,
                    user_id: Some(uid),
                });
        } else if let Some(name) = display_name {
            by_name
                .entry(name.to_lowercase())
                .or_insert_with(|| SubtitleSearchSpeakerFacet {
                    id: format!("name:{name}"),
                    display_name: Some(name),
                    user_id: None,
                });
        }
    }
    let known_names: HashSet<String> = by_user_id
        .values()
        .filter_map(|speaker| speaker.display_name.as_deref().map(str::to_lowercase))
        .collect();
    let mut speakers: Vec<SubtitleSearchSpeakerFacet> = by_user_id
        .into_values()
        .chain(
            by_name
                .into_iter()
                .filter(|(key, _)| !known_names.contains(key))
                .map(|(_, facet)| facet),
        )
        .collect();
    speakers.sort_by(|a, b| {
        let a_label = a
            .display_name
            .as_deref()
            .or(a.user_id.as_deref())
            .unwrap_or(&a.id);
        let b_label = b
            .display_name
            .as_deref()
            .or(b.user_id.as_deref())
            .unwrap_or(&b.id);
        a_label
            .to_lowercase()
            .cmp(&b_label.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    speakers.truncate(200);

    let lang_sql = if conv.is_some() {
        "SELECT DISTINCT language FROM subtitles
         WHERE conversation_id = ?1 AND language IS NOT NULL AND TRIM(language) <> ''"
    } else {
        "SELECT DISTINCT language FROM subtitles
         WHERE language IS NOT NULL AND TRIM(language) <> ''"
    };
    let mut lang_stmt = conn.prepare(lang_sql).unwrap();
    let mut lang_rows = if let Some(cid) = conv {
        lang_stmt.query([cid]).unwrap()
    } else {
        lang_stmt.query([]).unwrap()
    };
    let mut lang_set = BTreeSet::new();
    while let Some(row) = lang_rows.next().unwrap() {
        let lang: String = row.get(0).unwrap();
        let trimmed = lang.trim();
        if !trimmed.is_empty() {
            lang_set.insert(trimmed.to_owned());
        }
    }
    SubtitleSearchFacets {
        speakers,
        languages: lang_set.into_iter().collect(),
    }
}

#[test]
fn version_17_migrates_and_backfills_facet_summary_tables_with_exact_equivalence() {
    use crate::models::SpeakerIdentity;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("schema-v16-to-v17.db");
    let mut db = Database::open(&path).unwrap();

    // Simulate an existing v16 database without facet tables or triggers.
    db.conn
        .execute_batch(
            "DROP TRIGGER IF EXISTS subtitle_language_facets_ai;
             DROP TRIGGER IF EXISTS subtitle_language_facets_ad;
             DROP TRIGGER IF EXISTS subtitle_language_facets_au;
             DROP TRIGGER IF EXISTS subtitle_speaker_facets_ai;
             DROP TRIGGER IF EXISTS subtitle_speaker_facets_ad;
             DROP TRIGGER IF EXISTS subtitle_speaker_facets_au;
             DROP TABLE IF EXISTS subtitle_language_facets;
             DROP TABLE IF EXISTS subtitle_speaker_facets;
             PRAGMA user_version = 16;",
        )
        .unwrap();

    let vrc_uid_alice = "usr_11111111-1111-4111-8111-111111111111";
    let vrc_uid_only = "usr_22222222-2222-4222-8222-222222222222";

    // Conversation 1: valid user_id with display_name, name-only collision ("alice"),
    // valid user_id without display_name, invalid user_id without display_name,
    // invalid user_id WITH display_name, blank language, and malformed speaker JSON.
    let first = db
        .add_subtitle(&Subtitle {
            id: None,
            conversation_id: None,
            text: "Hello from Alice".into(),
            language: Some(" en ".into()),
            started_at: None,
            ended_at: None,
            source: "speaker".into(),
            created_at: "2026-12-10T10:00:00Z".into(),
            speaker: Some(SpeakerIdentity {
                id: "track-1".into(),
                index: 0,
                display_name: Some("Alice".into()),
                user_id: Some(vrc_uid_alice.into()),
            }),
            translations: Vec::new(),
        })
        .unwrap();
    let conv1 = first.conversation_id.clone().unwrap();

    db.add_subtitle(&Subtitle {
        id: None,
        conversation_id: Some(conv1.clone()),
        text: "Chatbox collision with Alice".into(),
        language: Some("   ".into()),
        started_at: None,
        ended_at: None,
        source: "vrchat_chatbox".into(),
        created_at: "2026-12-10T10:01:00Z".into(),
        speaker: Some(SpeakerIdentity {
            id: "chatbox-1".into(),
            index: 0,
            display_name: Some("alice".into()),
            user_id: None,
        }),
        translations: Vec::new(),
    })
    .unwrap();
    db.add_subtitle(&Subtitle {
        id: None,
        conversation_id: Some(conv1.clone()),
        text: "Valid VRChat UID without name".into(),
        language: Some("ja".into()),
        started_at: None,
        ended_at: None,
        source: "speaker".into(),
        created_at: "2026-12-10T10:02:00Z".into(),
        speaker: Some(SpeakerIdentity {
            id: "track-2".into(),
            index: 1,
            display_name: None,
            user_id: Some(vrc_uid_only.into()),
        }),
        translations: Vec::new(),
    })
    .unwrap();
    db.add_subtitle(&Subtitle {
        id: None,
        conversation_id: Some(conv1.clone()),
        text: "Invalid user_id without display_name must be excluded".into(),
        language: None,
        started_at: None,
        ended_at: None,
        source: "speaker".into(),
        created_at: "2026-12-10T10:03:00Z".into(),
        speaker: Some(SpeakerIdentity {
            id: "track-3".into(),
            index: 2,
            display_name: None,
            user_id: Some("not_a_vrc_uid".into()),
        }),
        translations: Vec::new(),
    })
    .unwrap();
    db.add_subtitle(&Subtitle {
        id: None,
        conversation_id: Some(conv1.clone()),
        text: "Invalid user_id with display_name stays".into(),
        language: Some("ko".into()),
        started_at: None,
        ended_at: None,
        source: "speaker".into(),
        created_at: "2026-12-10T10:04:00Z".into(),
        speaker: Some(SpeakerIdentity {
            id: "track-4".into(),
            index: 3,
            display_name: Some("Bob".into()),
            user_id: Some("legacy-bob".into()),
        }),
        translations: Vec::new(),
    })
    .unwrap();
    // Legacy non-object JSON speaker row (allowed by idx_subtitles_speaker_id).
    db.conn
        .execute(
            "INSERT INTO subtitles(conversation_id, text, language, source, created_at, speaker)
             VALUES (?1, 'legacy non-object json', 'fr', 'speaker', '2026-12-10T10:05:00Z', '\"not-an-object\"')",
            [&conv1],
        )
        .unwrap();
    // Legacy malformed non-JSON speaker row (inserted without idx_subtitles_speaker_id to verify
    // migration 17 backfill safely skips invalid JSON via json_valid(speaker)).
    db.conn
        .execute("DROP INDEX IF EXISTS idx_subtitles_speaker_id", [])
        .unwrap();
    db.conn
        .execute(
            "INSERT INTO subtitles(conversation_id, text, language, source, created_at, speaker)
             VALUES (?1, 'legacy broken json', 'es', 'speaker', '2026-12-10T10:05:30Z', '{not-json')",
            [&conv1],
        )
        .unwrap();

    // Conversation 2: name-only speaker with two casings + later Alice rename.
    let conv2 = active_conversation_id(&db.create_conversation().unwrap());
    db.add_subtitle(&Subtitle {
        id: None,
        conversation_id: Some(conv2.clone()),
        text: "Older casing".into(),
        language: Some("de".into()),
        started_at: None,
        ended_at: None,
        source: "speaker".into(),
        created_at: "2026-12-11T10:00:00Z".into(),
        speaker: Some(SpeakerIdentity {
            id: "track-5".into(),
            index: 0,
            display_name: Some("charlie".into()),
            user_id: None,
        }),
        translations: Vec::new(),
    })
    .unwrap();
    db.add_subtitle(&Subtitle {
        id: None,
        conversation_id: Some(conv2.clone()),
        text: "Newer casing".into(),
        language: Some("de".into()),
        started_at: None,
        ended_at: None,
        source: "speaker".into(),
        created_at: "2026-12-11T10:01:00Z".into(),
        speaker: Some(SpeakerIdentity {
            id: "track-5".into(),
            index: 0,
            display_name: Some("Charlie".into()),
            user_id: None,
        }),
        translations: Vec::new(),
    })
    .unwrap();
    db.add_subtitle(&Subtitle {
        id: None,
        conversation_id: Some(conv2.clone()),
        text: "Alice without name in newer row".into(),
        language: Some("en".into()),
        started_at: None,
        ended_at: None,
        source: "speaker".into(),
        created_at: "2026-12-11T10:02:00Z".into(),
        speaker: Some(SpeakerIdentity {
            id: "track-6".into(),
            index: 1,
            display_name: None,
            user_id: Some(vrc_uid_alice.into()),
        }),
        translations: Vec::new(),
    })
    .unwrap();

    drop(db);

    // Reopen to trigger v16 -> v17 migration and backfill.
    let migrated = Database::open(&path).unwrap();
    let version: u32 = migrated
        .conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, LATEST_SCHEMA_VERSION);

    for scope in [None, Some(conv1.as_str()), Some(conv2.as_str())] {
        let actual = migrated.subtitle_search_facets(scope).unwrap();
        let expected = baseline_subtitle_search_facets(&migrated.conn, scope);
        assert_eq!(actual.speakers, expected.speakers, "scope={scope:?}");
        assert_eq!(actual.languages, expected.languages, "scope={scope:?}");
    }

    // Verify read-only connection compatibility.
    let read_only = Database::open_read_only(&path).unwrap();
    let ro_global = read_only.subtitle_search_facets(None).unwrap();
    let ro_scoped = read_only.subtitle_search_facets(Some(&conv1)).unwrap();
    assert_eq!(
        ro_global.speakers,
        migrated.subtitle_search_facets(None).unwrap().speakers
    );
    assert_eq!(
        ro_global.languages,
        migrated.subtitle_search_facets(None).unwrap().languages
    );
    assert_eq!(
        ro_scoped.speakers,
        migrated
            .subtitle_search_facets(Some(&conv1))
            .unwrap()
            .speakers
    );
    assert_eq!(
        ro_scoped.languages,
        migrated
            .subtitle_search_facets(Some(&conv1))
            .unwrap()
            .languages
    );
}

#[test]
fn subtitle_facet_summary_tables_stay_synchronized_across_writes_updates_and_deletions() {
    use crate::models::SpeakerIdentity;

    let (_path, mut db) = open_temp_db("facet-sync");
    let uid_alice = "usr_aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
    let uid_bob = "usr_bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";

    // 1. Insert unidentified speaker and resolve via update_speaker_identity.
    let mut sp_alice = SpeakerIdentity {
        id: "session-alice".into(),
        index: 0,
        display_name: None,
        user_id: None,
    };
    let s1 = db
        .add_subtitle(&Subtitle {
            id: None,
            conversation_id: None,
            text: "First line".into(),
            language: Some("en".into()),
            started_at: None,
            ended_at: None,
            source: "speaker".into(),
            created_at: "2026-12-10T10:00:00Z".into(),
            speaker: Some(sp_alice.clone()),
            translations: Vec::new(),
        })
        .unwrap();
    let conv1 = s1.conversation_id.clone().unwrap();
    assert!(db.subtitle_search_facets(None).unwrap().speakers.is_empty());
    assert_eq!(
        db.subtitle_search_facets(None).unwrap().languages,
        vec!["en"]
    );

    // Resolve display_name + user_id.
    sp_alice.display_name = Some("AliceOld".into());
    sp_alice.user_id = Some(uid_alice.into());
    db.update_speaker_identity(&sp_alice).unwrap();
    let facets = db.subtitle_search_facets(None).unwrap();
    assert_eq!(facets.speakers.len(), 1);
    assert_eq!(facets.speakers[0].display_name.as_deref(), Some("AliceOld"));

    // Rename Alice via update_speaker_identity: old name must disappear.
    sp_alice.display_name = Some("AliceNew".into());
    db.update_speaker_identity(&sp_alice).unwrap();
    let facets = db.subtitle_search_facets(None).unwrap();
    assert_eq!(facets.speakers.len(), 1);
    assert_eq!(facets.speakers[0].display_name.as_deref(), Some("AliceNew"));

    // Non-object JSON speaker insert must not fail.
    db.conn
        .execute(
            "INSERT INTO subtitles(conversation_id, text, language, source, created_at, speaker)
             VALUES (?1, 'non-object-json', 'fr', 'speaker', '2026-12-10T10:01:00Z', '[1, 2, 3]')",
            [&conv1],
        )
        .unwrap();
    let malformed_id = db.conn.last_insert_rowid();
    assert_eq!(
        db.subtitle_search_facets(Some(&conv1)).unwrap().languages,
        vec!["en", "fr"]
    );

    // 2. Delete single subtitle (non-object JSON row) -> 'fr' must disappear.
    db.conn
        .execute("DELETE FROM subtitles WHERE id = ?1", [malformed_id])
        .unwrap();
    assert_eq!(
        db.subtitle_search_facets(Some(&conv1)).unwrap().languages,
        vec!["en"]
    );

    // Verify triggers themselves never fail on invalid non-JSON speaker values
    // (dropping the pre-existing idx_subtitles_speaker_id expression index temporarily).
    db.conn
        .execute("DROP INDEX IF EXISTS idx_subtitles_speaker_id", [])
        .unwrap();
    db.conn
        .execute(
            "INSERT INTO subtitles(conversation_id, text, language, source, created_at, speaker)
             VALUES (?1, 'raw-invalid-json', 'pt', 'speaker', '2026-12-10T10:01:30Z', '{not-json')",
            [&conv1],
        )
        .unwrap();
    let raw_invalid_id = db.conn.last_insert_rowid();
    assert_eq!(
        db.subtitle_search_facets(Some(&conv1)).unwrap().languages,
        vec!["en", "pt"]
    );
    db.conn
        .execute(
            "UPDATE subtitles SET speaker = 'still-not-json', language = 'it' WHERE id = ?1",
            [raw_invalid_id],
        )
        .unwrap();
    assert_eq!(
        db.subtitle_search_facets(Some(&conv1)).unwrap().languages,
        vec!["en", "it"]
    );
    db.conn
        .execute("DELETE FROM subtitles WHERE id = ?1", [raw_invalid_id])
        .unwrap();
    assert_eq!(
        db.subtitle_search_facets(Some(&conv1)).unwrap().languages,
        vec!["en"]
    );
    db.conn
        .execute(
            "CREATE INDEX IF NOT EXISTS idx_subtitles_speaker_id
             ON subtitles(json_extract(speaker, '$.id')) WHERE speaker IS NOT NULL",
            [],
        )
        .unwrap();

    // 3. Second conversation with Bob and 'ja', then delete_conversation cascade.
    let conv2 = active_conversation_id(&db.create_conversation().unwrap());
    db.add_subtitle(&Subtitle {
        id: None,
        conversation_id: Some(conv2.clone()),
        text: "Bob in conv2".into(),
        language: Some("ja".into()),
        started_at: None,
        ended_at: None,
        source: "speaker".into(),
        created_at: "2026-12-11T10:00:00Z".into(),
        speaker: Some(SpeakerIdentity {
            id: "session-bob".into(),
            index: 1,
            display_name: Some("Bob".into()),
            user_id: Some(uid_bob.into()),
        }),
        translations: Vec::new(),
    })
    .unwrap();
    assert_eq!(db.subtitle_search_facets(None).unwrap().speakers.len(), 2);
    assert_eq!(
        db.subtitle_search_facets(None).unwrap().languages,
        vec!["en", "ja"]
    );

    db.delete_conversation(&conv2).unwrap();
    let after_conv_delete = db.subtitle_search_facets(None).unwrap();
    assert_eq!(after_conv_delete.speakers.len(), 1);
    assert_eq!(
        after_conv_delete.speakers[0].display_name.as_deref(),
        Some("AliceNew")
    );
    assert_eq!(after_conv_delete.languages, vec!["en"]);

    // 4. Quota trimming removes oldest subtitles and their exclusive facets.
    let baseline_bytes = db.storage_stats().unwrap().used_bytes;
    db.set_subtitle_history_max_bytes(baseline_bytes + 8 * 1024)
        .unwrap();
    for idx in 0..5 {
        let text = format!("large trim line {idx} {}", "z".repeat(20_000));
        db.add_subtitle(&Subtitle {
            id: None,
            conversation_id: None,
            text,
            language: Some(if idx == 4 { "zh".into() } else { "ko".into() }),
            started_at: None,
            ended_at: None,
            source: "speaker".into(),
            created_at: format!("2026-12-12T10:0{idx}:00Z"),
            speaker: Some(SpeakerIdentity {
                id: format!("trim-sp-{idx}"),
                index: idx as u64,
                display_name: Some(format!("TrimSpeaker{idx}")),
                user_id: None,
            }),
            translations: Vec::new(),
        })
        .unwrap();
    }
    let after_trim = db.subtitle_search_facets(None).unwrap();
    let expected_after_trim = baseline_subtitle_search_facets(&db.conn, None);
    assert_eq!(after_trim.speakers, expected_after_trim.speakers);
    assert_eq!(after_trim.languages, expected_after_trim.languages);
    assert_eq!(after_trim.languages, vec!["zh"]);
    assert_eq!(after_trim.speakers.len(), 1);
    assert_eq!(
        after_trim.speakers[0].display_name.as_deref(),
        Some("TrimSpeaker4")
    );

    // 5. Clearing history empties both facet summary tables.
    db.clear_subtitle_history().unwrap();
    let after_clear = db.subtitle_search_facets(None).unwrap();
    assert!(after_clear.speakers.is_empty());
    assert!(after_clear.languages.is_empty());
    let remaining_speaker_rows: i64 = db
        .conn
        .query_row("SELECT COUNT(*) FROM subtitle_speaker_facets", [], |r| {
            r.get(0)
        })
        .unwrap();
    let remaining_lang_rows: i64 = db
        .conn
        .query_row("SELECT COUNT(*) FROM subtitle_language_facets", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(remaining_speaker_rows, 0);
    assert_eq!(remaining_lang_rows, 0);
}

#[test]
fn subtitle_search_facets_truncates_speakers_at_max_limit() {
    use crate::models::SpeakerIdentity;

    let (_path, db) = open_temp_db("facet-truncation");
    let conv_id = active_conversation_id(&db.conversation_catalog().unwrap());
    let tx = db.conn.unchecked_transaction().unwrap();
    {
        let mut stmt = tx
            .prepare(
                "INSERT INTO subtitles(conversation_id, text, language, source, created_at, speaker)
                 VALUES (?1, 'hi', 'en', 'speaker', '2026-12-10T10:00:00Z', ?2)",
            )
            .unwrap();
        for idx in 0..225 {
            let speaker = serde_json::to_string(&SpeakerIdentity {
                id: format!("sp-{idx:03}"),
                index: idx as u64,
                display_name: Some(format!("Speaker {idx:03}")),
                user_id: None,
            })
            .unwrap();
            stmt.execute(params![&conv_id, &speaker]).unwrap();
        }
    }
    tx.commit().unwrap();

    let actual = db.subtitle_search_facets(None).unwrap();
    let expected = baseline_subtitle_search_facets(&db.conn, None);
    assert_eq!(actual.speakers.len(), 200);
    assert_eq!(actual.speakers, expected.speakers);
    assert_eq!(actual.languages, expected.languages);
}

#[test]
fn subtitle_search_facets_explain_query_plan_avoids_subtitles_scan() {
    let (_path, db) = open_temp_db("facet-explain");
    let saved = db.add_subtitle(&subtitle("explain test")).unwrap();
    let conv_id = saved.conversation_id.unwrap();

    let queries: Vec<(&str, Vec<&str>)> = vec![
        (
            "EXPLAIN QUERY PLAN SELECT display_name, user_id FROM subtitle_speaker_facets ORDER BY last_subtitle_id DESC",
            vec![],
        ),
        (
            "EXPLAIN QUERY PLAN SELECT display_name, user_id FROM subtitle_speaker_facets WHERE conversation_id = ?1 ORDER BY last_subtitle_id DESC",
            vec![conv_id.as_str()],
        ),
        (
            "EXPLAIN QUERY PLAN SELECT DISTINCT language FROM subtitle_language_facets",
            vec![],
        ),
        (
            "EXPLAIN QUERY PLAN SELECT language FROM subtitle_language_facets WHERE conversation_id = ?1",
            vec![conv_id.as_str()],
        ),
    ];

    for (sql, args) in queries {
        let mut stmt = db.conn.prepare(sql).unwrap();
        let details: Vec<String> = stmt
            .query_map(rusqlite::params_from_iter(args), |row| {
                row.get::<_, String>(3)
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert!(!details.is_empty(), "expected plan rows for {sql}");
        for detail in &details {
            let lower = detail.to_lowercase();
            assert!(
                !lower.contains("scan subtitles") && !lower.contains("search subtitles"),
                "facet query unexpectedly accessed subtitles table: {sql} -> {detail}"
            );
        }
        assert!(
            details
                .iter()
                .any(|d| d.contains("subtitle_speaker_facets")
                    || d.contains("subtitle_language_facets")),
            "expected plan to reference facet summary table: {sql} -> {details:?}"
        );
    }
}

#[test]
fn subtitle_search_facets_benchmark_on_large_history() {
    use crate::models::SpeakerIdentity;
    use std::time::Instant;

    let (_path, db) = open_temp_db("facet-benchmark");
    let mut conv_ids = Vec::new();
    let first_cid = active_conversation_id(&db.conversation_catalog().unwrap());
    conv_ids.push(first_cid);
    for idx in 1..10 {
        let cid = format!("bench-conv-{idx}");
        db.conn
            .execute(
                "INSERT INTO conversations(id, started_at, ended_at, updated_at, provisional)
                 VALUES (?1, '2026-12-01T00:00:00Z', '2026-12-01T01:00:00Z', '2026-12-01T01:00:00Z', 0)",
                [&cid],
            )
            .unwrap();
        conv_ids.push(cid);
    }

    let languages = ["en", "ja", "ko", "zh", "fr"];
    let speakers: Vec<String> = (0..40)
        .map(|idx| {
            serde_json::to_string(&SpeakerIdentity {
                id: format!("bench-sp-{idx}"),
                index: idx as u64,
                display_name: Some(format!("BenchSpeaker{idx:02}")),
                user_id: Some(format!("usr_{idx:08x}-0000-4000-8000-000000000000")),
            })
            .unwrap()
        })
        .collect();

    let total_rows = 50_000usize;
    let tx = db.conn.unchecked_transaction().unwrap();
    {
        let mut stmt = tx
            .prepare(
                "INSERT INTO subtitles(conversation_id, text, language, source, created_at, speaker)
                 VALUES (?1, ?2, ?3, 'speaker', '2026-12-10T10:00:00Z', ?4)",
            )
            .unwrap();
        for idx in 0..total_rows {
            let cid = &conv_ids[idx % conv_ids.len()];
            let lang = languages[idx % languages.len()];
            let sp = &speakers[idx % speakers.len()];
            stmt.execute(params![cid, "benchmark subtitle line", lang, sp])
                .unwrap();
        }
    }
    tx.commit().unwrap();

    // Warm up caches and verify exact equivalence.
    let expected = baseline_subtitle_search_facets(&db.conn, None);
    let actual = db.subtitle_search_facets(None).unwrap();
    assert_eq!(actual.speakers, expected.speakers);
    assert_eq!(actual.languages, expected.languages);

    let baseline_start = Instant::now();
    let _ = baseline_subtitle_search_facets(&db.conn, None);
    let baseline_elapsed = baseline_start.elapsed();

    let summary_start = Instant::now();
    let _ = db.subtitle_search_facets(None).unwrap();
    let summary_elapsed = summary_start.elapsed();

    eprintln!(
        "subtitle_search_facets(None) on {total_rows} rows: baseline={baseline_elapsed:?}, summary={summary_elapsed:?}, speedup={:.1}x",
        baseline_elapsed.as_secs_f64() / summary_elapsed.as_secs_f64().max(1e-9)
    );
    assert!(
        summary_elapsed < baseline_elapsed,
        "expected summary table query ({summary_elapsed:?}) to be faster than baseline full-table scan ({baseline_elapsed:?})"
    );
}

#[test]
fn short_and_mixed_subtitle_search_uses_indexed_query_plans() {
    use crate::db::subtitle_search::{
        SubtitleMatchField, SubtitleSearchRequest, SubtitleSearchSort,
    };

    let (path, db) = open_temp_db("short-search-query-plan");
    let first = db
        .add_subtitle(&subtitle("今日はVRChatで遊びます"))
        .unwrap();
    db.save_translation(
        first.id.unwrap(),
        &SubtitleTranslation {
            source_group: None,
            text: "Playing VRChat today with friends".into(),
            source_language: Some("ja".into()),
            target_language: "en".into(),
            provider: "local".into(),
            model: None,
            created_at: now_iso8601(),
        },
    )
    .unwrap();

    let reader = Database::open_read_only(&path).unwrap();
    let cases = [
        (
            "1-char CJK",
            SubtitleSearchRequest {
                query: Some("今".into()),
                limit: 30,
                ..Default::default()
            },
            false,
        ),
        (
            "2-char CJK",
            SubtitleSearchRequest {
                query: Some("今日".into()),
                limit: 30,
                ..Default::default()
            },
            false,
        ),
        (
            "multi-short",
            SubtitleSearchRequest {
                query: Some("今 遊".into()),
                sort: SubtitleSearchSort::Oldest,
                limit: 30,
                ..Default::default()
            },
            false,
        ),
        (
            "translation-only short",
            SubtitleSearchRequest {
                query: Some("to".into()),
                match_in: SubtitleMatchField::Translation,
                limit: 30,
                ..Default::default()
            },
            false,
        ),
        (
            "mixed-length",
            SubtitleSearchRequest {
                query: Some("VRChat 今".into()),
                limit: 30,
                ..Default::default()
            },
            true,
        ),
    ];

    for (label, request, expect_fts) in cases {
        let plan = reader.explain_subtitle_search_query_plan(&request).unwrap();
        let joined = plan.join("\n");
        if expect_fts {
            assert!(
                joined.contains("fts VIRTUAL TABLE INDEX"),
                "{label}: expected plan to use subtitle_search_fts, got:\n{joined}"
            );
            assert!(
                joined.contains("SEARCH g EXISTS USING PRIMARY KEY"),
                "{label}: expected plan to probe subtitle_search_grams PK, got:\n{joined}"
            );
        } else {
            assert!(
                joined.contains("SEARCH g0 USING PRIMARY KEY"),
                "{label}: expected plan to search subtitle_search_grams PK, got:\n{joined}"
            );
            assert!(
                !joined.contains("TEMP B-TREE"),
                "{label}: expected streaming GROUP BY/ORDER BY without temp B-tree, got:\n{joined}"
            );
        }
        assert!(
            !joined.contains("SCAN s ") && !joined.contains("SCAN subtitles"),
            "{label}: unexpected full-table scan on subtitles:\n{joined}"
        );
        assert!(
            !joined.contains("SCAN t ") && !joined.contains("SCAN subtitle_translations"),
            "{label}: unexpected full-table scan on subtitle_translations:\n{joined}"
        );
    }
}

#[test]
fn short_and_mixed_subtitle_search_preserves_full_query_semantics() {
    use crate::db::subtitle_search::{
        SubtitleMatchField, SubtitleSearchRequest, SubtitleSearchSort,
    };
    use crate::models::SpeakerIdentity;

    let (path, mut db) = open_temp_db("short-search-semantics");
    let first_conv = db.conversation_catalog().unwrap().conversations[0]
        .id
        .clone();

    let s1 = db
        .add_subtitle(&Subtitle {
            id: None,
            conversation_id: None,
            text: "今日はVRChatで50%オフのカフェへ".into(),
            language: Some("ja".into()),
            started_at: None,
            ended_at: None,
            source: "speaker".into(),
            created_at: "2026-12-10T10:00:00Z".into(),
            speaker: Some(SpeakerIdentity {
                id: "sp-alice".into(),
                index: 0,
                display_name: Some("Alice".into()),
                user_id: Some("usr_alice".into()),
            }),
            translations: Vec::new(),
        })
        .unwrap();
    db.save_translation(
        s1.id.unwrap(),
        &SubtitleTranslation {
            source_group: None,
            text: "Going to a VRChat cafe today (今 50% off)".into(),
            source_language: Some("ja".into()),
            target_language: "en".into(),
            provider: "local".into(),
            model: None,
            created_at: "2026-12-10T10:00:01Z".into(),
        },
    )
    .unwrap();

    let s2 = db
        .add_subtitle(&Subtitle {
            id: None,
            conversation_id: None,
            text: "今夜はnoiseが入るテスト_1".into(),
            language: Some("ja".into()),
            started_at: None,
            ended_at: None,
            source: "speaker".into(),
            created_at: "2026-12-11T10:00:00Z".into(),
            speaker: Some(SpeakerIdentity {
                id: "sp-alice".into(),
                index: 0,
                display_name: Some("Alice".into()),
                user_id: Some("usr_alice".into()),
            }),
            translations: Vec::new(),
        })
        .unwrap();
    db.save_translation(
        s2.id.unwrap(),
        &SubtitleTranslation {
            source_group: None,
            text: "Tonight has noise in VRChat".into(),
            source_language: Some("ja".into()),
            target_language: "en".into(),
            provider: "local".into(),
            model: None,
            created_at: "2026-12-11T10:00:01Z".into(),
        },
    )
    .unwrap();

    db.create_conversation().unwrap();
    let s3 = db
        .add_subtitle(&Subtitle {
            id: None,
            conversation_id: None,
            text: "Hello VRChat friends".into(),
            language: Some("en".into()),
            started_at: None,
            ended_at: None,
            source: "microphone".into(),
            created_at: "2026-12-12T10:00:00Z".into(),
            speaker: Some(SpeakerIdentity {
                id: "sp-bob".into(),
                index: 1,
                display_name: Some("Bob".into()),
                user_id: Some("usr_bob".into()),
            }),
            translations: Vec::new(),
        })
        .unwrap();
    db.save_translation(
        s3.id.unwrap(),
        &SubtitleTranslation {
            source_group: None,
            text: "こんにちは、今日はVRChatのフレンドと話そう".into(),
            source_language: Some("en".into()),
            target_language: "ja".into(),
            provider: "local".into(),
            model: None,
            created_at: "2026-12-12T10:00:01Z".into(),
        },
    )
    .unwrap();

    // Verify all queries work on a read-only connection.
    let reader = Database::open_read_only(&path).unwrap();

    // Single-character CJK with original-over-translation deduplication and newest-first order.
    let single = reader
        .search_subtitles_filtered(&SubtitleSearchRequest {
            query: Some("今".into()),
            limit: 10,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        single
            .items
            .iter()
            .map(|h| (h.subtitle.id, h.matched_field))
            .collect::<Vec<_>>(),
        vec![
            (s3.id, "translation"),
            (s2.id, "original"),
            (s1.id, "original"),
        ]
    );
    assert!(!single.has_more);

    // Pagination + oldest sort on single-character query.
    let page1 = reader
        .search_subtitles_filtered(&SubtitleSearchRequest {
            query: Some("今".into()),
            sort: SubtitleSearchSort::Oldest,
            limit: 2,
            offset: 0,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(page1.items.len(), 2);
    assert!(page1.has_more);
    assert_eq!(page1.items[0].subtitle.id, s1.id);
    assert_eq!(page1.items[1].subtitle.id, s2.id);

    let page2 = reader
        .search_subtitles_filtered(&SubtitleSearchRequest {
            query: Some("今".into()),
            sort: SubtitleSearchSort::Oldest,
            limit: 2,
            offset: 2,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(page2.items.len(), 1);
    assert!(!page2.has_more);
    assert_eq!(page2.items[0].subtitle.id, s3.id);

    // 2-character CJK + quoted short phrase + duplicate token deduplication.
    let two_char = reader
        .search_subtitles_filtered(&SubtitleSearchRequest {
            query: Some("\"今日\" 今日".into()),
            limit: 10,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        two_char
            .items
            .iter()
            .map(|h| (h.subtitle.id, h.matched_field))
            .collect::<Vec<_>>(),
        vec![(s3.id, "translation"), (s1.id, "original")]
    );

    // Case-insensitive 2-char ASCII match and LIKE wildcard literals ('%' and '_').
    let ascii_ci = reader
        .search_subtitles_filtered(&SubtitleSearchRequest {
            query: Some("vr".into()),
            match_in: SubtitleMatchField::Original,
            limit: 10,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(ascii_ci.items.len(), 2);
    assert_eq!(ascii_ci.items[0].subtitle.id, s3.id);
    assert_eq!(ascii_ci.items[1].subtitle.id, s1.id);

    let percent = reader.search_subtitles("%", 10, 0).unwrap();
    assert_eq!(percent.items.len(), 1);
    assert_eq!(percent.items[0].subtitle.id, s1.id);
    assert_eq!(percent.items[0].matched_field, "original");

    let underscore = reader.search_subtitles("_1", 10, 0).unwrap();
    assert_eq!(underscore.items.len(), 1);
    assert_eq!(underscore.items[0].subtitle.id, s2.id);

    // Exclusion on short query.
    let excluded = reader
        .search_subtitles_filtered(&SubtitleSearchRequest {
            query: Some("今 -noise".into()),
            conversation_id: Some(first_conv.clone()),
            limit: 10,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(excluded.items.len(), 1);
    assert_eq!(excluded.items[0].subtitle.id, s1.id);

    // Mixed-length query (3+ char + 1 char) with original-over-translation deduplication.
    let mixed = reader
        .search_subtitles_filtered(&SubtitleSearchRequest {
            query: Some("VRChat 今".into()),
            sort: SubtitleSearchSort::Newest,
            limit: 10,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        mixed
            .items
            .iter()
            .map(|h| (h.subtitle.id, h.matched_field))
            .collect::<Vec<_>>(),
        vec![(s3.id, "translation"), (s1.id, "original")]
    );

    // Mixed-length query with filters (match_in, target_language, speaker_query, date range, exclusion).
    let mixed_filtered = reader
        .search_subtitles_filtered(&SubtitleSearchRequest {
            query: Some("VRChat 今日 -off".into()),
            match_in: SubtitleMatchField::Translation,
            target_language: Some("ja".into()),
            speaker_query: Some("bob".into()),
            from: Some("2026-12-12T00:00:00Z".into()),
            limit: 10,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(mixed_filtered.items.len(), 1);
    assert_eq!(mixed_filtered.items[0].subtitle.id, s3.id);
    assert_eq!(mixed_filtered.items[0].matched_field, "translation");
}

#[test]
fn short_token_index_stays_in_sync_across_writes_and_deletes() {
    let (_path, db) = open_temp_db("short-search-sync");
    let saved = db.add_subtitle(&subtitle("今日は晴れ")).unwrap();
    let sub_id = saved.id.unwrap();
    db.save_translation(
        sub_id,
        &SubtitleTranslation {
            source_group: None,
            text: "Sunny sky".into(),
            source_language: Some("ja".into()),
            target_language: "en".into(),
            provider: "local".into(),
            model: None,
            created_at: now_iso8601(),
        },
    )
    .unwrap();

    assert_eq!(db.search_subtitles("今日", 10, 0).unwrap().items.len(), 1);
    assert_eq!(db.search_subtitles("su", 10, 0).unwrap().items.len(), 1);

    // Update subtitle text directly via SQL.
    db.conn
        .execute(
            "UPDATE subtitles SET text = '明日は雨' WHERE id = ?1",
            [sub_id],
        )
        .unwrap();
    assert!(db.search_subtitles("今日", 10, 0).unwrap().items.is_empty());
    assert_eq!(db.search_subtitles("明日", 10, 0).unwrap().items.len(), 1);

    // Replace translations.
    db.replace_translations(
        sub_id,
        &[SubtitleTranslation {
            source_group: None,
            text: "Rainy day".into(),
            source_language: Some("ja".into()),
            target_language: "en".into(),
            provider: "local".into(),
            model: None,
            created_at: now_iso8601(),
        }],
    )
    .unwrap();
    assert!(db.search_subtitles("su", 10, 0).unwrap().items.is_empty());
    assert_eq!(db.search_subtitles("ra", 10, 0).unwrap().items.len(), 1);

    // Delete subtitle (and cascade delete translations).
    db.conn
        .execute("DELETE FROM subtitles WHERE id = ?1", [sub_id])
        .unwrap();
    let remaining_grams: i64 = db
        .conn
        .query_row("SELECT COUNT(*) FROM subtitle_search_grams", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(remaining_grams, 0);

    // Full clear_subtitle_history also empties subtitle_search_grams.
    db.add_subtitle(&subtitle("桜が咲いた")).unwrap();
    db.clear_subtitle_history().unwrap();
    let after_clear: i64 = db
        .conn
        .query_row("SELECT COUNT(*) FROM subtitle_search_grams", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(after_clear, 0);
}

#[test]
fn short_token_index_backfills_existing_database_once_on_open() {
    let (path, db) = open_temp_db("short-search-backfill");
    let first = db.add_subtitle(&subtitle("今日はVRChat")).unwrap();
    db.save_translation(
        first.id.unwrap(),
        &SubtitleTranslation {
            source_group: None,
            text: "VRChat today (zx)".into(),
            source_language: Some("ja".into()),
            target_language: "en".into(),
            provider: "local".into(),
            model: None,
            created_at: now_iso8601(),
        },
    )
    .unwrap();

    // Simulate a pre-upgrade database that already has subtitle_search_fts but no subtitle_search_grams.
    db.conn
        .execute_batch(
            "DROP TRIGGER subtitle_search_grams_subtitles_ai;
             DROP TRIGGER subtitle_search_grams_subtitles_ad;
             DROP TRIGGER subtitle_search_grams_subtitles_au;
             DROP TRIGGER subtitle_search_grams_translations_ai;
             DROP TRIGGER subtitle_search_grams_translations_ad;
             DROP TRIGGER subtitle_search_grams_translations_au;
             DROP TABLE subtitle_search_grams;",
        )
        .unwrap();
    drop(db);

    // Reopening performs one-time creation and backfill.
    let reopened = Database::open(&path).unwrap();
    let gram_count: i64 = reopened
        .conn
        .query_row("SELECT COUNT(*) FROM subtitle_search_grams", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert!(gram_count > 0);
    drop(reopened);

    // Read-only connection queries backfilled data without write access.
    let reader = Database::open_read_only(&path).unwrap();
    assert_eq!(reader.search_subtitles("今", 10, 0).unwrap().items.len(), 1);
    assert_eq!(
        reader.search_subtitles("今日", 10, 0).unwrap().items.len(),
        1
    );
    assert_eq!(reader.search_subtitles("zx", 10, 0).unwrap().items.len(), 1);
    assert_eq!(
        reader
            .search_subtitles("VRChat 今", 10, 0)
            .unwrap()
            .items
            .len(),
        1
    );
}

#[test]
fn short_token_index_counts_toward_quota_and_reclaims_on_trim() {
    let (_path, mut db) = open_temp_db("short-search-quota");
    for i in 0..400 {
        let saved = db
            .add_subtitle(&subtitle(&format!(
                "会話ログ #{i:04} 今日はVRChatでテスト中 abcdefghij"
            )))
            .unwrap();
        db.save_translation(
            saved.id.unwrap(),
            &SubtitleTranslation {
                source_group: None,
                text: format!("Conversation log #{i:04} testing VRChat today"),
                source_language: Some("ja".into()),
                target_language: "en".into(),
                provider: "local".into(),
                model: None,
                created_at: now_iso8601(),
            },
        )
        .unwrap();
    }

    let grams_bytes: i64 = db
        .conn
        .query_row(
            "SELECT COALESCE(SUM(pgsize), 0)
             FROM dbstat
             WHERE name = 'subtitle_search_grams' AND aggregate = 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(
        grams_bytes > 0,
        "expected subtitle_search_grams to occupy pages in dbstat"
    );
    let stats_before = db.storage_stats().unwrap();
    assert!(
        stats_before.used_bytes >= grams_bytes as u64,
        "expected storage_stats().used_bytes ({}) to include subtitle_search_grams ({grams_bytes})",
        stats_before.used_bytes
    );

    let grams_before: i64 = db
        .conn
        .query_row("SELECT COUNT(*) FROM subtitle_search_grams", [], |row| {
            row.get(0)
        })
        .unwrap();

    // Trim history to half of its current size and verify gram entries are reclaimed with zero orphans.
    let target_quota = stats_before.used_bytes / 2;
    let trimmed = db.set_subtitle_history_max_bytes(target_quota).unwrap();
    assert!(
        trimmed,
        "expected quota enforcement to trim older subtitles"
    );

    let grams_after: i64 = db
        .conn
        .query_row("SELECT COUNT(*) FROM subtitle_search_grams", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert!(
        grams_after < grams_before,
        "expected gram count to shrink after trimming ({grams_after} < {grams_before})"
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
}

#[test]
#[ignore = "repeatable 50k subtitle search latency benchmark"]
fn benchmark_short_token_subtitle_search() {
    use std::time::Instant;

    let (path, db) = open_temp_db("subtitle-search-bench-50k");
    let conv_id = db.conversation_catalog().unwrap().conversations[0]
        .id
        .clone();

    let total_rows: usize = 50_000;
    let insert_start = Instant::now();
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

        let ja_phrases = [
            "おはようございます、みんな元気ですか",
            "バーチャルマーケットに行きましょう",
            "このワールドはとても綺麗ですね",
            "音楽が流れていて心地いい空間です",
            "フレンドと一緒に写真を撮りました",
            "明日のイベントが楽しみですね",
            "日本語と英語の翻訳テストをしています",
            "マイクの音量はちょうどいいですか",
            "アバターの改変が終わりました",
            "カフェでゆっくり話しましょう",
        ];
        let en_phrases = [
            "Good morning everyone, how are you doing",
            "Let us visit the virtual market together",
            "This world looks super nice and cozy",
            "The ambient music feels very relaxing here",
            "We took some photos with friends",
            "Looking forward to tomorrow event",
            "Testing Japanese and English translation quality",
            "Is my microphone volume clear enough",
            "Finished customizing my avatar today",
            "Let us relax and chat at the cafe",
        ];

        for i in 0..total_rows {
            let mut text = format!("{} #{}", ja_phrases[i % ja_phrases.len()], i);
            let mut tr_text = format!("{} #{}", en_phrases[i % en_phrases.len()], i);
            // Make "今" common (~10% of rows)
            if i % 10 == 0 {
                text.push_str(" 今から始めます");
            }
            // Make "今日" moderately common (~2% of rows)
            if i % 50 == 0 {
                text.push_str(" 今日はいい天気");
            }
            // Make "VRChat 今" mixed-length (~0.2% of rows)
            if i % 500 == 0 {
                text.push_str(" VRChat 今");
            }
            // Make "龍" rare (5 hits total)
            if i % 10_000 == 123 {
                text.push_str(" 龍のワールド");
            }
            // Make "zx" rare 2-char in translation (5 hits total)
            if i % 10_000 == 456 {
                tr_text.push_str(" rare zx acronym");
            }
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
    let insert_elapsed = insert_start.elapsed();
    let stats = db.storage_stats().unwrap();
    println!(
        "populated {total_rows} subtitles + translations in {:?} (used_bytes={})",
        insert_elapsed, stats.used_bytes
    );

    let reader = Database::open_read_only(&path).unwrap();
    let cases = [
        ("common 1-char CJK (今)", "今"),
        ("moderate 2-char CJK (今日)", "今日"),
        ("rare 1-char CJK (龍)", "龍"),
        ("zero-hit 1-char CJK (鬱)", "鬱"),
        ("rare 2-char translation (zx)", "zx"),
        ("zero-hit 2-char (qz)", "qz"),
        ("mixed-length (VRChat 今)", "VRChat 今"),
        ("multi-short (今 天気)", "今 天気"),
        ("long-only FTS (VRChat)", "VRChat"),
    ];

    for (label, query) in cases {
        // Warm up once
        let warmup = reader.search_subtitles(query, 30, 0).unwrap();
        let runs = 5;
        let mut times_ms = Vec::with_capacity(runs);
        for _ in 0..runs {
            let start = Instant::now();
            let page = reader.search_subtitles(query, 30, 0).unwrap();
            times_ms.push(start.elapsed().as_secs_f64() * 1000.0);
            assert_eq!(page.items.len(), warmup.items.len());
        }
        times_ms.sort_by(|a, b| a.total_cmp(b));
        let median_ms = times_ms[runs / 2];
        println!(
            "{label:<32} | hits={:<2} has_more={:<5} | median={median_ms:>8.3} ms | min={:>8.3} ms",
            warmup.items.len(),
            warmup.has_more,
            times_ms[0]
        );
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
    use super::storage::adaptive_delete_batch_size;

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

#[test]
fn subtitle_search_filter_only_explain_query_plan_uses_indexes_without_scanning_subtitles() {
    use crate::db::subtitle_search::{SubtitleSearchRequest, SubtitleSearchSort};
    use crate::models::SpeakerIdentity;

    let (path, db) = open_temp_db("filter-only-explain");
    let vrc_uid = "usr_00000000-0000-4000-8000-000000000042";

    let mut sub = subtitle("Hello indexed filter world");
    sub.language = Some("ja".into());
    sub.speaker = Some(SpeakerIdentity {
        id: "session-speaker-1".into(),
        index: 0,
        display_name: Some("Alice".into()),
        user_id: Some(vrc_uid.into()),
    });
    let saved = db.add_subtitle(&sub).unwrap();
    db.save_translation(
        saved.id.unwrap(),
        &SubtitleTranslation {
            text: "你好索引过滤世界".into(),
            source_language: Some("ja".into()),
            target_language: "zh-Hans".into(),
            provider: "local".into(),
            model: None,
            source_group: None,
            created_at: now_iso8601(),
        },
    )
    .unwrap();

    let reader = Database::open_read_only(&path).unwrap();
    for sort in [SubtitleSearchSort::Newest, SubtitleSearchSort::Oldest] {
        let cases: [(&str, SubtitleSearchRequest, &[&str]); 4] = [
            (
                "language",
                SubtitleSearchRequest {
                    language: Some("JA".into()),
                    sort,
                    limit: 30,
                    ..Default::default()
                },
                &["idx_subtitles_language_nocase"],
            ),
            (
                "target_language",
                SubtitleSearchRequest {
                    target_language: Some("ZH-HANS".into()),
                    sort,
                    limit: 30,
                    ..Default::default()
                },
                &[
                    "idx_subtitle_translations_target_language_nocase",
                    "SEARCH s USING INTEGER PRIMARY KEY",
                ],
            ),
            (
                "speaker_id user_id",
                SubtitleSearchRequest {
                    speaker_id: Some(vrc_uid.into()),
                    sort,
                    limit: 30,
                    ..Default::default()
                },
                &[
                    "MERGE (UNION)",
                    "idx_subtitles_speaker_id",
                    "idx_subtitles_speaker_user_id",
                    "SEARCH s USING INTEGER PRIMARY KEY",
                ],
            ),
            (
                "speaker_id name:",
                SubtitleSearchRequest {
                    speaker_id: Some("name:alice".into()),
                    sort,
                    limit: 30,
                    ..Default::default()
                },
                &["idx_subtitles_speaker_display_name_nocase"],
            ),
        ];

        for (label, request, expected_tokens) in cases {
            let plan = reader.explain_subtitle_search_query_plan(&request).unwrap();
            let joined = plan.join("\n");
            assert!(
                !plan.is_empty(),
                "{label} ({sort:?}): expected non-empty EXPLAIN QUERY PLAN"
            );
            assert!(
                !joined.contains("SCAN s ")
                    && !joined.ends_with("SCAN s")
                    && !joined.contains("SCAN subtitles"),
                "{label} ({sort:?}): unexpected full-table scan on subtitles:\n{joined}"
            );
            for token in expected_tokens {
                assert!(
                    joined.contains(token),
                    "{label} ({sort:?}): expected plan to contain `{token}`, got:\n{joined}"
                );
            }
        }
    }
}

#[test]
fn subtitle_search_indexed_filters_preserve_semantics_case_insensitivity_and_malformed_json() {
    use crate::db::subtitle_search::{SubtitleSearchRequest, SubtitleSearchSort};
    use crate::models::SpeakerIdentity;

    let (_path, db) = open_temp_db("indexed-filter-semantics");
    let uid_alice = "usr_00000000-0000-4000-8000-000000000101";

    let mut s1 = subtitle("Alpha greeting");
    s1.language = Some("ja".into());
    s1.speaker = Some(SpeakerIdentity {
        id: "track-alice-1".into(),
        index: 0,
        display_name: Some("  Alice  ".into()),
        user_id: Some(uid_alice.into()),
    });
    let s1 = db.add_subtitle(&s1).unwrap();
    db.save_translation(
        s1.id.unwrap(),
        &SubtitleTranslation {
            text: "Alpha translated zh".into(),
            source_language: Some("ja".into()),
            target_language: "zh-Hans".into(),
            provider: "local".into(),
            model: None,
            source_group: None,
            created_at: now_iso8601(),
        },
    )
    .unwrap();

    let mut s2 = subtitle("Beta greeting");
    s2.language = Some("JA".into());
    s2.speaker = Some(SpeakerIdentity {
        id: "legacy-speaker-42".into(),
        index: 1,
        display_name: Some("Bob".into()),
        user_id: None,
    });
    let s2 = db.add_subtitle(&s2).unwrap();
    db.save_translation(
        s2.id.unwrap(),
        &SubtitleTranslation {
            text: "Beta translated ZH".into(),
            source_language: Some("JA".into()),
            target_language: "ZH-HANS".into(),
            provider: "local".into(),
            model: None,
            source_group: None,
            created_at: now_iso8601(),
        },
    )
    .unwrap();

    let mut s3 = subtitle("Gamma greeting");
    s3.language = Some("en-US".into());
    s3.speaker = Some(SpeakerIdentity {
        id: "dual-id".into(),
        index: 2,
        display_name: Some("ALICE".into()),
        user_id: Some("dual-id".into()),
    });
    let s3 = db.add_subtitle(&s3).unwrap();
    db.save_translation(
        s3.id.unwrap(),
        &SubtitleTranslation {
            text: "Gamma translated EN".into(),
            source_language: Some("en-US".into()),
            target_language: "en".into(),
            provider: "local".into(),
            model: None,
            source_group: None,
            created_at: now_iso8601(),
        },
    )
    .unwrap();

    // Insert a malformed speaker JSON row directly with all v18 indexes active.
    let conv_id = s1.conversation_id.as_deref().unwrap();
    db.conn
        .execute(
            "INSERT INTO subtitles(conversation_id, text, language, source, created_at, speaker)
             VALUES (?1, 'Malformed speaker greeting', 'fr', 'speaker', ?2, '{not-valid-json')",
            params![conv_id, now_iso8601()],
        )
        .unwrap();

    let ids = |page: crate::db::subtitle_search::SubtitleSearchPage| -> Vec<i64> {
        page.items
            .into_iter()
            .filter_map(|hit| hit.subtitle.id)
            .collect()
    };

    // Mixed-case source language with newest-first, oldest-first, and pagination.
    let lang_newest = db
        .search_subtitles_filtered(&SubtitleSearchRequest {
            language: Some("Ja".into()),
            sort: SubtitleSearchSort::Newest,
            limit: 1,
            offset: 0,
            ..Default::default()
        })
        .unwrap();
    assert!(lang_newest.has_more);
    assert_eq!(ids(lang_newest), vec![s2.id.unwrap()]);

    let lang_page2 = db
        .search_subtitles_filtered(&SubtitleSearchRequest {
            language: Some("Ja".into()),
            sort: SubtitleSearchSort::Newest,
            limit: 1,
            offset: 1,
            ..Default::default()
        })
        .unwrap();
    assert!(!lang_page2.has_more);
    assert_eq!(ids(lang_page2), vec![s1.id.unwrap()]);

    let lang_oldest = db
        .search_subtitles_filtered(&SubtitleSearchRequest {
            language: Some("jA".into()),
            sort: SubtitleSearchSort::Oldest,
            limit: 10,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(ids(lang_oldest), vec![s1.id.unwrap(), s2.id.unwrap()]);

    // Mixed-case target language.
    let target_newest = db
        .search_subtitles_filtered(&SubtitleSearchRequest {
            target_language: Some("zh-hans".into()),
            sort: SubtitleSearchSort::Newest,
            limit: 10,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(ids(target_newest), vec![s2.id.unwrap(), s1.id.unwrap()]);

    let target_oldest = db
        .search_subtitles_filtered(&SubtitleSearchRequest {
            target_language: Some("ZH-hans".into()),
            sort: SubtitleSearchSort::Oldest,
            limit: 10,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(ids(target_oldest), vec![s1.id.unwrap(), s2.id.unwrap()]);

    // Speaker by user_id, legacy $.id, dual $.id == $.user_id (deduplicated), and mixed-case name:.
    let by_uid = db
        .search_subtitles_filtered(&SubtitleSearchRequest {
            speaker_id: Some(uid_alice.into()),
            limit: 10,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(ids(by_uid), vec![s1.id.unwrap()]);

    let by_legacy_id = db
        .search_subtitles_filtered(&SubtitleSearchRequest {
            speaker_id: Some("legacy-speaker-42".into()),
            limit: 10,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(ids(by_legacy_id), vec![s2.id.unwrap()]);

    let by_dual_id = db
        .search_subtitles_filtered(&SubtitleSearchRequest {
            speaker_id: Some("dual-id".into()),
            limit: 10,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(ids(by_dual_id), vec![s3.id.unwrap()]);

    let by_name = db
        .search_subtitles_filtered(&SubtitleSearchRequest {
            speaker_id: Some("name:aLiCe".into()),
            sort: SubtitleSearchSort::Oldest,
            limit: 10,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(ids(by_name), vec![s1.id.unwrap(), s3.id.unwrap()]);

    // Combined filters + FTS query preserve exact semantics.
    let combined_fts = db
        .search_subtitles_filtered(&SubtitleSearchRequest {
            query: Some("greeting".into()),
            language: Some("JA".into()),
            target_language: Some("zh-HANS".into()),
            speaker_id: Some("name:alice".into()),
            limit: 10,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(ids(combined_fts), vec![s1.id.unwrap()]);
}

#[test]
fn version_18_migrates_v17_database_idempotently_and_preserves_rows_and_facets() {
    use crate::models::SpeakerIdentity;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("schema-v17-to-v18.db");
    let db = Database::open(&path).unwrap();

    let mut s1 = subtitle("First v17 row");
    s1.language = Some("ja".into());
    s1.speaker = Some(SpeakerIdentity {
        id: "track-1".into(),
        index: 0,
        display_name: Some("Mika".into()),
        user_id: Some("usr_00000000-0000-4000-8000-000000000201".into()),
    });
    let s1 = db.add_subtitle(&s1).unwrap();
    db.save_translation(
        s1.id.unwrap(),
        &SubtitleTranslation {
            text: "First translation".into(),
            source_language: Some("ja".into()),
            target_language: "en".into(),
            provider: "local".into(),
            model: None,
            source_group: None,
            created_at: now_iso8601(),
        },
    )
    .unwrap();

    let conv_id = s1.conversation_id.as_deref().unwrap().to_owned();
    let facets_before = db.subtitle_search_facets(None).unwrap();

    // Downgrade schema state to v17 (removing v18 indexes and inserting a legacy malformed speaker row).
    db.conn
        .execute_batch(
            "DROP INDEX IF EXISTS idx_subtitles_language_nocase;
             DROP INDEX IF EXISTS idx_subtitles_speaker_id;
             DROP INDEX IF EXISTS idx_subtitles_speaker_user_id;
             DROP INDEX IF EXISTS idx_subtitles_speaker_display_name_nocase;
             DROP INDEX IF EXISTS idx_subtitle_translations_target_language_nocase;
             PRAGMA user_version = 17;",
        )
        .unwrap();
    db.conn
        .execute(
            "INSERT INTO subtitles(conversation_id, text, language, source, created_at, speaker)
             VALUES (?1, 'Legacy malformed row', 'en', 'speaker', ?2, '{broken-json')",
            params![conv_id, now_iso8601()],
        )
        .unwrap();
    drop(db);

    // First reopen: migrates v17 -> v18.
    let migrated = Database::open(&path).unwrap();
    let version: u32 = migrated
        .conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, LATEST_SCHEMA_VERSION);
    assert_eq!(version, 18);

    for index_name in [
        "idx_subtitles_language_nocase",
        "idx_subtitles_speaker_id",
        "idx_subtitles_speaker_user_id",
        "idx_subtitles_speaker_display_name_nocase",
        "idx_subtitle_translations_target_language_nocase",
    ] {
        let exists: bool = migrated
            .conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'index' AND name = ?1)",
                [index_name],
                |row| row.get(0),
            )
            .unwrap();
        assert!(exists, "expected v18 index `{index_name}` to exist");
    }

    let row_count: i64 = migrated
        .conn
        .query_row("SELECT COUNT(*) FROM subtitles", [], |row| row.get(0))
        .unwrap();
    assert_eq!(row_count, 2);

    let facets_after = migrated.subtitle_search_facets(None).unwrap();
    assert_eq!(facets_after.speakers, facets_before.speakers);
    assert_eq!(facets_after.languages, vec!["en", "ja"]);
    drop(migrated);

    // Second reopen: idempotent.
    let reopened = Database::open(&path).unwrap();
    let version_reopened: u32 = reopened
        .conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version_reopened, 18);
    assert_eq!(
        reopened.subtitle_search_facets(None).unwrap().speakers,
        facets_before.speakers
    );
}

#[test]
#[ignore = "repeatable 100k subtitle filter-only latency benchmark"]
fn benchmark_filter_only_subtitle_search_100k_rows() {
    use crate::db::subtitle_search::{SubtitleSearchRequest, SubtitleSearchSort};

    let (path, db) = open_temp_db("filter-only-bench-100k");
    let conv_id = db.conversation_catalog().unwrap().conversations[0]
        .id
        .clone();
    let total_rows = 100_000_i64;
    let target_uid = "usr_00000000-0000-4000-8000-000000000099";

    // Disable FTS/gram/facet triggers during bulk fixture load so the 100k fixture builds quickly.
    db.conn
        .execute_batch(
            "DROP TRIGGER IF EXISTS subtitle_search_subtitles_ai;
             DROP TRIGGER IF EXISTS subtitle_search_translations_ai;
             DROP TRIGGER IF EXISTS subtitle_search_grams_subtitles_ai;
             DROP TRIGGER IF EXISTS subtitle_search_grams_translations_ai;
             DROP TRIGGER IF EXISTS subtitle_language_facets_ai;
             DROP TRIGGER IF EXISTS subtitle_speaker_facets_ai;
             DROP TRIGGER IF EXISTS conversations_subtitle_count_ai;",
        )
        .unwrap();

    {
        let tx = db.conn.unchecked_transaction().unwrap();
        let mut sub_stmt = tx
            .prepare(
                "INSERT INTO subtitles(conversation_id, text, language, source, created_at, speaker)
                 VALUES (?1, ?2, ?3, 'speaker', '2026-01-01T00:00:00.000000Z', ?4)",
            )
            .unwrap();
        let mut tr_stmt = tx
            .prepare(
                "INSERT INTO subtitle_translations(
                    subtitle_id, text, source_language, target_language, provider, created_at
                 ) VALUES (?1, ?2, ?3, ?4, 'local', '2026-01-01T00:00:00.000000Z')",
            )
            .unwrap();
        for i in 0..total_rows {
            let lang = match i % 20 {
                0 => "ja",
                1 => "ko",
                _ => "en",
            };
            let speaker = if i % 500 == 0 {
                format!(
                    r#"{{"id":"session-99","index":99,"display_name":"TargetSpeaker","user_id":"{target_uid}"}}"#
                )
            } else {
                let s = i % 200;
                format!(
                    r#"{{"id":"session-{s}","index":{s},"display_name":"Speaker{s}","user_id":"usr_00000000-0000-4000-8000-{s:012}"}}"#
                )
            };
            sub_stmt
                .execute(params![
                    &conv_id,
                    format!("Subtitle line {i}"),
                    lang,
                    speaker
                ])
                .unwrap();
            let sid = tx.last_insert_rowid();
            if i % 4 == 0 {
                let target_lang = if i % 200 == 0 { "zh-Hans" } else { "en" };
                tr_stmt
                    .execute(params![sid, format!("Translated {i}"), lang, target_lang])
                    .unwrap();
            }
        }
        drop(tr_stmt);
        drop(sub_stmt);
        tx.commit().unwrap();
    }

    let reader = Database::open_read_only(&path).unwrap();
    let cases = [
        (
            "language",
            SubtitleSearchRequest {
                language: Some("JA".into()),
                sort: SubtitleSearchSort::Newest,
                limit: 30,
                ..Default::default()
            },
        ),
        (
            "target_language",
            SubtitleSearchRequest {
                target_language: Some("ZH-HANS".into()),
                sort: SubtitleSearchSort::Newest,
                limit: 30,
                ..Default::default()
            },
        ),
        (
            "speaker_id user_id",
            SubtitleSearchRequest {
                speaker_id: Some(target_uid.into()),
                sort: SubtitleSearchSort::Newest,
                limit: 30,
                ..Default::default()
            },
        ),
        (
            "speaker_id name:",
            SubtitleSearchRequest {
                speaker_id: Some("name:targetspeaker".into()),
                sort: SubtitleSearchSort::Newest,
                limit: 30,
                ..Default::default()
            },
        ),
    ];

    for (label, request) in cases {
        let plan = reader.explain_subtitle_search_query_plan(&request).unwrap();
        let joined = plan.join("\n");
        assert!(
            !joined.contains("SCAN s ") && !joined.ends_with("SCAN s"),
            "{label}: unexpected SCAN s:\n{joined}"
        );
        // Warm up once, then measure median of 5 runs.
        let warm = reader.search_subtitles_filtered(&request).unwrap();
        assert_eq!(warm.items.len(), 30, "{label}: expected full page");
        let mut samples_us = Vec::with_capacity(5);
        for _ in 0..5 {
            let start = std::time::Instant::now();
            let page = reader.search_subtitles_filtered(&request).unwrap();
            let elapsed_us = start.elapsed().as_micros();
            assert_eq!(page.items.len(), 30);
            samples_us.push(elapsed_us);
        }
        samples_us.sort_unstable();
        let median_ms = samples_us[2] as f64 / 1000.0;
        eprintln!("[100k bench] {label}: median={median_ms:.3} ms, plan={joined}");
        assert!(
            median_ms < 5.0,
            "{label}: expected median latency < 5 ms on 100k rows, got {median_ms:.3} ms"
        );
    }
}
