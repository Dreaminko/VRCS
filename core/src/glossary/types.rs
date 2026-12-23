use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use serde::Serialize;

use crate::config::{GlossaryCategory, GlossaryConfig, GlossaryEntry, GlossarySource};

use super::rules::format_llm_glossary;

#[derive(Debug)]
pub struct GlossaryRefreshError {
    pub code: &'static str,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GlossaryStatus {
    pub id: String,
    #[serde(rename = "type")]
    pub source_type: String,
    pub name: String,
    pub enabled: bool,
    pub url: Option<String>,
    pub state: String,
    pub entry_count: usize,
    pub effective_entry_count: usize,
    pub omitted_entry_count: usize,
    pub last_attempt_at: Option<String>,
    pub last_success_at: Option<String>,
    pub error_code: Option<String>,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GlossaryEntryOmission {
    pub index: usize,
    pub reason: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shadowed_by: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GlossarySourceInspection {
    pub entries: Vec<GlossaryEntry>,
    pub omitted: Vec<GlossaryEntryOmission>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResolvedGlossaryRule {
    pub source: String,
    pub target: Option<String>,
    pub category: GlossaryCategory,
    pub case_sensitive: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone)]
pub(crate) struct LlmGlossarySnapshot {
    pub(super) rules: Arc<Vec<ResolvedGlossaryRule>>,
    pub(super) formatted: Arc<str>,
}

impl LlmGlossarySnapshot {
    pub(super) fn empty() -> Self {
        Self {
            rules: Arc::new(Vec::new()),
            formatted: Arc::from(""),
        }
    }

    pub(super) fn new(rules: Vec<ResolvedGlossaryRule>) -> Self {
        let formatted = Arc::from(format_llm_glossary(&rules));
        Self {
            rules: Arc::new(rules),
            formatted,
        }
    }

    pub(crate) fn formatted(&self) -> &str {
        &self.formatted
    }
}

pub(super) type LlmSnapshotCache =
    Arc<RwLock<HashMap<(Option<String>, String), LlmGlossarySnapshot>>>;

pub(super) struct GlossarySnapshot {
    pub(super) statuses: Vec<GlossaryStatus>,
    pub(super) llm_enabled: bool,
    pub(super) asr_enabled: bool,
    pub(super) raw_enabled_entries: Arc<Vec<GlossaryEntry>>,
    pub(super) llm_cache: LlmSnapshotCache,
}

#[derive(Debug, Clone)]
pub(super) struct SubscriptionState {
    pub(super) id: String,
    pub(super) url: String,
    pub(super) display_name: Option<String>,
    pub(super) enabled: bool,
    pub(super) source_name: Option<String>,
    pub(super) entries: Vec<GlossaryEntry>,
    pub(super) etag: Option<String>,
    pub(super) last_modified: Option<String>,
    pub(super) state: String,
    pub(super) last_attempt_at: Option<String>,
    pub(super) last_success_at: Option<String>,
    pub(super) error_code: Option<String>,
    pub(super) detail: Option<String>,
}

pub(super) struct StoreState {
    pub(super) config: GlossaryConfig,
    pub(super) local_entries: HashMap<String, Vec<GlossaryEntry>>,
    pub(super) subscriptions: Vec<SubscriptionState>,
}

pub(super) fn subscription_configs(
    glossary_sources: &[GlossarySource],
) -> Vec<(String, String, Option<String>, bool)> {
    glossary_sources
        .iter()
        .filter_map(|source| match source {
            GlossarySource::Subscription {
                id,
                url,
                display_name,
                enabled,
            } => Some((
                id.clone(),
                url.trim().to_owned(),
                display_name.clone(),
                *enabled,
            )),
            GlossarySource::Local { .. } => None,
        })
        .collect()
}

pub(super) fn empty_subscription_state(
    id: String,
    url: String,
    display_name: Option<String>,
    enabled: bool,
) -> SubscriptionState {
    SubscriptionState {
        id,
        url,
        display_name,
        enabled,
        source_name: None,
        entries: Vec::new(),
        etag: None,
        last_modified: None,
        state: if enabled { "idle" } else { "disabled" }.into(),
        last_attempt_at: None,
        last_success_at: None,
        error_code: None,
        detail: None,
    }
}

pub(super) fn matching_state_mut<'a>(
    subscriptions: &'a mut [SubscriptionState],
    id: &str,
    url: &str,
) -> Option<&'a mut SubscriptionState> {
    subscriptions
        .iter_mut()
        .find(|state| state.id == id && state.url == url)
}

pub(super) fn subscription_error(
    code: &'static str,
    detail: impl Into<String>,
) -> GlossaryRefreshError {
    GlossaryRefreshError {
        code,
        detail: detail.into(),
    }
}

pub(super) fn reconcile_subscriptions(
    existing: &mut Vec<SubscriptionState>,
    glossary_sources: &[GlossarySource],
) -> (
    Vec<SubscriptionState>,
    Vec<String>,
    std::collections::HashSet<String>,
) {
    let mut previous = existing
        .drain(..)
        .map(|sub| (sub.id.clone(), sub))
        .collect::<HashMap<_, _>>();
    let mut refresh_ids = Vec::new();
    let mut next_subs = Vec::new();
    let mut active_sub_ids = std::collections::HashSet::new();
    for (id, url, display_name, enabled) in subscription_configs(glossary_sources) {
        active_sub_ids.insert(id.clone());
        let sub = match previous.remove(&id) {
            Some(mut sub) if sub.url == url => {
                let was_enabled = sub.enabled;
                sub.display_name = display_name;
                sub.enabled = enabled;
                if !enabled {
                    sub.state = "disabled".into();
                } else if !was_enabled {
                    sub.state = if sub.last_success_at.is_some() {
                        "ready"
                    } else {
                        "idle"
                    }
                    .into();
                    sub.error_code = None;
                    sub.detail = None;
                }
                sub
            }
            _ => {
                if enabled {
                    refresh_ids.push(id.clone());
                }
                empty_subscription_state(id, url, display_name, enabled)
            }
        };
        next_subs.push(sub);
    }
    (next_subs, refresh_ids, active_sub_ids)
}
