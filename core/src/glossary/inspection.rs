use std::collections::{HashMap, HashSet};

use crate::config::{GlossaryEntry, GlossarySource, MAX_STORED_GLOSSARY_ENTRIES};

use super::rules::entry_key;
use super::types::{
    GlossaryEntryOmission, GlossarySourceInspection, GlossaryStatus, StoreState, SubscriptionState,
};

pub(super) fn inspect_source(state: &StoreState, id: &str) -> Option<GlossarySourceInspection> {
    let id = id.trim();
    let mut seen_keys: HashMap<(String, bool, Option<String>), String> = HashMap::new();
    let mut effective_total = 0usize;

    for source in &state.config.sources {
        let (source_id, source_name, enabled, entries): (&str, String, bool, &[GlossaryEntry]) =
            match source {
                GlossarySource::Local {
                    id: lid,
                    name,
                    enabled,
                } => (
                    lid.trim(),
                    name.clone(),
                    *enabled,
                    state
                        .local_entries
                        .get(lid.trim())
                        .map(Vec::as_slice)
                        .unwrap_or(&[]),
                ),
                GlossarySource::Subscription {
                    id: sid,
                    url,
                    display_name,
                    enabled,
                } => {
                    let sub = state
                        .subscriptions
                        .iter()
                        .find(|sub| sub.id == *sid && sub.url == url.trim());
                    (
                        sid.trim(),
                        subscription_name(display_name.as_deref(), sub),
                        *enabled,
                        sub.map(|sub| sub.entries.as_slice()).unwrap_or(&[]),
                    )
                }
            };

        if source_id == id {
            let mut omitted = Vec::new();
            if enabled {
                for (index, entry) in entries.iter().enumerate() {
                    let key = entry_key(entry);
                    if let Some(winner) = seen_keys.get(&key) {
                        omitted.push(GlossaryEntryOmission {
                            index,
                            reason: "shadowed",
                            shadowed_by: Some(winner.clone()),
                        });
                    } else if effective_total >= MAX_STORED_GLOSSARY_ENTRIES {
                        omitted.push(GlossaryEntryOmission {
                            index,
                            reason: "limit",
                            shadowed_by: None,
                        });
                    } else {
                        seen_keys.insert(key, source_name.clone());
                        effective_total += 1;
                    }
                }
            }
            return Some(GlossarySourceInspection {
                entries: entries.to_vec(),
                omitted,
            });
        }

        if enabled {
            for entry in entries {
                if effective_total >= MAX_STORED_GLOSSARY_ENTRIES {
                    break;
                }
                let key = entry_key(entry);
                if let std::collections::hash_map::Entry::Vacant(slot) = seen_keys.entry(key) {
                    slot.insert(source_name.clone());
                    effective_total += 1;
                }
            }
        }
    }

    state
        .local_entries
        .get(id)
        .map(|entries| GlossarySourceInspection {
            entries: entries.clone(),
            omitted: Vec::new(),
        })
        .or_else(|| {
            state
                .subscriptions
                .iter()
                .find(|sub| sub.id == id)
                .map(|sub| GlossarySourceInspection {
                    entries: sub.entries.clone(),
                    omitted: Vec::new(),
                })
        })
}

pub(super) fn collect_enabled_entries(state: &StoreState) -> Vec<GlossaryEntry> {
    let mut entries = Vec::new();
    let mut keys = HashSet::new();
    for source in &state.config.sources {
        append_effective_entries(&mut entries, &mut keys, source_entries(source, state));
        if entries.len() >= MAX_STORED_GLOSSARY_ENTRIES {
            break;
        }
    }
    entries
}

pub(super) fn source_entries<'a>(
    source: &'a GlossarySource,
    state: &'a StoreState,
) -> &'a [GlossaryEntry] {
    match source {
        GlossarySource::Local {
            id, enabled: true, ..
        } => state
            .local_entries
            .get(id.trim())
            .map(Vec::as_slice)
            .unwrap_or(&[]),
        GlossarySource::Subscription {
            id,
            url,
            enabled: true,
            ..
        } => state
            .subscriptions
            .iter()
            .find(|sub| sub.id == *id && sub.url == url.trim())
            .map(|sub| sub.entries.as_slice())
            .unwrap_or(&[]),
        _ => &[],
    }
}

pub(super) fn build_statuses(state: &StoreState) -> Vec<GlossaryStatus> {
    let mut keys = HashSet::new();
    let mut effective_total = 0;
    state
        .config
        .sources
        .iter()
        .map(|source| match source {
            GlossarySource::Local { id, name, enabled } => {
                let entries = state
                    .local_entries
                    .get(id.trim())
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                let effective_entry_count = if *enabled {
                    count_effective_entries(entries, &mut keys, &mut effective_total)
                } else {
                    0
                };
                GlossaryStatus {
                    id: id.clone(),
                    source_type: "local".into(),
                    name: name.clone(),
                    enabled: *enabled,
                    url: None,
                    state: if *enabled { "ready" } else { "disabled" }.into(),
                    entry_count: entries.len(),
                    effective_entry_count,
                    omitted_entry_count: if *enabled {
                        entries.len().saturating_sub(effective_entry_count)
                    } else {
                        0
                    },
                    last_attempt_at: None,
                    last_success_at: None,
                    error_code: None,
                    detail: None,
                }
            }
            GlossarySource::Subscription {
                id,
                url,
                display_name,
                enabled,
            } => {
                let sub = state
                    .subscriptions
                    .iter()
                    .find(|sub| sub.id == *id && sub.url == url.trim());
                let entries = sub.map(|sub| sub.entries.as_slice()).unwrap_or(&[]);
                let effective_entry_count = if *enabled {
                    count_effective_entries(entries, &mut keys, &mut effective_total)
                } else {
                    0
                };
                GlossaryStatus {
                    id: id.clone(),
                    source_type: "subscription".into(),
                    name: subscription_name(display_name.as_deref(), sub),
                    enabled: *enabled,
                    url: Some(url.clone()),
                    state: if !enabled {
                        "disabled".into()
                    } else {
                        sub.map(|sub| sub.state.clone())
                            .unwrap_or_else(|| "idle".into())
                    },
                    entry_count: entries.len(),
                    effective_entry_count,
                    omitted_entry_count: if *enabled {
                        entries.len().saturating_sub(effective_entry_count)
                    } else {
                        0
                    },
                    last_attempt_at: sub.and_then(|sub| sub.last_attempt_at.clone()),
                    last_success_at: sub.and_then(|sub| sub.last_success_at.clone()),
                    error_code: sub.and_then(|sub| sub.error_code.clone()),
                    detail: sub.and_then(|sub| sub.detail.clone()),
                }
            }
        })
        .collect()
}

fn append_effective_entries(
    destination: &mut Vec<GlossaryEntry>,
    keys: &mut HashSet<(String, bool, Option<String>)>,
    entries: &[GlossaryEntry],
) {
    for entry in entries {
        if destination.len() >= MAX_STORED_GLOSSARY_ENTRIES {
            break;
        }
        if keys.insert(entry_key(entry)) {
            destination.push(entry.clone());
        }
    }
}

fn count_effective_entries(
    entries: &[GlossaryEntry],
    keys: &mut HashSet<(String, bool, Option<String>)>,
    effective_total: &mut usize,
) -> usize {
    let mut applied = 0;
    for entry in entries {
        if *effective_total >= MAX_STORED_GLOSSARY_ENTRIES {
            break;
        }
        if keys.insert(entry_key(entry)) {
            *effective_total += 1;
            applied += 1;
        }
    }
    applied
}

fn subscription_name(display_name: Option<&str>, state: Option<&SubscriptionState>) -> String {
    display_name
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .or_else(|| state.and_then(|state| state.source_name.clone()))
        .unwrap_or_else(|| "Subscription glossary".into())
}
