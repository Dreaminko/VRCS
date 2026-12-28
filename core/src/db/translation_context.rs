use std::collections::HashMap;

use rusqlite::params;

use super::Database;
use crate::config::TranslationPromptConfig;
use crate::error::AppResult;
use crate::models::TranslationContextEntry;

const MAX_TRACKED_CONTEXT_SCOPES: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct EpochSettingsKey {
    max_messages: u32,
    max_chars: u32,
    include_speaker: bool,
    include_microphone: bool,
    include_chatbox: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RowAnchorKey {
    source_order: u8,
    row_id: i64,
}

#[derive(Debug, Clone, Copy)]
struct ScopeEpochState {
    settings: EpochSettingsKey,
    anchor: RowAnchorKey,
    generation: u64,
}

#[derive(Debug, Default)]
pub(super) struct ContextEpochTracker {
    scopes: HashMap<String, ScopeEpochState>,
    next_generation: u64,
}

impl ContextEpochTracker {
    fn select(
        &mut self,
        scope_id: Option<&str>,
        config: &TranslationPromptConfig,
        mut rows: Vec<(RowAnchorKey, TranslationContextEntry)>,
    ) -> Vec<TranslationContextEntry> {
        let base_max = config.max_messages as usize;
        if !config.cache_optimization_enabled || rows.is_empty() {
            let start = rows.len().saturating_sub(base_max);
            return rows.drain(start..).map(|(_, entry)| entry).collect();
        }
        let max_chars = config.max_chars as usize;
        let settings = EpochSettingsKey {
            max_messages: config.max_messages,
            max_chars: config.max_chars,
            include_speaker: config.include_speaker,
            include_microphone: config.include_microphone,
            include_chatbox: config.include_chatbox,
        };
        let scope_key = scope_id.unwrap_or("");

        if rows.len() > base_max
            && let Some(saved) = self.scopes.get_mut(scope_key)
            && saved.settings == settings
        {
            let max_anchor_index = rows.len() - base_max;
            if let Some(idx) = rows[..=max_anchor_index]
                .iter()
                .position(|(key, _)| *key == saved.anchor)
                && fits_context_char_budget(&rows[idx..], max_chars)
            {
                self.next_generation = self.next_generation.wrapping_add(1);
                saved.generation = self.next_generation;
                return rows.drain(idx..).map(|(_, entry)| entry).collect();
            }
        }

        let mut start = rows.len().saturating_sub(base_max);
        while start < rows.len() && !fits_context_char_budget(&rows[start..], max_chars) {
            start += 1;
        }
        if let Some(&(anchor, _)) = rows.get(start) {
            if !self.scopes.contains_key(scope_key)
                && self.scopes.len() >= MAX_TRACKED_CONTEXT_SCOPES
                && let Some(evict_key) = self
                    .scopes
                    .iter()
                    .min_by_key(|(_, state)| state.generation)
                    .map(|(key, _)| key.clone())
            {
                self.scopes.remove(&evict_key);
            }
            self.next_generation = self.next_generation.wrapping_add(1);
            self.scopes.insert(
                scope_key.to_owned(),
                ScopeEpochState {
                    settings,
                    anchor,
                    generation: self.next_generation,
                },
            );
        } else {
            self.scopes.remove(scope_key);
        }
        rows.drain(start..).map(|(_, entry)| entry).collect()
    }
}

fn epoch_query_limit(config: &TranslationPromptConfig) -> u32 {
    if !config.cache_optimization_enabled {
        return config.max_messages;
    }
    let base = config.max_messages as usize;
    let stride = if base <= 2 {
        2
    } else {
        (base / 2 + 2).clamp(3, 8)
    };
    (base + stride - 1) as u32
}

fn fits_context_char_budget(
    rows: &[(RowAnchorKey, TranslationContextEntry)],
    max_chars: usize,
) -> bool {
    if rows.is_empty() {
        return true;
    }
    // Matches `context_block` framing in `translation/prompt.rs`, with room-label headroom (`:p99`).
    const BLOCK_WRAPPER_CHARS: usize = 166;
    let mut total = BLOCK_WRAPPER_CHARS;
    for (index, (_, entry)) in rows.iter().enumerate() {
        if index > 0 {
            total += 1;
        }
        let speaker_allowance = if entry.speaker.is_some() { 5 } else { 0 };
        let quoted_chars = serde_json::to_string(&entry.text)
            .map(|s| s.chars().count())
            .unwrap_or_else(|_| entry.text.chars().count() + 2);
        total += entry.source.chars().count() + 3 + speaker_allowance + quoted_chars;
        if total > max_chars {
            return false;
        }
    }
    true
}

impl Database {
    pub fn recent_translation_context(
        &self,
        config: &TranslationPromptConfig,
        exclude_subtitle_id: Option<i64>,
    ) -> AppResult<Vec<TranslationContextEntry>> {
        self.recent_translation_context_scoped(config, exclude_subtitle_id, None)
    }

    pub(crate) fn recent_translation_context_scoped(
        &self,
        config: &TranslationPromptConfig,
        exclude_subtitle_id: Option<i64>,
        scope_id: Option<&str>,
    ) -> AppResult<Vec<TranslationContextEntry>> {
        if !config.context_enabled {
            return Ok(Vec::new());
        }
        let map_row = |row: &rusqlite::Row<'_>| {
            let speaker_json: Option<String> = row.get(3)?;
            let speaker = speaker_json.as_deref().and_then(|raw| {
                serde_json::from_str(raw)
                    .map_err(|error| {
                        tracing::warn!(%error, "Malformed speaker JSON in translation context");
                        error
                    })
                    .ok()
            });
            let anchor = RowAnchorKey {
                source_order: row.get::<_, u8>(4)?,
                row_id: row.get::<_, i64>(5)?,
            };
            Ok((
                anchor,
                TranslationContextEntry {
                    source: row.get(0)?,
                    text: row.get(1)?,
                    created_at: row.get(2)?,
                    speaker,
                },
            ))
        };
        let query_limit = epoch_query_limit(config);
        let mut entries = if let Some(scope_id) = scope_id {
            let mut statement = self.conn.prepare_cached(
                "SELECT source, text, created_at, speaker, source_order, id FROM (
                     SELECT * FROM (
                         SELECT source, text, created_at, speaker, 0 AS source_order, id
                         FROM subtitles
                         WHERE context_scope_id = ?6
                           AND source IN ('speaker', 'microphone', 'vrchat_chatbox', 'chatbox')
                           AND (
                               (source IN ('speaker', 'vrchat_chatbox') AND ?1)
                               OR (source = 'microphone' AND ?2)
                               OR (source = 'chatbox' AND ?3 AND NOT EXISTS (
                                   SELECT 1 FROM chatbox_messages cm
                                   WHERE cm.created_at = subtitles.created_at AND cm.status = 'sent'
                               ))
                           )
                           AND (?4 IS NULL OR id != ?4)
                         ORDER BY created_at DESC, id DESC
                         LIMIT ?5
                     )
                     UNION ALL
                     SELECT * FROM (
                         SELECT 'chatbox' AS source, original AS text, created_at, NULL AS speaker, 1 AS source_order, id
                         FROM chatbox_messages
                         WHERE context_scope_id = ?6
                           AND ?3 AND status = 'sent'
                         ORDER BY created_at DESC, id DESC
                         LIMIT ?5
                     )
                 )
                 ORDER BY created_at DESC, source_order DESC, id DESC
                 LIMIT ?5",
            )?;
            let rows = statement.query_map(
                params![
                    config.include_speaker,
                    config.include_microphone,
                    config.include_chatbox,
                    exclude_subtitle_id,
                    query_limit,
                    scope_id,
                ],
                map_row,
            )?;
            rows.collect::<Result<Vec<_>, _>>()?
        } else {
            let mut statement = self.conn.prepare_cached(
                "SELECT source, text, created_at, speaker, source_order, id FROM (
                     SELECT * FROM (
                         SELECT source, text, created_at, speaker, 0 AS source_order, id
                         FROM subtitles
                         WHERE source IN ('speaker', 'microphone', 'vrchat_chatbox', 'chatbox')
                           AND (
                               (source IN ('speaker', 'vrchat_chatbox') AND ?1)
                               OR (source = 'microphone' AND ?2)
                               OR (source = 'chatbox' AND ?3 AND NOT EXISTS (
                                   SELECT 1 FROM chatbox_messages cm
                                   WHERE cm.created_at = subtitles.created_at AND cm.status = 'sent'
                               ))
                           )
                           AND (?4 IS NULL OR id != ?4)
                         ORDER BY created_at DESC, id DESC
                         LIMIT ?5
                     )
                     UNION ALL
                     SELECT * FROM (
                         SELECT 'chatbox' AS source, original AS text, created_at, NULL AS speaker, 1 AS source_order, id
                         FROM chatbox_messages
                         WHERE ?3 AND status = 'sent'
                         ORDER BY created_at DESC, id DESC
                         LIMIT ?5
                     )
                 )
                 ORDER BY created_at DESC, source_order DESC, id DESC
                 LIMIT ?5",
            )?;
            let rows = statement.query_map(
                params![
                    config.include_speaker,
                    config.include_microphone,
                    config.include_chatbox,
                    exclude_subtitle_id,
                    query_limit,
                ],
                map_row,
            )?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        entries.reverse();
        Ok(self
            .context_epochs
            .borrow_mut()
            .select(scope_id, config, entries))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Subtitle;

    #[test]
    fn remote_chatbox_is_other_player_context_independent_of_local_sends() {
        let directory = tempfile::tempdir().unwrap();
        let database = Database::open(&directory.path().join("remote-context.db")).unwrap();
        let mut current = None;
        for text in ["remote history", "current remote text"] {
            current = database
                .add_subtitle(&Subtitle {
                    id: None,
                    speaker: None,
                    conversation_id: None,
                    text: text.into(),
                    language: None,
                    started_at: None,
                    ended_at: None,
                    source: "vrchat_chatbox".into(),
                    created_at: "2026-11-04T00:00:00Z".into(),
                    translations: Vec::new(),
                })
                .unwrap()
                .id;
        }
        let mut config = TranslationPromptConfig {
            context_enabled: true,
            include_speaker: true,
            include_microphone: false,
            include_chatbox: false,
            ..Default::default()
        };
        let entries = database
            .recent_translation_context(&config, current)
            .unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].source, "vrchat_chatbox");
        assert_eq!(entries[0].text, "remote history");
        config.include_speaker = false;
        config.include_chatbox = true;
        assert!(
            database
                .recent_translation_context(&config, None)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn context_filters_sources_orders_messages_and_excludes_current_subtitle() {
        let directory = tempfile::tempdir().unwrap();
        let database = Database::open(&directory.path().join("context.db")).unwrap();
        let add = |text: &str, source: &str, created_at: &str| {
            database
                .add_subtitle(&Subtitle {
                    speaker: None,
                    id: None,
                    conversation_id: None,
                    text: text.into(),
                    language: None,
                    started_at: None,
                    ended_at: None,
                    source: source.into(),
                    created_at: created_at.into(),
                    translations: Vec::new(),
                })
                .unwrap()
        };
        add("speaker old", "speaker", "2026-08-14T00:00:01Z");
        add("microphone", "microphone", "2026-08-14T00:00:02Z");
        add("chatbox translation", "chatbox", "2026-08-14T00:00:03Z");
        database
            .conn
            .execute(
                "INSERT INTO chatbox_messages(source, original, translation, source_language,
                    target_language, send_mode, message_format, rendered_text, char_count,
                    truncated, status, created_at)
                 VALUES ('manual', 'chatbox original', 'chatbox translation', 'en', 'ja',
                    'translation', 'slash_separated', 'chatbox translation', 19, 0, 'sent',
                    '2026-08-14T00:00:03Z')",
                [],
            )
            .unwrap();
        let current = add("current", "speaker", "2026-08-14T00:00:04Z");
        let config = TranslationPromptConfig {
            context_enabled: true,
            max_messages: 3,
            ..TranslationPromptConfig::default()
        };

        let entries = database
            .recent_translation_context(&config, current.id)
            .unwrap();

        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].text, "speaker old");
        assert_eq!(entries[1].source, "microphone");
        assert_eq!(entries[2].text, "chatbox original");
        assert!(
            entries
                .iter()
                .all(|entry| entry.text != "chatbox translation")
        );
        assert!(entries.iter().all(|entry| entry.text != "current"));
    }

    #[test]
    fn disabled_recent_context_returns_no_history() {
        let directory = tempfile::tempdir().unwrap();
        let database = Database::open(&directory.path().join("disabled-context.db")).unwrap();
        database
            .add_subtitle(&Subtitle {
                speaker: None,
                id: None,
                conversation_id: None,
                text: "history".into(),
                language: None,
                started_at: None,
                ended_at: None,
                source: "speaker".into(),
                created_at: "2026-08-14T00:00:01Z".into(),
                translations: Vec::new(),
            })
            .unwrap();

        let config = TranslationPromptConfig {
            context_enabled: false,
            ..Default::default()
        };
        let entries = database.recent_translation_context(&config, None).unwrap();

        assert!(entries.is_empty());
    }

    #[test]
    fn context_respects_independent_source_switches_and_message_limit() {
        let directory = tempfile::tempdir().unwrap();
        let database = Database::open(&directory.path().join("sources.db")).unwrap();
        for index in 0..3 {
            database
                .add_subtitle(&Subtitle {
                    speaker: None,
                    id: None,
                    conversation_id: None,
                    text: format!("speaker {index}"),
                    language: None,
                    started_at: None,
                    ended_at: None,
                    source: "speaker".into(),
                    created_at: format!("2026-08-14T00:00:0{index}Z"),
                    translations: Vec::new(),
                })
                .unwrap();
        }
        let config = TranslationPromptConfig {
            context_enabled: true,
            include_speaker: true,
            include_microphone: false,
            include_chatbox: false,
            max_messages: 2,
            ..TranslationPromptConfig::default()
        };

        let entries = database.recent_translation_context(&config, None).unwrap();

        assert_eq!(
            entries
                .iter()
                .map(|entry| entry.text.as_str())
                .collect::<Vec<_>>(),
            ["speaker 1", "speaker 2"]
        );
    }

    #[test]
    fn scoped_context_isolates_rooms_and_decodes_speaker_identity() {
        let directory = tempfile::tempdir().unwrap();
        let database = Database::open(&directory.path().join("scoped.db")).unwrap();
        let speaker = crate::models::SpeakerIdentity {
            id: "track-1".into(),
            index: 0,
            display_name: Some("Alice".into()),
            user_id: Some("usr_11111111-1111-1111-1111-111111111111".into()),
        };
        database
            .add_subtitle_in_scope(
                &Subtitle {
                    id: None,
                    conversation_id: None,
                    text: "room A line".into(),
                    speaker: Some(speaker.clone()),
                    language: None,
                    started_at: None,
                    ended_at: None,
                    source: "speaker".into(),
                    created_at: "2026-08-14T00:00:01Z".into(),
                    translations: Vec::new(),
                },
                Some("scope-a"),
                Some(1),
            )
            .unwrap();
        let saved_b = database
            .add_subtitle_in_scope(
                &Subtitle {
                    id: None,
                    conversation_id: None,
                    text: "room B line".into(),
                    speaker: Some(speaker.clone()),
                    language: None,
                    started_at: None,
                    ended_at: None,
                    source: "speaker".into(),
                    created_at: "2026-08-14T00:00:02Z".into(),
                    translations: Vec::new(),
                },
                Some("scope-b"),
                Some(2),
            )
            .unwrap();
        assert_eq!(
            database.subtitle_context_meta(saved_b.id.unwrap()).unwrap(),
            (Some("scope-b".into()), Some(2))
        );

        let config = TranslationPromptConfig {
            context_enabled: true,
            include_speaker: true,
            include_microphone: true,
            include_chatbox: true,
            max_messages: 10,
            ..Default::default()
        };
        let scoped_a = database
            .recent_translation_context_scoped(&config, None, Some("scope-a"))
            .unwrap();
        assert_eq!(scoped_a.len(), 1);
        assert_eq!(scoped_a[0].text, "room A line");
        assert_eq!(scoped_a[0].speaker, Some(speaker));
    }

    #[test]
    fn captured_self_chatbox_subtitles_are_included_when_chatbox_context_is_enabled() {
        let directory = tempfile::tempdir().unwrap();
        let database = Database::open(&directory.path().join("self-chatbox-ctx.db")).unwrap();
        let add = |text: &str, source: &str, created_at: &str| {
            database
                .add_subtitle_in_scope(
                    &Subtitle {
                        speaker: None,
                        id: None,
                        conversation_id: None,
                        text: text.into(),
                        language: None,
                        started_at: None,
                        ended_at: None,
                        source: source.into(),
                        created_at: created_at.into(),
                        translations: Vec::new(),
                    },
                    Some("scope-self"),
                    None,
                )
                .unwrap()
        };

        let captured_self = add("captured self line", "chatbox", "2026-08-14T00:00:01Z");
        add("manual translation", "chatbox", "2026-08-14T00:00:02Z");
        database
            .conn
            .execute(
                "INSERT INTO chatbox_messages(source, original, translation, source_language,
                    target_language, send_mode, message_format, rendered_text, char_count,
                    truncated, status, created_at, context_scope_id)
                 VALUES ('manual', 'manual original', 'manual translation', 'en', 'ja',
                    'translation', 'slash_separated', 'manual translation', 18, 0, 'sent',
                    '2026-08-14T00:00:02Z', 'scope-self')",
                [],
            )
            .unwrap();
        let current_self = add("current self line", "chatbox", "2026-08-14T00:00:03Z");

        let mut config = TranslationPromptConfig {
            context_enabled: true,
            include_speaker: false,
            include_microphone: false,
            include_chatbox: true,
            max_messages: 10,
            ..Default::default()
        };

        let scoped = database
            .recent_translation_context_scoped(&config, current_self.id, Some("scope-self"))
            .unwrap();
        assert_eq!(
            scoped.iter().map(|e| e.text.as_str()).collect::<Vec<_>>(),
            ["captured self line", "manual original"]
        );
        assert!(scoped.iter().all(|e| e.source == "chatbox"));

        let unscoped = database
            .recent_translation_context(&config, current_self.id)
            .unwrap();
        assert_eq!(
            unscoped.iter().map(|e| e.text.as_str()).collect::<Vec<_>>(),
            ["captured self line", "manual original"]
        );

        let excluding_captured = database
            .recent_translation_context_scoped(&config, captured_self.id, Some("scope-self"))
            .unwrap();
        assert_eq!(
            excluding_captured
                .iter()
                .map(|e| e.text.as_str())
                .collect::<Vec<_>>(),
            ["manual original", "current self line"]
        );

        config.include_chatbox = false;
        assert!(
            database
                .recent_translation_context_scoped(&config, current_self.id, Some("scope-self"))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn epoch_window_appends_incrementally_before_compacting_and_respects_toggle() {
        let directory = tempfile::tempdir().unwrap();
        let database = Database::open(&directory.path().join("epoch.db")).unwrap();
        let add = |index: usize| {
            database
                .add_subtitle_in_scope(
                    &Subtitle {
                        speaker: None,
                        id: None,
                        conversation_id: None,
                        text: format!("line-{index}"),
                        language: None,
                        started_at: None,
                        ended_at: None,
                        source: "speaker".into(),
                        created_at: format!("2026-08-14T00:00:{index:02}Z"),
                        translations: Vec::new(),
                    },
                    Some("room-epoch"),
                    None,
                )
                .unwrap()
        };

        for i in 1..=5 {
            add(i);
        }
        let config = TranslationPromptConfig {
            context_enabled: true,
            cache_optimization_enabled: true,
            max_messages: 5,
            max_chars: 4_000,
            ..Default::default()
        };

        // Turn 1: anchors at line-1 with 5 items.
        let t1 = database
            .recent_translation_context_scoped(&config, None, Some("room-epoch"))
            .unwrap();
        assert_eq!(t1.len(), 5);
        assert_eq!(t1.first().unwrap().text, "line-1");

        // Turns 2..=4: pure tail append (6, 7, 8 items), keeping line-1 at index 0.
        for expected_len in 6..=8 {
            add(expected_len);
            let turn = database
                .recent_translation_context_scoped(&config, None, Some("room-epoch"))
                .unwrap();
            assert_eq!(turn.len(), expected_len);
            assert_eq!(turn.first().unwrap().text, "line-1");
        }

        // Turn 5 (9th line): compacts back to newest 5 items (line-5..line-9).
        add(9);
        let compacted = database
            .recent_translation_context_scoped(&config, None, Some("room-epoch"))
            .unwrap();
        assert_eq!(compacted.len(), 5);
        assert_eq!(compacted.first().unwrap().text, "line-5");
        assert_eq!(compacted.last().unwrap().text, "line-9");

        // When cache_optimization_enabled is false, always returns at most max_messages.
        add(10);
        let legacy_cfg = TranslationPromptConfig {
            cache_optimization_enabled: false,
            ..config
        };
        let legacy = database
            .recent_translation_context_scoped(&legacy_cfg, None, Some("room-epoch"))
            .unwrap();
        assert_eq!(legacy.len(), 5);
        assert_eq!(legacy.first().unwrap().text, "line-6");
    }
}
