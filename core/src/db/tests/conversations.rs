use super::*;
use crate::db::conversations::TitleRequestError;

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

#[test]
fn conversation_export_returns_chronological_subtitles_and_translations() {
    let (_path, mut database) = open_temp_db("conversation-export");
    assert!(database.conversation_export("missing").unwrap().is_none());

    let mut first = subtitle("first line");
    first.created_at = "2026-01-01T00:00:01.000000Z".into();
    let first = database.add_subtitle(&first).unwrap();
    let first_id = first.id.unwrap();
    database
        .save_translation(
            first_id,
            &crate::models::SubtitleTranslation {
                source_group: None,
                text: "第一行".into(),
                source_language: Some("en".into()),
                target_language: "zh-CN".into(),
                provider: "openai".into(),
                model: Some("gpt-4o-mini".into()),
                created_at: "2026-01-01T00:00:02.000000Z".into(),
            },
        )
        .unwrap();

    let mut world = subtitle("Cozy Cafe");
    world.source = "world".into();
    world.language = None;
    world.created_at = "2026-01-01T00:00:03.000000Z".into();
    database.add_subtitle(&world).unwrap();

    let mut second = subtitle("second line");
    second.created_at = "2026-01-01T00:00:04.000000Z".into();
    database.add_subtitle(&second).unwrap();

    let exported_id = first.conversation_id.unwrap();
    database
        .update_conversation(&exported_id, Some(Some("Exported Session")), None)
        .unwrap();
    // Create another conversation to ensure export is strictly scoped.
    database.create_conversation().unwrap();
    database
        .add_subtitle(&subtitle("other conversation"))
        .unwrap();

    let exported = database.conversation_export(&exported_id).unwrap().unwrap();
    assert_eq!(exported.conversation.id, exported_id);
    assert_eq!(
        exported.conversation.custom_title.as_deref(),
        Some("Exported Session")
    );
    assert_eq!(
        exported
            .subtitles
            .iter()
            .map(|item| item.text.as_str())
            .collect::<Vec<_>>(),
        ["first line", "Cozy Cafe", "second line"]
    );
    assert_eq!(exported.subtitles[0].translations.len(), 1);
    assert_eq!(exported.subtitles[0].translations[0].text, "第一行");
    assert_eq!(exported.subtitles[1].source, "world");
}
