//! Conversation preview aggregation (players, worlds, languages, and recent excerpt).

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};

use crate::db::Database;
use crate::error::AppResult;
use crate::models::is_vrchat_user_id;
use crate::room_context::{sanitize_display_name, sanitize_world_name};

#[derive(Debug, Clone, Serialize)]
pub struct ConversationPreviewPlayer {
    pub key: String,
    pub speaker_id: Option<String>,
    pub display_name: Option<String>,
    pub user_id: Option<String>,
    pub search_key: String,
    pub subtitle_count: u64,
    pub sources: Vec<String>,
    pub last_spoke_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConversationPreviewExcerpt {
    pub source: String,
    pub speaker_name: Option<String>,
    pub text: String,
    pub translation: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConversationPreview {
    pub conversation_id: String,
    pub players: Vec<ConversationPreviewPlayer>,
    pub total_player_count: u64,
    pub unidentified_speaker_count: u64,
    pub self_subtitle_count: u64,
    pub worlds: Vec<String>,
    pub languages: Vec<String>,
    pub recent_excerpt: Option<ConversationPreviewExcerpt>,
}

impl Database {
    pub fn conversation_preview(&self, id: &str) -> AppResult<Option<ConversationPreview>> {
        let exists = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM conversations WHERE id = ?1)",
            [id],
            |row| row.get::<_, bool>(0),
        )?;
        if !exists {
            return Ok(None);
        }

        let mut by_user_id: HashMap<String, ConversationPreviewPlayer> = HashMap::new();
        let mut by_name: HashMap<String, ConversationPreviewPlayer> = HashMap::new();
        let mut unidentified_ids: HashSet<String> = HashSet::new();
        let mut self_subtitle_count: u64 = 0;
        let mut worlds = Vec::new();
        let mut seen_worlds = HashSet::new();
        let mut languages = Vec::new();
        let mut seen_languages = HashSet::new();

        {
            let mut stmt = self.conn.prepare_cached(
                "SELECT source,
                        speaker,
                        created_at,
                        language,
                        CASE WHEN source = 'world' THEN text ELSE NULL END
                 FROM subtitles
                 WHERE conversation_id = ?1
                 ORDER BY id ASC",
            )?;
            let mut rows = stmt.query([id])?;
            while let Some(row) = rows.next()? {
                let source = text_column(row, 0)?;
                if source == "world" {
                    if worlds.len() < 100
                        && let Some(raw) = optional_text_column(row, 4)?
                        && let Some(world) = sanitize_world_name(raw)
                        && seen_worlds.insert(world.clone())
                    {
                        worlds.push(world);
                    }
                    continue;
                }

                if languages.len() < 10
                    && let Some(language) = optional_text_column(row, 3)?
                    && !language.trim().is_empty()
                    && !seen_languages.contains(language)
                {
                    let owned = language.to_owned();
                    seen_languages.insert(owned.clone());
                    languages.push(owned);
                }

                if matches!(source, "microphone" | "chatbox") {
                    self_subtitle_count += 1;
                    continue;
                }
                if !matches!(source, "speaker" | "vrchat_chatbox") {
                    continue;
                }

                let parsed_speaker = parse_preview_speaker(optional_text_column(row, 1)?);
                let speaker_id = parsed_speaker
                    .id
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty());
                let display_name = parsed_speaker
                    .display_name
                    .as_deref()
                    .and_then(sanitize_display_name);
                let user_id = parsed_speaker
                    .user_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| is_vrchat_user_id(value));

                if display_name.is_none() && user_id.is_none() {
                    let unidentified_key = speaker_id.unwrap_or("other:unidentified");
                    if !unidentified_ids.contains(unidentified_key) {
                        unidentified_ids.insert(unidentified_key.to_owned());
                    }
                    continue;
                }

                let created_at = text_column(row, 2)?;

                if let Some(uid) = user_id {
                    let entry = if let Some(existing) = by_user_id.get_mut(uid) {
                        existing
                    } else {
                        by_user_id.entry(uid.to_owned()).or_insert_with(|| {
                            ConversationPreviewPlayer {
                                key: uid.to_owned(),
                                speaker_id: speaker_id.map(str::to_owned),
                                display_name: display_name.clone(),
                                user_id: Some(uid.to_owned()),
                                search_key: uid.to_owned(),
                                subtitle_count: 0,
                                sources: Vec::new(),
                                last_spoke_at: created_at.to_owned(),
                            }
                        })
                    };
                    entry.subtitle_count += 1;
                    if !entry.sources.iter().any(|existing| existing == source) {
                        entry.sources.push(source.to_owned());
                    }
                    entry.last_spoke_at.clear();
                    entry.last_spoke_at.push_str(created_at);
                    if display_name.is_some() {
                        entry.display_name = display_name;
                    }
                    if let Some(sid) = speaker_id {
                        entry.speaker_id = Some(sid.to_owned());
                    }
                } else if let Some(name) = display_name {
                    let entry = by_name.entry(name.to_lowercase()).or_insert_with(|| {
                        ConversationPreviewPlayer {
                            key: format!("name:{name}"),
                            speaker_id: speaker_id.map(str::to_owned),
                            display_name: Some(name.clone()),
                            user_id: None,
                            search_key: format!("name:{name}"),
                            subtitle_count: 0,
                            sources: Vec::new(),
                            last_spoke_at: created_at.to_owned(),
                        }
                    });
                    entry.subtitle_count += 1;
                    if !entry.sources.iter().any(|existing| existing == source) {
                        entry.sources.push(source.to_owned());
                    }
                    entry.last_spoke_at.clear();
                    entry.last_spoke_at.push_str(created_at);
                    if let Some(sid) = speaker_id {
                        entry.speaker_id = Some(sid.to_owned());
                    }
                }
            }
        }

        let name_to_uid: HashMap<String, String> = by_user_id
            .iter()
            .filter_map(|(uid, player)| {
                player
                    .display_name
                    .as_deref()
                    .map(|name| (name.to_lowercase(), uid.clone()))
            })
            .collect();
        let mut remaining_named = Vec::new();
        for (lower_name, named) in by_name {
            if let Some(uid) = name_to_uid.get(&lower_name)
                && let Some(target) = by_user_id.get_mut(uid)
            {
                target.subtitle_count += named.subtitle_count;
                for source in named.sources {
                    if !target.sources.contains(&source) {
                        target.sources.push(source);
                    }
                }
                if named.last_spoke_at > target.last_spoke_at {
                    target.last_spoke_at = named.last_spoke_at;
                    if named.speaker_id.is_some() {
                        target.speaker_id = named.speaker_id;
                    }
                }
            } else {
                remaining_named.push(named);
            }
        }

        let mut players: Vec<ConversationPreviewPlayer> =
            by_user_id.into_values().chain(remaining_named).collect();
        players.sort_by(|left, right| {
            right
                .subtitle_count
                .cmp(&left.subtitle_count)
                .then_with(|| right.last_spoke_at.cmp(&left.last_spoke_at))
                .then_with(|| {
                    left.display_name
                        .as_deref()
                        .unwrap_or(&left.key)
                        .to_lowercase()
                        .cmp(
                            &right
                                .display_name
                                .as_deref()
                                .unwrap_or(&right.key)
                                .to_lowercase(),
                        )
                })
        });
        let total_player_count = players.len() as u64;
        players.truncate(200);

        let recent_excerpt = self
            .conn
            .query_row(
                "SELECT s.source,
                        CASE WHEN json_valid(s.speaker) THEN json_extract(s.speaker, '$.display_name') END,
                        s.text,
                        (SELECT t.text FROM subtitle_translations t
                         WHERE t.subtitle_id = s.id ORDER BY t.id ASC LIMIT 1)
                 FROM subtitles s
                 WHERE s.conversation_id = ?1
                   AND s.source <> 'world'
                   AND trim(s.text, char(9, 10, 13, 32)) <> ''
                 ORDER BY s.id DESC
                 LIMIT 1",
                [id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Option<String>>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, Option<String>>(3)?,
                    ))
                },
            )
            .optional()?
            .map(|(source, speaker_name, text, translation)| ConversationPreviewExcerpt {
                source,
                speaker_name: speaker_name.as_deref().and_then(sanitize_display_name),
                text: truncate_excerpt(&text, 160),
                translation: translation
                    .map(|value| truncate_excerpt(&value, 160))
                    .filter(|value| !value.is_empty()),
            });

        Ok(Some(ConversationPreview {
            conversation_id: id.to_owned(),
            players,
            total_player_count,
            unidentified_speaker_count: unidentified_ids.len() as u64,
            self_subtitle_count,
            worlds,
            languages,
            recent_excerpt,
        }))
    }
}

#[derive(Default, Deserialize)]
struct PreviewSpeakerFields<'a> {
    #[serde(default, borrow, deserialize_with = "deserialize_optional_cow")]
    id: Option<Cow<'a, str>>,
    #[serde(default, borrow, deserialize_with = "deserialize_optional_cow")]
    display_name: Option<Cow<'a, str>>,
    #[serde(default, borrow, deserialize_with = "deserialize_optional_cow")]
    user_id: Option<Cow<'a, str>>,
}

fn parse_preview_speaker(raw: Option<&str>) -> PreviewSpeakerFields<'_> {
    raw.and_then(|json| serde_json::from_str::<PreviewSpeakerFields<'_>>(json).ok())
        .unwrap_or_default()
}

fn deserialize_optional_cow<'de, D>(deserializer: D) -> Result<Option<Cow<'de, str>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    struct OptionalCowVisitor;

    impl<'de> serde::de::Visitor<'de> for OptionalCowVisitor {
        type Value = Option<Cow<'de, str>>;

        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("an optional string")
        }

        fn visit_borrowed_str<E>(self, value: &'de str) -> Result<Self::Value, E> {
            Ok(Some(Cow::Borrowed(value)))
        }

        fn visit_str<E>(self, value: &str) -> Result<Self::Value, E> {
            Ok(Some(Cow::Owned(value.to_owned())))
        }

        fn visit_string<E>(self, value: String) -> Result<Self::Value, E> {
            Ok(Some(Cow::Owned(value)))
        }

        fn visit_none<E>(self) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_unit<E>(self) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_bool<E>(self, _: bool) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_i64<E>(self, _: i64) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_u64<E>(self, _: u64) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_f64<E>(self, _: f64) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
        where
            A: serde::de::SeqAccess<'de>,
        {
            while seq.next_element::<serde::de::IgnoredAny>()?.is_some() {}
            Ok(None)
        }

        fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
        where
            A: serde::de::MapAccess<'de>,
        {
            while map
                .next_entry::<serde::de::IgnoredAny, serde::de::IgnoredAny>()?
                .is_some()
            {}
            Ok(None)
        }
    }

    deserializer.deserialize_any(OptionalCowVisitor)
}

fn text_column<'a>(row: &'a rusqlite::Row<'_>, index: usize) -> rusqlite::Result<&'a str> {
    row.get_ref(index)?.as_str().map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(index, rusqlite::types::Type::Text, Box::new(err))
    })
}

fn optional_text_column<'a>(
    row: &'a rusqlite::Row<'_>,
    index: usize,
) -> rusqlite::Result<Option<&'a str>> {
    row.get_ref(index)?.as_str_or_null().map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(index, rusqlite::types::Type::Text, Box::new(err))
    })
}

fn truncate_excerpt(raw: &str, max_chars: usize) -> String {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = collapsed.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}
