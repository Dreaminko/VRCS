use std::sync::{Arc, Mutex};

use tokio::sync::broadcast;

use crate::conversation_catalog::{CatalogBroadcast, CatalogRefresh};
use crate::db::Database;
#[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
use crate::models::SpeakerIdentity;
use crate::models::{Subtitle, SubtitleTranslation};
use crate::room_context::RoomContextReader;
use crate::vrchat_chatbox::TaskValidity;

use super::player_scope::PlayerIdentity;

#[derive(Clone)]
pub(super) struct SubtitleStore {
    database: Arc<Mutex<Database>>,
    catalog: CatalogRefresh,
    room_context: RoomContextReader,
}

impl SubtitleStore {
    pub(super) fn new(
        database: Arc<Mutex<Database>>,
        conversation_catalog: broadcast::Sender<CatalogBroadcast>,
    ) -> Self {
        Self {
            catalog: CatalogRefresh::new(Arc::clone(&database), conversation_catalog),
            database,
            room_context: RoomContextReader::default(),
        }
    }

    pub(super) fn with_catalog_db(&mut self, db_read: Arc<Mutex<Database>>) {
        self.catalog = CatalogRefresh::new(db_read, self.catalog.sender().clone());
    }

    pub(super) fn with_room_context(&mut self, room_context: RoomContextReader) {
        self.room_context = room_context;
    }

    #[cfg(test)]
    pub(super) fn database(&self) -> &Arc<Mutex<Database>> {
        &self.database
    }

    fn refresh_catalog(
        database: &Database,
        catalog: &CatalogRefresh,
        conversation_id: Option<&str>,
    ) {
        if database.take_history_trimmed() {
            catalog.request_full();
        } else if let Some(conversation_id) = conversation_id {
            catalog.request_conversation(conversation_id);
        } else {
            catalog.request_full();
        }
    }

    async fn run_guarded_blocking<T, F>(
        task_validity: Option<TaskValidity>,
        work: F,
    ) -> Result<Option<T>, String>
    where
        T: Send + 'static,
        F: FnOnce() -> Result<T, String> + Send + 'static,
    {
        tokio::task::spawn_blocking(move || match task_validity.as_ref() {
            Some(validity) => validity.with_current(work).transpose(),
            None => work().map(Some),
        })
        .await
        .map_err(|error| format!("Subtitle storage task exited unexpectedly: {error}"))?
    }

    pub(super) async fn store_subtitle(
        &self,
        mut subtitle: Subtitle,
        player: Option<PlayerIdentity>,
        native_record: Option<SubtitleTranslation>,
        task_validity: Option<TaskValidity>,
    ) -> Result<Option<(Subtitle, Option<String>)>, String> {
        let database = Arc::clone(&self.database);
        let catalog = self.catalog.clone();
        let context_scope_id = self.room_context.snapshot().scope_id;
        Self::run_guarded_blocking(task_validity, move || {
            let database = database
                .lock()
                .map_err(|_| "Database lock is unavailable".to_string())?;
            // Read under the database lock so a late metadata update cannot
            // backfill history and then be overwritten by an older ASR snapshot.
            if let Some(player) = player {
                subtitle.speaker = Some(player.read().expect("player identity").clone());
            }
            let mut saved = database
                .add_subtitle_in_scope(&subtitle, context_scope_id.as_deref(), None)
                .map_err(|error| error.to_string())?;
            let mut native_error = None;
            if let Some(translation) = native_record {
                match database.save_translation(saved.id.expect("saved subtitle id"), &translation)
                {
                    Ok(_) => saved.translations.push(translation),
                    Err(error) => native_error = Some(error.to_string()),
                }
            }
            Self::refresh_catalog(&database, &catalog, saved.conversation_id.as_deref());
            Ok((saved, native_error))
        })
        .await
    }

    pub(super) async fn save_translation(
        &self,
        subtitle_id: i64,
        record: SubtitleTranslation,
        task_validity: Option<TaskValidity>,
    ) -> Result<(), String> {
        let database = Arc::clone(&self.database);
        let catalog = self.catalog.clone();
        Self::run_guarded_blocking(task_validity, move || {
            let database = database
                .lock()
                .map_err(|_| "Database lock is unavailable".to_string())?;
            let changed = database
                .save_translation(subtitle_id, &record)
                .map_err(|error| error.to_string())?;
            if changed {
                let conversation_id = database
                    .subtitle_conversation_id(subtitle_id)
                    .ok()
                    .flatten();
                Self::refresh_catalog(&database, &catalog, conversation_id.as_deref());
            }
            Ok(())
        })
        .await
        .map(|_| ())
    }

    pub(super) async fn save_translation_group(
        &self,
        subtitle_ids: Vec<i64>,
        record: SubtitleTranslation,
        task_validity: Option<TaskValidity>,
    ) -> Result<(), String> {
        let database = Arc::clone(&self.database);
        let catalog = self.catalog.clone();
        Self::run_guarded_blocking(task_validity, move || {
            let database = database
                .lock()
                .map_err(|_| "Database lock is unavailable".to_string())?;
            let changed = database
                .save_translation_group(&subtitle_ids, &record)
                .map_err(|error| error.to_string())?;
            if changed {
                let conversation_id = subtitle_ids.first().copied().and_then(|first_id| {
                    database.subtitle_conversation_id(first_id).ok().flatten()
                });
                Self::refresh_catalog(&database, &catalog, conversation_id.as_deref());
            }
            Ok(())
        })
        .await
        .map(|_| ())
    }

    pub(super) async fn load_subtitles(
        &self,
        subtitle_ids: Vec<i64>,
    ) -> Result<Option<Vec<Subtitle>>, String> {
        let database = Arc::clone(&self.database);
        tokio::task::spawn_blocking(move || {
            let database = database
                .lock()
                .map_err(|_| "Database lock is unavailable".to_string())?;
            subtitle_ids
                .into_iter()
                .map(|subtitle_id| {
                    database
                        .subtitle(subtitle_id)
                        .map_err(|error| error.to_string())
                })
                .collect::<Result<Vec<_>, _>>()
                .map(|rows| rows.into_iter().collect::<Option<Vec<_>>>())
        })
        .await
        .map_err(|error| error.to_string())?
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
    pub(super) async fn update_speaker_identity(&self, speaker: SpeakerIdentity) {
        let database = Arc::clone(&self.database);
        let update = speaker.clone();
        match tokio::task::spawn_blocking(move || -> Result<(), String> {
            database
                .lock()
                .map_err(|_| "Database lock is unavailable".to_string())?
                .update_speaker_identity(&update)
                .map_err(|error| error.to_string())
        })
        .await
        {
            Ok(Ok(())) => {}
            Ok(Err(error)) => tracing::warn!(
                speaker_id = %speaker.id,
                %error,
                "Could not update stored player display names"
            ),
            Err(error) => tracing::warn!(
                speaker_id = %speaker.id,
                %error,
                "Player display name update task failed"
            ),
        }
    }
}
