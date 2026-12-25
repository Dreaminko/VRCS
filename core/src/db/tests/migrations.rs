use super::*;
use crate::db::LATEST_SCHEMA_VERSION;
use crate::db::MIGRATION_1_SCHEMA;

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
        LATEST_SCHEMA_VERSION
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
    assert_eq!(version, LATEST_SCHEMA_VERSION);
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
    assert_eq!(version, LATEST_SCHEMA_VERSION);
    let after = db.conversation_catalog().unwrap();
    assert_eq!(after.conversations.len(), before.conversations.len());
    for (after, before) in after.conversations.iter().zip(&before.conversations) {
        assert_eq!(after.id, before.id);
        assert_eq!(after.automatic_title, before.automatic_title);
        assert_eq!(after.summary_icon, None);
    }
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
    assert_eq!(version, LATEST_SCHEMA_VERSION);
    let catalog = reopened.conversation_catalog().unwrap();
    assert_eq!(catalog.conversations[0].summary_text, None);
    assert_eq!(catalog.conversations[0].summary_generation_status, "idle");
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
fn version_18_migrates_v17_database_idempotently_and_preserves_rows_and_facets() {
    use crate::models::{SpeakerIdentity, SubtitleTranslation};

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
    assert_eq!(version, 19);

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
    assert_eq!(version_reopened, LATEST_SCHEMA_VERSION);
    assert_eq!(
        reopened.subtitle_search_facets(None).unwrap().speakers,
        facets_before.speakers
    );
}
