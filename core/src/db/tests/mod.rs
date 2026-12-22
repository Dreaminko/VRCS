//! Shared test fixtures and domain-specific database test submodules.

use std::io::{Cursor, Write};

use super::*;
use crate::models::{DictionarySource, Subtitle, now_iso8601};

mod conversations;
mod dictionary;
mod migrations;
mod storage;
mod subtitle_search;

fn open_temp_db(name: &str) -> (std::path::PathBuf, Database) {
    let dir = std::env::temp_dir().join(format!("vrcs-db-{}-{}", name, std::process::id()));
    let path = dir.join("vrcs.db");
    let _ = std::fs::remove_file(&path);
    let database = Database::open(&path).unwrap();
    (path, database)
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
    crate::yomitan::import_yomitan_with_progress(db, archive, |_| {}, || false).unwrap()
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
