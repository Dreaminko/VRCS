//! Local offline Ruby phonetic annotation service (v1: Japanese Sudachi engine).

mod assets;
mod ja;

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock, Weak};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::sync::watch;

pub use assets::{JA_SUDACHI_ASSET_ID, RubyAssetState, RubyAssetStatus};
use assets::RubyAssets;
use ja::JaSudachiEngine;

use crate::config::{JaRubyScript, RubyConfig};
use crate::language_detect::{detect_language, has_explicit_language};
use crate::language_tags::canonical_translation_language;

const MAX_CACHE_ENTRIES: usize = 4_096;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "k", rename_all = "snake_case")]
pub enum RubyRun {
    Plain { t: String },
    Ruby { b: String, r: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RubyAnnotation {
    pub language: Option<String>,
    pub script: Option<String>,
    pub has_ruby: bool,
    pub runs: Vec<RubyRun>,
}

impl RubyAnnotation {
    pub fn plain(text: &str) -> Self {
        Self {
            language: None,
            script: None,
            has_ruby: false,
            runs: if text.is_empty() {
                Vec::new()
            } else {
                vec![RubyRun::Plain { t: text.to_owned() }]
            },
        }
    }
}

pub fn model_directory(shared_model_dir: &Path) -> PathBuf {
    shared_model_dir.join("ruby")
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct CacheKey {
    script: JaRubyScript,
    text: String,
}

struct RubyLruCache {
    capacity: usize,
    tick: u64,
    entries: HashMap<CacheKey, (u64, Arc<RubyAnnotation>)>,
    order: BTreeMap<u64, CacheKey>,
}

impl RubyLruCache {
    fn new(capacity: usize) -> Self {
        Self {
            capacity,
            tick: 0,
            entries: HashMap::new(),
            order: BTreeMap::new(),
        }
    }

    fn get(&mut self, key: &CacheKey) -> Option<Arc<RubyAnnotation>> {
        let (old_tick, value) = self.entries.get_mut(key)?;
        let prev = *old_tick;
        self.tick = self.tick.wrapping_add(1);
        *old_tick = self.tick;
        self.order.remove(&prev);
        self.order.insert(self.tick, key.clone());
        Some(Arc::clone(value))
    }

    fn insert(&mut self, key: CacheKey, value: Arc<RubyAnnotation>) {
        if let Some((old_tick, slot)) = self.entries.get_mut(&key) {
            let prev = *old_tick;
            self.tick = self.tick.wrapping_add(1);
            *old_tick = self.tick;
            *slot = value;
            self.order.remove(&prev);
            self.order.insert(self.tick, key);
            return;
        }
        if self.entries.len() >= self.capacity
            && let Some((_, oldest_key)) = self.order.pop_first()
        {
            self.entries.remove(&oldest_key);
        }
        self.tick = self.tick.wrapping_add(1);
        self.order.insert(self.tick, key.clone());
        self.entries.insert(key, (self.tick, value));
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
    }
}

/// Resolves whether a text item should receive Japanese (`ja`) Ruby annotations.
///
/// Follows the 4-step safety chain so ambiguous context-free pure-Han strings
/// (or Chinese sentences) are never mis-annotated with Japanese furigana.
pub fn resolve_is_japanese(
    text: &str,
    explicit_language: Option<&str>,
    language_hint: Option<&str>,
) -> bool {
    if text.trim().is_empty() {
        return false;
    }
    if let Some(is_ja) = classify_language_tag(explicit_language) {
        return is_ja;
    }
    let detected = detect_language(text);
    if let Some(is_ja) = classify_language_tag(language_hint) {
        if !is_ja {
            return false;
        }
        // Corroborate hint unless heuristic detection positively identifies another language (e.g. "zh" / "ko").
        return detected.is_none_or(|lang| lang == "ja");
    }
    detected == Some("ja")
}

fn classify_language_tag(tag: Option<&str>) -> Option<bool> {
    if !has_explicit_language(tag) {
        return None;
    }
    let (base, _) = canonical_translation_language(tag?);
    if base.is_empty() {
        None
    } else {
        Some(base == "ja")
    }
}

pub struct RubyService {
    config: RwLock<RubyConfig>,
    ja_engine: RwLock<Option<Arc<JaSudachiEngine>>>,
    warming_up: AtomicBool,
    load_lock: tokio::sync::Mutex<()>,
    cache: Mutex<RubyLruCache>,
    assets: RwLock<Option<RubyAssets>>,
    revision: AtomicU64,
    revision_tx: watch::Sender<u64>,
}

impl RubyService {
    pub fn new(
        root_dir: PathBuf,
        sources: Arc<crate::downloads::DownloadSources>,
        initial_config: RubyConfig,
    ) -> Arc<Self> {
        let (revision_tx, _) = watch::channel(1u64);
        let service = Arc::new(Self {
            config: RwLock::new(initial_config),
            ja_engine: RwLock::new(None),
            warming_up: AtomicBool::new(false),
            load_lock: tokio::sync::Mutex::new(()),
            cache: Mutex::new(RubyLruCache::new(MAX_CACHE_ENTRIES)),
            assets: RwLock::new(None),
            revision: AtomicU64::new(1),
            revision_tx,
        });

        let weak: Weak<Self> = Arc::downgrade(&service);
        let hook = Arc::new(move |ready: bool| {
            if let Some(svc) = weak.upgrade() {
                svc.clear_cache();
                svc.bump_revision();
                if ready {
                    svc.spawn_warmup_if_needed();
                }
            }
        });
        let assets = RubyAssets::new(root_dir, sources, Some(hook));
        *service.assets.write().expect("ruby assets init lock") = Some(assets);
        service.spawn_warmup_if_needed();
        service
    }

    fn assets(&self) -> RubyAssets {
        self.assets
            .read()
            .expect("ruby assets lock")
            .clone()
            .expect("ruby assets initialized")
    }

    pub fn model_dir(&self) -> PathBuf {
        self.assets().root_dir()
    }

    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::SeqCst)
    }

    pub fn subscribe_revision(&self) -> watch::Receiver<u64> {
        self.revision_tx.subscribe()
    }

    fn bump_revision(&self) -> u64 {
        let next = self.revision.fetch_add(1, Ordering::SeqCst) + 1;
        let _ = self.revision_tx.send_replace(next);
        next
    }

    pub fn clear_cache(&self) {
        self.cache.lock().expect("ruby cache lock").clear();
    }

    pub fn config(&self) -> RubyConfig {
        self.config.read().expect("ruby config lock").clone()
    }

    pub fn update_config(self: &Arc<Self>, next: RubyConfig) {
        let changed = {
            let mut guard = self.config.write().expect("ruby config lock");
            if *guard == next {
                false
            } else {
                *guard = next;
                true
            }
        };
        if changed {
            self.bump_revision();
            self.spawn_warmup_if_needed();
        }
    }

    pub fn is_dictionary_ready(&self) -> bool {
        self.ja_engine.read().expect("ruby engine lock").is_some() || self.assets().is_ready_fast()
    }

    pub fn spawn_warmup_if_needed(self: &Arc<Self>) {
        let cfg = self.config();
        if !cfg.enabled || !cfg.languages.ja.enabled {
            return;
        }
        if self.ja_engine.read().expect("ruby engine lock").is_some() {
            return;
        }
        if !self.assets().is_ready_fast() {
            return;
        }
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            return;
        };
        if self
            .warming_up
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        let svc = Arc::clone(self);
        handle.spawn(async move {
            let _ = svc.ensure_loaded().await;
            svc.warming_up.store(false, Ordering::SeqCst);
        });
    }

    pub async fn ensure_loaded(&self) -> Result<bool, String> {
        if self.ja_engine.read().expect("ruby engine lock").is_some() {
            return Ok(true);
        }
        let _guard = self.load_lock.lock().await;
        if self.ja_engine.read().expect("ruby engine lock").is_some() {
            return Ok(true);
        }
        let assets = self.assets();
        if !assets.is_ready_fast() {
            return Ok(false);
        }
        let dic_path = assets.system_dic_path();
        let engine = tokio::task::spawn_blocking(move || JaSudachiEngine::load(&dic_path))
            .await
            .map_err(|error| format!("Sudachi warmup worker panicked: {error}"))??;
        *self.ja_engine.write().expect("ruby engine lock") = Some(Arc::new(engine));
        self.bump_revision();
        Ok(true)
    }

    /// Non-blocking annotation entry point for 90/120Hz VR overlay rendering threads.
    ///
    /// Returns `None` if Ruby is disabled, the text is not Japanese, or the dictionary
    /// has not finished background warmup yet.
    pub fn annotate_if_ready(
        self: &Arc<Self>,
        text: &str,
        explicit_language: Option<&str>,
        language_hint: Option<&str>,
    ) -> Option<Arc<RubyAnnotation>> {
        let cfg = self.config();
        if !cfg.enabled || !cfg.languages.ja.enabled {
            return None;
        }
        if !resolve_is_japanese(text, explicit_language, language_hint) {
            return None;
        }
        let script = cfg.languages.ja.script;
        let key = CacheKey {
            script,
            text: text.to_owned(),
        };
        if let Some(cached) = self.cache.lock().expect("ruby cache lock").get(&key) {
            return Some(cached);
        }
        let engine = {
            let guard = self.ja_engine.read().expect("ruby engine lock");
            guard.clone()
        };
        let Some(engine) = engine else {
            self.spawn_warmup_if_needed();
            return None;
        };
        Some(self.compute_and_cache(key, &engine))
    }

    /// Annotation entry point used by HTTP `/api/ruby/annotate` and Anki card export.
    pub async fn annotate_item(
        self: &Arc<Self>,
        text: &str,
        explicit_language: Option<&str>,
        language_hint: Option<&str>,
        script_override: Option<JaRubyScript>,
        ignore_enabled_gate: bool,
    ) -> RubyAnnotation {
        let cfg = self.config();
        if !ignore_enabled_gate && (!cfg.enabled || !cfg.languages.ja.enabled) {
            return RubyAnnotation::plain(text);
        }
        if !resolve_is_japanese(text, explicit_language, language_hint) {
            return RubyAnnotation::plain(text);
        }
        let script = script_override.unwrap_or(cfg.languages.ja.script);
        let key = CacheKey {
            script,
            text: text.to_owned(),
        };
        if let Some(cached) = self.cache.lock().expect("ruby cache lock").get(&key) {
            return (*cached).clone();
        }
        let mut engine = self.ja_engine.read().expect("ruby engine lock").clone();
        if engine.is_none() && self.assets().is_ready_fast() {
            let _ = self.ensure_loaded().await;
            engine = self.ja_engine.read().expect("ruby engine lock").clone();
        }
        let Some(engine) = engine else {
            return RubyAnnotation::plain(text);
        };
        (*self.compute_and_cache(key, &engine)).clone()
    }

    /// Synchronous best-effort annotation for synchronous callers (such as Anki HTML rendering)
    /// when the engine is already loaded or can be loaded directly on a blocking worker thread.
    pub fn annotate_blocking(
        &self,
        text: &str,
        explicit_language: Option<&str>,
        language_hint: Option<&str>,
    ) -> RubyAnnotation {
        let cfg = self.config();
        if !cfg.enabled || !cfg.languages.ja.enabled {
            return RubyAnnotation::plain(text);
        }
        if !resolve_is_japanese(text, explicit_language, language_hint) {
            return RubyAnnotation::plain(text);
        }
        let script = cfg.languages.ja.script;
        let key = CacheKey {
            script,
            text: text.to_owned(),
        };
        if let Some(cached) = self.cache.lock().expect("ruby cache lock").get(&key) {
            return (*cached).clone();
        }
        let mut engine = self.ja_engine.read().expect("ruby engine lock").clone();
        if engine.is_none() && self.assets().is_ready_fast() {
            if let Ok(loaded) = JaSudachiEngine::load(&self.assets().system_dic_path()) {
                let arc = Arc::new(loaded);
                let mut guard = self.ja_engine.write().expect("ruby engine lock");
                if guard.is_none() {
                    *guard = Some(Arc::clone(&arc));
                    self.bump_revision();
                }
                engine = guard.clone();
            }
        }
        let Some(engine) = engine else {
            return RubyAnnotation::plain(text);
        };
        (*self.compute_and_cache(key, &engine)).clone()
    }

    fn compute_and_cache(&self, key: CacheKey, engine: &JaSudachiEngine) -> Arc<RubyAnnotation> {
        let runs = engine.annotate(&key.text, key.script);
        let has_ruby = runs.iter().any(|run| matches!(run, RubyRun::Ruby { .. }));
        let annotation = Arc::new(RubyAnnotation {
            language: Some("ja".into()),
            script: Some(key.script.as_str().into()),
            has_ruby,
            runs,
        });
        self.cache
            .lock()
            .expect("ruby cache lock")
            .insert(key, Arc::clone(&annotation));
        annotation
    }

    fn unload_ja_engine_and_wait(&self) -> Result<(), String> {
        let old = self.ja_engine.write().expect("ruby engine lock").take();
        self.clear_cache();
        if let Some(arc) = old {
            let deadline = Instant::now() + Duration::from_secs(2);
            while Arc::strong_count(&arc) > 1 {
                if Instant::now() >= deadline {
                    return Err("Ruby dictionary is currently in use; try again shortly".into());
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            drop(arc);
            self.bump_revision();
        }
        Ok(())
    }

    pub async fn asset_status(&self) -> Result<RubyAssetStatus, String> {
        self.assets().status().await
    }

    pub fn start_asset_download(&self) -> Result<RubyAssetStatus, String> {
        self.assets().start_download()
    }

    pub async fn cancel_download(&self) -> RubyAssetStatus {
        self.assets().cancel_download().await
    }

    pub async fn delete_asset(self: &Arc<Self>) -> Result<RubyAssetStatus, String> {
        self.cancel_download().await;
        let svc = Arc::clone(self);
        self.assets()
            .delete(move || svc.unload_ja_engine_and_wait())
            .await
    }

    pub async fn move_model_dir(self: &Arc<Self>, destination: PathBuf) -> Result<(), String> {
        self.cancel_download().await;
        let svc = Arc::clone(self);
        self.assets()
            .move_directory(destination, move || svc.unload_ja_engine_and_wait())
            .await?;
        self.spawn_warmup_if_needed();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn japanese_resolution_prevents_misannotating_chinese_and_ambiguous_pure_han() {
        // Explicit Japanese tags are accepted; explicit non-Japanese tags are rejected.
        assert!(resolve_is_japanese("東京", Some("ja"), None));
        assert!(resolve_is_japanese("東京", Some("ja-JP"), None));
        assert!(!resolve_is_japanese("東京", Some("zh-Hans"), None));
        assert!(!resolve_is_japanese("今日はいい天気", Some("zh"), None));

        // Unlabeled pure-Han without corroborating hint stays conservative (false).
        assert!(!resolve_is_japanese("東京", None, None));
        assert!(!resolve_is_japanese("大丈夫", Some("auto"), None));
        assert!(!resolve_is_japanese("汉字测试", None, None));
        assert!(!resolve_is_japanese("今天我们测试功能", None, None));

        // Corroborating Japanese hint (consistent translation source_language or ["ja"] stream)
        // rescues pure-Han Japanese words while still rejecting positive Chinese/Korean text.
        assert!(resolve_is_japanese("東京", None, Some("ja")));
        assert!(resolve_is_japanese("大丈夫", Some("auto"), Some("ja-JP")));
        assert!(!resolve_is_japanese("你好，谢谢你们", None, Some("ja")));
        assert!(!resolve_is_japanese("안녕하세요", None, Some("ja")));

        // Heuristic fallback detects kana-bearing Japanese text without hints.
        assert!(resolve_is_japanese("今日は友達と話しています", None, None));
    }

    #[test]
    fn lru_cache_evicts_least_recently_used_entry() {
        let mut cache = RubyLruCache::new(2);
        let k1 = CacheKey {
            script: JaRubyScript::Hiragana,
            text: "一".into(),
        };
        let k2 = CacheKey {
            script: JaRubyScript::Hiragana,
            text: "二".into(),
        };
        let k3 = CacheKey {
            script: JaRubyScript::Hiragana,
            text: "三".into(),
        };
        let v = Arc::new(RubyAnnotation::plain("x"));

        cache.insert(k1.clone(), Arc::clone(&v));
        cache.insert(k2.clone(), Arc::clone(&v));
        assert!(cache.get(&k1).is_some()); // Touch k1 so k2 becomes LRU
        cache.insert(k3.clone(), Arc::clone(&v));

        assert!(cache.get(&k1).is_some());
        assert!(cache.get(&k2).is_none());
        assert!(cache.get(&k3).is_some());
    }
}
