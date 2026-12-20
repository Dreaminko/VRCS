use super::*;
use crate::models::SubtitleTranslation;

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
