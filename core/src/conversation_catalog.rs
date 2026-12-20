//! Conversation catalog WebSocket frame serialization and debounced broadcast scheduling.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::ws::Utf8Bytes;
use serde::Serialize;
use tokio::sync::broadcast;

use crate::db::Database;
use crate::db::conversations::{Conversation, ConversationCatalog};

#[derive(Serialize)]
struct ConversationCatalogFrame<'a> {
    r#type: &'static str,
    catalog: &'a ConversationCatalog,
}

#[derive(Serialize)]
struct ConversationUpdatedFrame<'a> {
    r#type: &'static str,
    conversation: &'a Conversation,
}

#[derive(Serialize)]
struct ConversationDeletedFrame<'a> {
    r#type: &'static str,
    id: &'a str,
}

#[cfg(test)]
#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)]
pub(crate) enum CatalogBroadcastEvent {
    Snapshot(ConversationCatalog),
    Updated(Conversation),
    Deleted { id: String },
}

/// Pre-serialized conversation catalog WebSocket frame shared across all connected clients.
#[derive(Debug, Clone)]
pub(crate) struct CatalogBroadcast {
    pub(crate) payload: Utf8Bytes,
    #[cfg(test)]
    pub(crate) event: CatalogBroadcastEvent,
}

impl CatalogBroadcast {
    pub(crate) fn snapshot(catalog: &ConversationCatalog) -> Self {
        let payload = serde_json::to_string(&ConversationCatalogFrame {
            r#type: "conversation_catalog",
            catalog,
        })
        .expect("conversation catalog serialization");
        Self {
            payload: Utf8Bytes::from(payload),
            #[cfg(test)]
            event: CatalogBroadcastEvent::Snapshot(catalog.clone()),
        }
    }

    pub(crate) fn updated(conversation: &Conversation) -> Self {
        let payload = serde_json::to_string(&ConversationUpdatedFrame {
            r#type: "conversation_updated",
            conversation,
        })
        .expect("conversation updated serialization");
        Self {
            payload: Utf8Bytes::from(payload),
            #[cfg(test)]
            event: CatalogBroadcastEvent::Updated(conversation.clone()),
        }
    }

    pub(crate) fn deleted(id: &str) -> Self {
        let payload = serde_json::to_string(&ConversationDeletedFrame {
            r#type: "conversation_deleted",
            id,
        })
        .expect("conversation deleted serialization");
        Self {
            payload: Utf8Bytes::from(payload),
            #[cfg(test)]
            event: CatalogBroadcastEvent::Deleted { id: id.to_owned() },
        }
    }
}

pub(crate) fn publish_catalog(
    sender: &broadcast::Sender<CatalogBroadcast>,
    catalog: &ConversationCatalog,
) {
    if sender.receiver_count() == 0 {
        return;
    }
    let _ = sender.send(CatalogBroadcast::snapshot(catalog));
}

pub(crate) fn publish_latest_catalog(
    database: &Database,
    sender: &broadcast::Sender<CatalogBroadcast>,
) {
    if sender.receiver_count() == 0 {
        return;
    }
    match database.conversation_catalog() {
        Ok(catalog) => publish_catalog(sender, &catalog),
        Err(error) => tracing::warn!(%error, "conversation catalog could not be published"),
    }
}

pub(crate) fn publish_conversation_updated(
    sender: &broadcast::Sender<CatalogBroadcast>,
    conversation: &Conversation,
) {
    if sender.receiver_count() == 0 {
        return;
    }
    let _ = sender.send(CatalogBroadcast::updated(conversation));
}

pub(crate) fn publish_conversation_deleted(sender: &broadcast::Sender<CatalogBroadcast>, id: &str) {
    if sender.receiver_count() == 0 {
        return;
    }
    let _ = sender.send(CatalogBroadcast::deleted(id));
}

pub(crate) fn publish_conversation_delta(
    database: &Database,
    sender: &broadcast::Sender<CatalogBroadcast>,
    id: &str,
) {
    if sender.receiver_count() == 0 {
        return;
    }
    match database.conversation_by_id(id) {
        Ok(Some(conversation)) => publish_conversation_updated(sender, &conversation),
        Ok(None) => publish_conversation_deleted(sender, id),
        Err(error) => {
            tracing::warn!(%error, conversation_id = id, "conversation delta could not be published")
        }
    }
}

const CATALOG_REFRESH_DELAY: Duration = Duration::from_millis(250);

#[derive(Default)]
struct PendingCatalogRefresh {
    scheduled: bool,
    full_snapshot: bool,
    dirty_ids: HashSet<String>,
}

/// Coalesces catalog refreshes so realtime writes query only dirty conversation rows.
#[derive(Clone)]
pub(crate) struct CatalogRefresh {
    database: Arc<Mutex<Database>>,
    sender: broadcast::Sender<CatalogBroadcast>,
    pending: Arc<Mutex<PendingCatalogRefresh>>,
}

impl CatalogRefresh {
    pub(crate) fn new(
        database: Arc<Mutex<Database>>,
        sender: broadcast::Sender<CatalogBroadcast>,
    ) -> Self {
        Self {
            database,
            sender,
            pending: Arc::default(),
        }
    }

    pub(crate) fn sender(&self) -> &broadcast::Sender<CatalogBroadcast> {
        &self.sender
    }

    pub(crate) fn request_conversation(&self, id: impl Into<String>) {
        let should_spawn = {
            let Ok(mut pending) = self.pending.lock() else {
                tracing::warn!("conversation catalog refresh lock is unavailable");
                return;
            };
            if !pending.full_snapshot {
                pending.dirty_ids.insert(id.into());
            }
            let was_scheduled = pending.scheduled;
            pending.scheduled = true;
            !was_scheduled
        };
        if should_spawn {
            self.spawn_flush();
        }
    }

    pub(crate) fn request_full(&self) {
        let should_spawn = {
            let Ok(mut pending) = self.pending.lock() else {
                tracing::warn!("conversation catalog refresh lock is unavailable");
                return;
            };
            pending.full_snapshot = true;
            pending.dirty_ids.clear();
            let was_scheduled = pending.scheduled;
            pending.scheduled = true;
            !was_scheduled
        };
        if should_spawn {
            self.spawn_flush();
        }
    }

    fn spawn_flush(&self) {
        let refresh = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(CATALOG_REFRESH_DELAY).await;
            let _ = tokio::task::spawn_blocking(move || {
                // Drain pending state first so a write committed during this flush schedules another.
                let (full_snapshot, dirty_ids) = {
                    let Ok(mut pending) = refresh.pending.lock() else {
                        tracing::warn!("conversation catalog refresh lock is unavailable");
                        return;
                    };
                    pending.scheduled = false;
                    let full = pending.full_snapshot;
                    pending.full_snapshot = false;
                    let ids = std::mem::take(&mut pending.dirty_ids);
                    (full, ids)
                };
                if refresh.sender.receiver_count() == 0 {
                    return;
                }
                match refresh.database.lock() {
                    Ok(database) => {
                        if full_snapshot {
                            publish_latest_catalog(&database, &refresh.sender);
                        } else {
                            for id in dirty_ids {
                                publish_conversation_delta(&database, &refresh.sender, &id);
                            }
                        }
                    }
                    Err(_) => tracing::warn!("conversation catalog database lock is unavailable"),
                }
            })
            .await;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{Subtitle, now_iso8601};
    use std::path::Path;

    fn sample_subtitle(text: &str) -> Subtitle {
        Subtitle {
            id: None,
            conversation_id: None,
            text: text.into(),
            speaker: None,
            language: Some("en".into()),
            started_at: None,
            ended_at: None,
            source: "microphone".into(),
            created_at: now_iso8601(),
            translations: Vec::new(),
        }
    }

    #[tokio::test]
    async fn catalog_refresh_coalesces_dirty_id_into_single_updated_delta() {
        let mut db = Database::open(Path::new(":memory:")).unwrap();
        // Seed a historical conversation plus an active conversation.
        let _ = db
            .add_subtitle(&sample_subtitle("historical line"))
            .unwrap();
        let catalog = db.create_conversation().unwrap();
        let historical_id = catalog
            .conversations
            .iter()
            .find(|c| !c.active)
            .unwrap()
            .id
            .clone();
        let active_id = catalog
            .conversations
            .iter()
            .find(|c| c.active)
            .unwrap()
            .id
            .clone();

        let shared_db = Arc::new(Mutex::new(db));
        let (tx, mut rx) = broadcast::channel(16);
        let refresh = CatalogRefresh::new(Arc::clone(&shared_db), tx);

        // Write multiple subtitles to the active conversation within one 250ms window.
        for line in ["first", "second", "third"] {
            let saved = shared_db
                .lock()
                .unwrap()
                .add_subtitle(&sample_subtitle(line))
                .unwrap();
            refresh.request_conversation(saved.conversation_id.unwrap());
        }

        let frame = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("coalesced delta frame")
            .unwrap();
        let json: serde_json::Value = serde_json::from_str(frame.payload.as_str()).unwrap();
        assert_eq!(json["type"], "conversation_updated");
        assert_eq!(json["conversation"]["id"], active_id);
        assert_eq!(json["conversation"]["subtitle_count"], 3);
        assert!(
            !frame.payload.as_str().contains(&historical_id),
            "delta payload must not include unrelated historical conversations"
        );
        assert!(matches!(
            frame.event,
            CatalogBroadcastEvent::Updated(ref c) if c.id == active_id && c.subtitle_count == 3
        ));
    }

    #[tokio::test]
    async fn catalog_refresh_emits_deleted_delta_for_missing_id_and_full_snapshot_when_requested() {
        let mut db = Database::open(Path::new(":memory:")).unwrap();
        let _ = db.add_subtitle(&sample_subtitle("history")).unwrap();
        let catalog = db.create_conversation().unwrap();
        let historical_id = catalog
            .conversations
            .iter()
            .find(|c| !c.active)
            .unwrap()
            .id
            .clone();
        assert!(db.conversation_by_id(&historical_id).unwrap().is_some());
        db.delete_conversation(&historical_id).unwrap();
        assert!(db.conversation_by_id(&historical_id).unwrap().is_none());

        let shared_db = Arc::new(Mutex::new(db));
        let (tx, mut rx) = broadcast::channel(16);
        let refresh = CatalogRefresh::new(Arc::clone(&shared_db), tx);

        refresh.request_conversation(historical_id.clone());
        let deleted = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("deleted delta frame")
            .unwrap();
        let json: serde_json::Value = serde_json::from_str(deleted.payload.as_str()).unwrap();
        assert_eq!(json["type"], "conversation_deleted");
        assert_eq!(json["id"], historical_id);
        assert!(matches!(
            deleted.event,
            CatalogBroadcastEvent::Deleted { ref id } if id == &historical_id
        ));

        // request_full supersedes dirty IDs and emits a full conversation_catalog snapshot.
        refresh.request_conversation("nonexistent");
        refresh.request_full();
        let snapshot = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("full snapshot frame")
            .unwrap();
        let json: serde_json::Value = serde_json::from_str(snapshot.payload.as_str()).unwrap();
        assert_eq!(json["type"], "conversation_catalog");
        assert!(matches!(snapshot.event, CatalogBroadcastEvent::Snapshot(_)));
    }

    #[test]
    fn catalog_broadcast_shares_preserialized_buffer_across_clones() {
        let db = Database::open(Path::new(":memory:")).unwrap();
        let active = db
            .conversation_catalog()
            .unwrap()
            .conversations
            .into_iter()
            .next()
            .unwrap();
        let frame = CatalogBroadcast::updated(&active);
        let cloned = frame.clone();
        assert_eq!(
            frame.payload.as_str().as_ptr(),
            cloned.payload.as_str().as_ptr(),
            "cloned broadcast frames must share the same pre-serialized buffer"
        );
    }
}
