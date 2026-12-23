use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config::{
    GlossaryEntry, GlossarySource, is_safe_glossary_id, normalize_v1_glossary_entry,
};

use super::remote::validate_remote_entries;
use super::rules::canonicalize_entries;
use super::types::{SubscriptionState, subscription_configs};

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CacheFile {
    subscriptions: Vec<CacheEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct CacheEntry {
    pub(super) id: String,
    pub(super) url: String,
    pub(super) source_name: Option<String>,
    pub(super) entries: Vec<GlossaryEntry>,
    pub(super) etag: Option<String>,
    pub(super) last_modified: Option<String>,
    pub(super) last_success_at: String,
}

#[derive(Debug, Deserialize)]
struct LegacyCacheFile {
    url: String,
    source_name: Option<String>,
    entries: Vec<GlossaryEntry>,
    etag: Option<String>,
    last_modified: Option<String>,
    last_success_at: String,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum CacheDocument {
    Multiple(CacheFile),
    Single(LegacyCacheFile),
}

#[derive(Debug, Serialize, Deserialize)]
struct LocalGlossaryFile {
    version: u32,
    entries: Vec<GlossaryEntry>,
}

pub(super) fn serialize_local_entries(entries: &[GlossaryEntry]) -> Result<Vec<u8>, String> {
    serde_json::to_vec_pretty(&LocalGlossaryFile {
        version: 2,
        entries: entries.to_vec(),
    })
    .map_err(|error| error.to_string())
}

pub(super) fn serialize_cache_payload(
    subscriptions: &[SubscriptionState],
) -> Result<Option<Vec<u8>>, ()> {
    let cache = CacheFile {
        subscriptions: subscriptions
            .iter()
            .filter_map(|state| {
                Some(CacheEntry {
                    id: state.id.clone(),
                    url: state.url.clone(),
                    source_name: state.source_name.clone(),
                    entries: state.entries.clone(),
                    etag: state.etag.clone(),
                    last_modified: state.last_modified.clone(),
                    last_success_at: state.last_success_at.clone()?,
                })
            })
            .collect(),
    };
    if cache.subscriptions.is_empty() {
        return Ok(None);
    }
    match serde_json::to_vec_pretty(&cache) {
        Ok(payload) => Ok(Some(payload)),
        Err(error) => {
            tracing::warn!(%error, "glossary subscription cache could not be serialized");
            Err(())
        }
    }
}

pub(super) fn write_bytes_atomic(path: &Path, payload: Option<Vec<u8>>) -> Result<(), String> {
    let Some(payload) = payload else {
        match fs::remove_file(path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                tracing::warn!(%error, "glossary file could not be removed");
                return Err(error.to_string());
            }
        }
        return Ok(());
    };
    if let Some(parent) = path.parent()
        && let Err(error) = fs::create_dir_all(parent)
    {
        tracing::warn!(%error, "glossary directory could not be created");
        return Err(error.to_string());
    }
    let temp_path = path.with_extension(format!("json.tmp.{}", uuid::Uuid::new_v4()));
    if let Err(error) = fs::write(&temp_path, payload) {
        tracing::warn!(%error, "glossary file could not be written");
        let _ = fs::remove_file(&temp_path);
        return Err(error.to_string());
    }
    if let Err(error) = fs::rename(&temp_path, path) {
        tracing::warn!(%error, "glossary file could not be replaced");
        let _ = fs::remove_file(&temp_path);
        return Err(error.to_string());
    }
    Ok(())
}

pub(super) fn local_glossary_path(local_dir: &Path, id: &str) -> PathBuf {
    local_dir.join(format!("{}.json", id.trim()))
}

pub(super) fn load_local_entries_file(local_dir: &Path, id: &str) -> Option<Vec<GlossaryEntry>> {
    let id = id.trim();
    if !is_safe_glossary_id(id) {
        return None;
    }
    let bytes = fs::read(local_glossary_path(local_dir, id)).ok()?;
    let mut file: LocalGlossaryFile = serde_json::from_slice(&bytes).ok()?;
    if !matches!(file.version, 1 | 2) {
        return None;
    }
    if file.version == 1 {
        for entry in &mut file.entries {
            normalize_v1_glossary_entry(entry);
        }
    }
    canonicalize_entries(&mut file.entries);
    Some(file.entries)
}

pub(super) fn load_all_local_entries(
    local_dir: &Path,
    sources: &[GlossarySource],
) -> HashMap<String, Vec<GlossaryEntry>> {
    let mut map = HashMap::new();
    for source in sources {
        if let GlossarySource::Local { id, .. } = source
            && let Some(entries) = load_local_entries_file(local_dir, id)
        {
            map.insert(id.trim().to_owned(), entries);
        }
    }
    map
}

pub(super) fn load_cache(
    path: &Path,
    glossary_sources: &[GlossarySource],
) -> HashMap<String, CacheEntry> {
    let Ok(bytes) = fs::read(path) else {
        return HashMap::new();
    };
    let Ok(document) = serde_json::from_slice::<CacheDocument>(&bytes) else {
        return HashMap::new();
    };
    let configured = subscription_configs(glossary_sources);
    let entries = match document {
        CacheDocument::Multiple(cache) => cache.subscriptions,
        CacheDocument::Single(cache) => {
            let Some((id, _, _, _)) = configured.iter().find(|(_, url, _, _)| *url == cache.url)
            else {
                return HashMap::new();
            };
            vec![CacheEntry {
                id: id.clone(),
                url: cache.url,
                source_name: cache.source_name,
                entries: cache.entries,
                etag: cache.etag,
                last_modified: cache.last_modified,
                last_success_at: cache.last_success_at,
            }]
        }
    };
    let configured = configured
        .into_iter()
        .map(|(id, url, _, _)| (id, url))
        .collect::<HashMap<_, _>>();
    entries
        .into_iter()
        .filter_map(|mut cache| {
            if configured.get(&cache.id) != Some(&cache.url) {
                return None;
            }
            for entry in &mut cache.entries {
                normalize_v1_glossary_entry(entry);
            }
            validate_remote_entries(&cache.entries).ok()?;
            canonicalize_entries(&mut cache.entries);
            Some((cache.id.clone(), cache))
        })
        .collect()
}
