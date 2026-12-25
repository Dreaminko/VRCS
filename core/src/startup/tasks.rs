use std::net::SocketAddr;
use std::sync::Arc;

use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::models::{Subtitle, now_iso8601};
use crate::runtime::{AppState, CORE_VERSION, CaptureContext, ServiceContext};
use crate::server;

pub(crate) struct RuntimeTasks {
    address: SocketAddr,
    server: Option<JoinHandle<Result<(), String>>>,
    auxiliaries: Vec<JoinHandle<()>>,
}

impl RuntimeTasks {
    pub(crate) async fn spawn(
        requested_address: SocketAddr,
        state: Arc<AppState>,
        shutdown: watch::Receiver<bool>,
    ) -> Result<Self, String> {
        let capture = CaptureContext::from_app(&state);
        let glossary_refresh = spawn_glossary_refresh(capture.clone(), shutdown.clone());
        let mute_coordinator = spawn_mute_coordinator(capture, shutdown.clone());
        let room_context_sync = spawn_room_context_sync(Arc::clone(&state), shutdown.clone());
        let room_markers = spawn_room_marker_recorder(Arc::clone(&state), shutdown.clone());
        let automation_engine =
            crate::automation::spawn_automation_engine(Arc::clone(&state), shutdown.clone());
        let listener = match tokio::net::TcpListener::bind(requested_address).await {
            Ok(listener) => listener,
            Err(error) => {
                glossary_refresh.abort();
                mute_coordinator.abort();
                room_context_sync.abort();
                room_markers.abort();
                automation_engine.abort();
                return Err(format!("Failed to listen on {requested_address}: {error}"));
            }
        };
        let address = match listener.local_addr() {
            Ok(address) => address,
            Err(error) => {
                glossary_refresh.abort();
                mute_coordinator.abort();
                room_context_sync.abort();
                room_markers.abort();
                automation_engine.abort();
                return Err(format!("Failed to read the listen address: {error}"));
            }
        };
        let server = spawn_http_server(listener, state, shutdown);

        tracing::info!(version = CORE_VERSION, %address, "vrcs-core listening");
        Ok(Self {
            address,
            server: Some(server),
            auxiliaries: vec![
                glossary_refresh,
                mute_coordinator,
                room_context_sync,
                room_markers,
                automation_engine,
            ],
        })
    }

    pub(crate) fn address(&self) -> SocketAddr {
        self.address
    }

    pub(crate) async fn wait_server(&mut self) -> Result<(), String> {
        let task = self.server.take().expect("runtime server task");
        task.await
            .map_err(|error| format!("Core task failed: {error}"))?
    }

    pub(crate) async fn stop_auxiliaries(&mut self) {
        for task in &self.auxiliaries {
            task.abort();
        }
        for task in self.auxiliaries.drain(..) {
            if let Err(error) = task.await
                && error.is_panic()
            {
                tracing::warn!(%error, "Auxiliary task panicked");
            }
        }
    }
}

fn spawn_http_server(
    listener: tokio::net::TcpListener,
    state: Arc<AppState>,
    mut shutdown: watch::Receiver<bool>,
) -> JoinHandle<Result<(), String>> {
    tokio::spawn(async move {
        axum::serve(listener, server::router(state))
            .with_graceful_shutdown(async move {
                if !*shutdown.borrow() {
                    let _ = shutdown.changed().await;
                }
            })
            .await
            .map_err(|error| format!("Server failed: {error}"))
    })
}

fn spawn_glossary_refresh(
    capture: CaptureContext,
    mut shutdown: watch::Receiver<bool>,
) -> JoinHandle<()> {
    use std::collections::HashMap;
    use std::time::Duration;
    use tokio::time::Instant;

    const FULL_CADENCE: Duration = Duration::from_secs(24 * 60 * 60);
    const BACKOFF_STEPS: [Duration; 3] = [
        Duration::from_secs(60),
        Duration::from_secs(5 * 60),
        Duration::from_secs(30 * 60),
    ];

    let mut features = capture.config.features_tx.subscribe();
    let mut status_revision = capture.content.glossary.subscribe_status_revision();
    tokio::spawn(async move {
        let mut was_enabled = features.borrow().glossary;
        let mut next_full_at = Instant::now();
        let mut retry_schedule: HashMap<String, (usize, Instant)> = HashMap::new();
        loop {
            let next_retry_at = retry_schedule.values().map(|(_, at)| *at).min();
            let wake_at = match next_retry_at {
                Some(retry_at) => next_full_at.min(retry_at),
                None => next_full_at,
            };
            tokio::select! {
                _ = tokio::time::sleep_until(wake_at) => {
                    if !features.borrow().glossary {
                        next_full_at = Instant::now() + FULL_CADENCE;
                        continue;
                    }
                    let now = Instant::now();
                    let full_due = now >= next_full_at;
                    let due_ids: Vec<String> = if full_due {
                        Vec::new()
                    } else {
                        retry_schedule
                            .iter()
                            .filter(|(_, (_, at))| *at <= now)
                            .map(|(id, _)| id.clone())
                            .collect()
                    };
                    if full_due || !due_ids.is_empty() {
                        tokio::select! {
                            biased;
                            _ = features.wait_for(|features| !features.glossary) => {}
                            _ = shutdown.changed() => break,
                            _ = async {
                                if full_due {
                                    capture.content.glossary.refresh_all().await;
                                } else {
                                    capture.content.glossary.refresh_ids(&due_ids).await;
                                }
                            } => {}
                        }
                    }
                    let after = Instant::now();
                    if full_due {
                        next_full_at = after + FULL_CADENCE;
                    }
                    update_glossary_retry_schedule(
                        &capture.content.glossary,
                        &mut retry_schedule,
                        after,
                        &BACKOFF_STEPS,
                        full_due,
                        &due_ids,
                    );
                }
                changed = status_revision.changed() => {
                    if changed.is_err() {
                        break;
                    }
                    let _ = status_revision.borrow_and_update();
                    if features.borrow().glossary {
                        update_glossary_retry_schedule(
                            &capture.content.glossary,
                            &mut retry_schedule,
                            Instant::now(),
                            &BACKOFF_STEPS,
                            false,
                            &[],
                        );
                    }
                }
                changed = features.changed() => {
                    if changed.is_err() {
                        break;
                    }
                    let is_enabled = features.borrow_and_update().glossary;
                    if is_enabled && !was_enabled {
                        next_full_at = Instant::now();
                    } else if !is_enabled {
                        retry_schedule.clear();
                    }
                    was_enabled = is_enabled;
                }
                changed = shutdown.changed() => {
                    if changed.is_err() || *shutdown.borrow() {
                        break;
                    }
                }
            }
        }
    })
}

fn update_glossary_retry_schedule(
    glossary: &crate::glossary::GlossaryStore,
    schedule: &mut std::collections::HashMap<String, (usize, tokio::time::Instant)>,
    now: tokio::time::Instant,
    backoff_steps: &[std::time::Duration; 3],
    refreshed_all: bool,
    refreshed_ids: &[String],
) {
    let statuses = glossary.statuses();
    let mut active_failing = std::collections::HashSet::new();
    for status in &statuses {
        if status.source_type != "subscription" || !status.enabled {
            continue;
        }
        if matches!(status.state.as_str(), "error" | "stale") {
            active_failing.insert(status.id.clone());
            let attempted = refreshed_all || refreshed_ids.iter().any(|id| id == &status.id);
            match schedule.get_mut(&status.id) {
                Some((attempt, next_at)) if attempted => {
                    let next_attempt = (*attempt + 1).min(backoff_steps.len() - 1);
                    *attempt = next_attempt;
                    *next_at = now + backoff_steps[next_attempt];
                }
                Some(_) => {}
                None => {
                    schedule.insert(status.id.clone(), (0, now + backoff_steps[0]));
                }
            }
        }
    }
    schedule.retain(|id, _| active_failing.contains(id));
}

fn spawn_mute_coordinator(
    capture: CaptureContext,
    mut shutdown: watch::Receiver<bool>,
) -> JoinHandle<()> {
    let mut mute_updates = capture.integrations.vrchat_mute_sync.subscribe();
    tokio::spawn(async move {
        loop {
            let snapshot = mute_updates.borrow().clone();
            capture.integrations.osc.update_mute_status(snapshot.muted);
            capture
                .integrations
                .unitext
                .update_mute_status(snapshot.muted);
            if snapshot.muted == Some(true) {
                let _control = capture.capture.capture_control.lock().await;
                capture
                    .capture
                    .microphone_pipeline
                    .stop_discarding_results()
                    .await;
            } else if snapshot.muted == Some(false) || !snapshot.enabled {
                let _control = capture.capture.capture_control.lock().await;
                if let Err(error) = crate::app_ops::capture::resume_microphone(&capture).await {
                    tracing::warn!(%error, "failed to resume microphone after VRChat unmuted");
                }
            }

            tokio::select! {
                changed = mute_updates.changed() => {
                    if changed.is_err() {
                        break;
                    }
                }
                changed = shutdown.changed() => {
                    if changed.is_err() || *shutdown.borrow() {
                        break;
                    }
                }
            }
        }
    })
}

fn spawn_room_context_sync(
    state: Arc<AppState>,
    mut shutdown: watch::Receiver<bool>,
) -> JoinHandle<()> {
    let mut rx = state.capture.vrchat_log.subscribe();
    tokio::spawn(async move {
        let mut last_quit_seq = 0_u64;
        let initial = rx.borrow_and_update().clone();
        sync_log_snapshot(&state, &initial, &mut last_quit_seq).await;
        loop {
            tokio::select! {
                changed = rx.changed() => {
                    if changed.is_err() {
                        break;
                    }
                    let snapshot = rx.borrow_and_update().clone();
                    sync_log_snapshot(&state, &snapshot, &mut last_quit_seq).await;
                }
                changed = shutdown.changed() => {
                    if changed.is_err() || *shutdown.borrow() {
                        break;
                    }
                }
            }
        }
    })
}

async fn sync_log_snapshot(
    state: &Arc<AppState>,
    snapshot: &crate::vrchat_log::Snapshot,
    last_quit_seq: &mut u64,
) {
    state.capture.room_context.sync_log(snapshot);
    if snapshot.quit_seq > *last_quit_seq {
        *last_quit_seq = snapshot.quit_seq;
        match crate::app_ops::conversations::archive_active_conversation(ServiceContext::from_app(
            state,
        ))
        .await
        {
            Ok(_) => tracing::info!("Archived active conversation after VRChat quit"),
            Err(error) => {
                tracing::warn!(%error, "Failed to archive active conversation on VRChat quit")
            }
        }
    }
}

fn spawn_room_marker_recorder(
    state: Arc<AppState>,
    mut shutdown: watch::Receiver<bool>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut log_rx = state.capture.vrchat_log.subscribe();
        let mut recording_rx = state.capture.subscribe_capture_requested();
        let mut last_name: Option<String> = None;
        let mut was_recording = false;
        loop {
            let recording = *recording_rx.borrow_and_update();
            let name = log_rx.borrow_and_update().world_name.clone();
            let switched = name != last_name;
            if recording
                && name.is_some()
                && (switched || !was_recording)
                && let Err(error) =
                    record_room_marker(&state, name.as_deref().unwrap_or_default()).await
            {
                tracing::warn!(%error, "VRChat room marker could not be stored");
            }
            last_name = name;
            was_recording = recording;
            tokio::select! {
                changed = log_rx.changed() => {
                    if changed.is_err() {
                        break;
                    }
                }
                changed = recording_rx.changed() => {
                    if changed.is_err() {
                        break;
                    }
                }
                changed = shutdown.changed() => {
                    if changed.is_err() || *shutdown.borrow() {
                        break;
                    }
                }
            }
        }
    })
}

async fn record_room_marker(state: &AppState, name: &str) -> crate::error::AppResult<()> {
    let subtitle = Subtitle {
        id: None,
        conversation_id: None,
        text: name.trim().to_owned(),
        speaker: None,
        language: None,
        started_at: None,
        ended_at: None,
        source: "world".into(),
        created_at: now_iso8601(),
        translations: Vec::new(),
    };
    let catalog = state.content.conversation_catalog_tx.clone();
    let saved = crate::db::db_call(Arc::clone(&state.content.db), move |db| {
        let saved = db.add_subtitle(&subtitle)?;
        if db.take_history_trimmed() {
            crate::conversation_catalog::publish_latest_catalog(db, &catalog);
        } else if let Some(conversation_id) = saved.conversation_id.as_deref() {
            crate::conversation_catalog::publish_conversation_delta(db, &catalog, conversation_id);
        } else {
            crate::conversation_catalog::publish_latest_catalog(db, &catalog);
        }
        Ok(saved)
    })
    .await?;
    state.content.subtitle_output.room_marker_recorded(saved);
    Ok(())
}
