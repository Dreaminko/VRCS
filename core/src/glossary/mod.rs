mod inspection;
mod remote;
mod rules;
mod storage;
mod types;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use tokio::sync::{Mutex, watch};

use crate::config::{
    GlossaryConfig, GlossaryEntry, GlossarySource, canonical_glossary_language_tag,
    is_safe_glossary_id, validate_glossary_entries,
};

#[allow(unused_imports)]
pub(crate) use rules::{append_asr_context, format_llm_glossary, resolve_rules};
pub(crate) use types::LlmGlossarySnapshot;
#[allow(unused_imports)]
pub use types::{
    GlossaryEntryOmission, GlossaryRefreshError, GlossarySourceInspection, GlossaryStatus,
    ResolvedGlossaryRule,
};

use inspection::{build_statuses, collect_enabled_entries};
use remote::build_glossary_http_client;
use rules::canonicalize_entries;
use storage::{
    load_all_local_entries, load_cache, load_local_entries_file, local_glossary_path,
    serialize_cache_payload, serialize_local_entries, write_bytes_atomic,
};
use types::{
    GlossarySnapshot, StoreState, SubscriptionState, empty_subscription_state,
    reconcile_subscriptions, subscription_configs,
};

pub struct GlossaryStore {
    cache_path: PathBuf,
    local_dir: PathBuf,
    remote_client: reqwest::Client,
    loopback_client: reqwest::Client,
    state: RwLock<StoreState>,
    snapshot: RwLock<Arc<GlossarySnapshot>>,
    revision_tx: watch::Sender<u64>,
    status_revision_tx: watch::Sender<u64>,
    domain_events: Option<crate::domain_events::DomainEventHub>,
    refresh_locks: std::sync::Mutex<HashMap<String, Arc<Mutex<()>>>>,
    cache_write_lock: Mutex<()>,
    refresh_task: std::sync::Mutex<Option<tokio::task::JoinHandle<()>>>,
}

impl Drop for GlossaryStore {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.refresh_task.lock()
            && let Some(task) = guard.take()
        {
            task.abort();
        }
    }
}

impl GlossaryStore {
    pub fn new(cache_path: PathBuf, config: GlossaryConfig) -> Result<Self, String> {
        let local_dir = cache_path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .join("glossaries");
        let glossary_sources = &config.sources;
        let remote_client = build_glossary_http_client(false)?;
        let loopback_client = build_glossary_http_client(true)?;
        let cached = load_cache(&cache_path, glossary_sources);
        let local_entries = load_all_local_entries(&local_dir, glossary_sources);
        let subscriptions: Vec<SubscriptionState> = subscription_configs(glossary_sources)
            .into_iter()
            .map(|(id, url, display_name, enabled)| {
                if let Some(cache) = cached.get(&id).filter(|cache| cache.url == url) {
                    SubscriptionState {
                        id,
                        url,
                        display_name,
                        enabled,
                        source_name: cache.source_name.clone(),
                        entries: cache.entries.clone(),
                        etag: cache.etag.clone(),
                        last_modified: cache.last_modified.clone(),
                        state: if enabled { "ready" } else { "disabled" }.into(),
                        last_attempt_at: None,
                        last_success_at: Some(cache.last_success_at.clone()),
                        error_code: None,
                        detail: None,
                    }
                } else {
                    empty_subscription_state(id, url, display_name, enabled)
                }
            })
            .collect();
        let state = StoreState {
            config,
            local_entries,
            subscriptions,
        };
        let snapshot = Arc::new(build_snapshot(&state, None));
        let (revision_tx, _) = watch::channel(0);
        let (status_revision_tx, _) = watch::channel(0);
        Ok(Self {
            cache_path,
            local_dir,
            remote_client,
            loopback_client,
            state: RwLock::new(state),
            snapshot: RwLock::new(snapshot),
            revision_tx,
            status_revision_tx,
            domain_events: None,
            refresh_locks: std::sync::Mutex::new(HashMap::new()),
            cache_write_lock: Mutex::new(()),
            refresh_task: std::sync::Mutex::new(None),
        })
    }

    pub fn with_domain_events(
        mut self,
        domain_events: crate::domain_events::DomainEventHub,
    ) -> Self {
        self.domain_events = Some(domain_events);
        self
    }

    pub fn replace_refresh_task(&self, task: tokio::task::JoinHandle<()>) {
        let mut guard = self.refresh_task.lock().expect("glossary lock");
        if let Some(previous) = guard.replace(task) {
            previous.abort();
        }
    }

    pub(crate) fn subscribe_revision(&self) -> watch::Receiver<u64> {
        self.revision_tx.subscribe()
    }

    pub(crate) fn subscribe_status_revision(&self) -> watch::Receiver<u64> {
        self.status_revision_tx.subscribe()
    }

    pub async fn set_config_async(&self, config: GlossaryConfig) -> Vec<String> {
        let (refresh_ids, removed_local_ids) = self.apply_config_in_memory(config);
        if !removed_local_ids.is_empty() {
            let local_dir = self.local_dir.clone();
            let _ = tokio::task::spawn_blocking(move || {
                for id in removed_local_ids {
                    let _ = fs::remove_file(local_glossary_path(&local_dir, &id));
                }
            })
            .await;
        }
        self.save_cache_async().await;
        refresh_ids
    }

    fn apply_config_in_memory(&self, config: GlossaryConfig) -> (Vec<String>, Vec<String>) {
        let glossary_sources = &config.sources;
        let next_local_ids: HashSet<String> = glossary_sources
            .iter()
            .filter_map(|source| match source {
                GlossarySource::Local { id, .. } => Some(id.trim().to_owned()),
                GlossarySource::Subscription { .. } => None,
            })
            .collect();
        let current_snapshot = self.snapshot();
        let next_snapshot = {
            let mut state = self.state.write().expect("glossary state lock");
            let mut removed_local_ids = Vec::new();
            for existing in &state.config.sources {
                if let GlossarySource::Local { id, .. } = existing {
                    let trimmed = id.trim();
                    if !next_local_ids.contains(trimmed) {
                        removed_local_ids.push(trimmed.to_owned());
                    }
                }
            }
            for trimmed in &removed_local_ids {
                state.local_entries.remove(trimmed);
            }
            for id in &next_local_ids {
                if !state.local_entries.contains_key(id)
                    && let Some(entries) = load_local_entries_file(&self.local_dir, id)
                {
                    state.local_entries.insert(id.clone(), entries);
                }
            }
            let (next_subs, refresh_ids, active_sub_ids) =
                reconcile_subscriptions(&mut state.subscriptions, glossary_sources);
            state.subscriptions = next_subs;
            state.config = config;
            if let Ok(mut locks) = self.refresh_locks.lock() {
                locks.retain(|id, _| active_sub_ids.contains(id));
            }
            let snap = Arc::new(build_snapshot(&state, Some(&current_snapshot)));
            (snap, refresh_ids, removed_local_ids)
        };
        let (snap, refresh_ids, removed_local_ids) = next_snapshot;
        self.commit_snapshot(snap);
        (refresh_ids, removed_local_ids)
    }

    fn commit_snapshot(&self, next: Arc<GlossarySnapshot>) {
        let (context_changed, statuses_changed, next_statuses) = {
            let mut guard = self.snapshot.write().expect("glossary snapshot lock");
            let changed = guard.asr_enabled != next.asr_enabled
                || guard.llm_enabled != next.llm_enabled
                || guard.raw_enabled_entries != next.raw_enabled_entries;
            let statuses_changed = guard.statuses != next.statuses;
            let statuses =
                (self.domain_events.is_some() && statuses_changed).then(|| next.statuses.clone());
            *guard = next;
            (changed, statuses_changed, statuses)
        };
        if context_changed {
            self.revision_tx
                .send_modify(|rev| *rev = rev.wrapping_add(1));
        }
        if statuses_changed {
            self.status_revision_tx
                .send_modify(|rev| *rev = rev.wrapping_add(1));
        }
        if let (Some(domain_events), Some(statuses)) = (&self.domain_events, next_statuses) {
            domain_events.glossary_statuses_updated(&statuses);
        }
    }

    fn rebuild_snapshot(&self) {
        let current_snapshot = self.snapshot();
        let next = {
            let state = self.state.read().expect("glossary state lock");
            Arc::new(build_snapshot(&state, Some(&current_snapshot)))
        };
        self.commit_snapshot(next);
    }

    fn snapshot(&self) -> Arc<GlossarySnapshot> {
        Arc::clone(&self.snapshot.read().expect("glossary snapshot lock"))
    }

    pub(crate) fn llm_snapshot_for(
        &self,
        source_lang: Option<&str>,
        target_lang: &str,
    ) -> LlmGlossarySnapshot {
        let snapshot = self.snapshot();
        if !snapshot.llm_enabled {
            return LlmGlossarySnapshot::empty();
        }
        let key = (
            source_lang.and_then(canonical_glossary_language_tag),
            canonical_glossary_language_tag(target_lang)
                .unwrap_or_else(|| target_lang.trim().to_owned()),
        );
        if let Some(cached) = snapshot
            .llm_cache
            .read()
            .expect("glossary cache lock")
            .get(&key)
            .cloned()
        {
            return cached;
        }
        let rules = resolve_rules(&snapshot.raw_enabled_entries, key.0.as_deref(), &key.1);
        let built = LlmGlossarySnapshot::new(rules);
        let mut cache = snapshot.llm_cache.write().expect("glossary cache lock");
        cache.entry(key).or_insert(built).clone()
    }

    pub fn rules_for_translation(
        &self,
        source_lang: Option<&str>,
        target_lang: &str,
    ) -> Vec<ResolvedGlossaryRule> {
        self.llm_snapshot_for(source_lang, target_lang)
            .rules
            .as_ref()
            .clone()
    }

    pub fn entries_for_llm(&self) -> Vec<GlossaryEntry> {
        let snapshot = self.snapshot();
        if !snapshot.llm_enabled {
            return Vec::new();
        }
        snapshot.raw_enabled_entries.as_ref().clone()
    }

    pub fn terms_for_asr(&self, languages: &[String]) -> Vec<String> {
        let snapshot = self.snapshot();
        if !snapshot.asr_enabled {
            return Vec::new();
        }
        rules::terms_for_asr(&snapshot.raw_enabled_entries, languages)
    }

    pub(crate) fn phrases_for_live_translation(
        &self,
        target_language: Option<&str>,
    ) -> BTreeMap<String, String> {
        let snapshot = self.snapshot();
        rules::phrases_for_live_translation(
            &snapshot.raw_enabled_entries,
            snapshot.llm_enabled,
            snapshot.asr_enabled,
            target_language,
        )
    }

    pub fn statuses(&self) -> Vec<GlossaryStatus> {
        self.snapshot().statuses.clone()
    }

    pub fn inspect_source(&self, id: &str) -> Option<GlossarySourceInspection> {
        let state = self.state.read().expect("glossary state lock");
        inspection::inspect_source(&state, id)
    }

    pub async fn save_local_entries_async(
        &self,
        id: &str,
        mut entries: Vec<GlossaryEntry>,
    ) -> Result<(), String> {
        let id = id.trim().to_owned();
        if !is_safe_glossary_id(&id) {
            return Err(format!("Local glossary id is invalid: {id}"));
        }
        canonicalize_entries(&mut entries);
        validate_glossary_entries(&entries, "Local glossary")?;
        let payload = serialize_local_entries(&entries)?;
        let path = local_glossary_path(&self.local_dir, &id);
        tokio::task::spawn_blocking(move || write_bytes_atomic(&path, Some(payload)))
            .await
            .map_err(|error| format!("Glossary save task failed: {error}"))??;
        {
            let mut state = self.state.write().expect("glossary state lock");
            state.local_entries.insert(id, entries);
        }
        self.rebuild_snapshot();
        Ok(())
    }

    fn subscription_refresh_lock(&self, id: &str) -> Arc<Mutex<()>> {
        let mut locks = self.refresh_locks.lock().expect("glossary refresh lock");
        Arc::clone(
            locks
                .entry(id.to_owned())
                .or_insert_with(|| Arc::new(Mutex::new(()))),
        )
    }

    fn prepare_cache_payload(&self) -> Result<Option<Vec<u8>>, ()> {
        let state = self.state.read().expect("glossary state lock");
        serialize_cache_payload(&state.subscriptions)
    }

    async fn save_cache_async(&self) {
        let _write_guard = self.cache_write_lock.lock().await;
        let Ok(payload) = self.prepare_cache_payload() else {
            return;
        };
        let path = self.cache_path.clone();
        if let Err(error) =
            tokio::task::spawn_blocking(move || write_bytes_atomic(&path, payload)).await
        {
            tracing::warn!(%error, "glossary subscription cache task failed");
        }
    }
}

fn build_snapshot(state: &StoreState, previous: Option<&GlossarySnapshot>) -> GlossarySnapshot {
    let raw_entries = collect_enabled_entries(state);
    let unchanged = previous.filter(|prev| {
        prev.llm_enabled == state.config.llm_enabled && *prev.raw_enabled_entries == raw_entries
    });
    let (raw_enabled_entries, llm_cache) = match unchanged {
        Some(prev) => (
            Arc::clone(&prev.raw_enabled_entries),
            Arc::clone(&prev.llm_cache),
        ),
        None => (Arc::new(raw_entries), Arc::new(RwLock::new(HashMap::new()))),
    };
    let statuses = build_statuses(state);
    GlossarySnapshot {
        statuses,
        llm_enabled: state.config.llm_enabled,
        asr_enabled: state.config.asr_enabled,
        raw_enabled_entries,
        llm_cache,
    }
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

#[cfg(test)]
impl GlossaryStore {
    pub fn set_config(&self, config: GlossaryConfig) -> Vec<String> {
        let (refresh_ids, removed_local_ids) = self.apply_config_in_memory(config);
        for id in removed_local_ids {
            let _ = fs::remove_file(local_glossary_path(&self.local_dir, &id));
        }
        self.save_cache();
        refresh_ids
    }

    pub fn set_local_entries(&self, id: &str, entries: Vec<GlossaryEntry>) -> Result<(), String> {
        let id = id.trim();
        if !is_safe_glossary_id(id) {
            return Err(format!("Local glossary id is invalid: {id}"));
        }
        let mut entries = entries;
        canonicalize_entries(&mut entries);
        validate_glossary_entries(&entries, "Local glossary")?;
        let payload = serialize_local_entries(&entries)?;
        write_bytes_atomic(&local_glossary_path(&self.local_dir, id), Some(payload))?;
        {
            let mut state = self.state.write().expect("glossary state lock");
            state.local_entries.insert(id.to_owned(), entries);
        }
        self.rebuild_snapshot();
        Ok(())
    }

    fn save_cache(&self) {
        if let Ok(payload) = self.prepare_cache_payload() {
            let _ = write_bytes_atomic(&self.cache_path, payload);
        }
    }
}

#[cfg(test)]
mod tests;
