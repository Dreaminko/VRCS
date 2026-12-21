//! Reference-only registry for user-imported local GGUF models.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, RwLock};

use serde::{Deserialize, Serialize};

use crate::providers::{
    CAPABILITY_IMAGE_UNDERSTANDING, CAPABILITY_TEXT_GENERATION, CAPABILITY_TEXT_TRANSLATION,
};

pub use super::gguf::LocalTranslationProtocol;
use super::gguf::{self, GgufInspection, GgufMetadata};
use super::model_catalog::{ModelCatalog, ModelDetails, ReasoningControl, ReasoningOptions};

const ALLOWED_CAPABILITIES: [&str; 3] = [
    CAPABILITY_TEXT_GENERATION,
    CAPABILITY_TEXT_TRANSLATION,
    CAPABILITY_IMAGE_UNDERSTANDING,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalTranslationProtocolSetting {
    #[default]
    Auto,
    StandardChat,
    PlamoPfml3,
    TranslateGemma,
    IndexTranslate,
    HunyuanMt,
}

impl LocalTranslationProtocolSetting {
    pub fn explicit(self) -> Option<LocalTranslationProtocol> {
        match self {
            Self::Auto => None,
            Self::StandardChat => Some(LocalTranslationProtocol::StandardChat),
            Self::PlamoPfml3 => Some(LocalTranslationProtocol::PlamoPfml3),
            Self::TranslateGemma => Some(LocalTranslationProtocol::TranslateGemma),
            Self::IndexTranslate => Some(LocalTranslationProtocol::IndexTranslate),
            Self::HunyuanMt => Some(LocalTranslationProtocol::HunyuanMt),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LocalLlamaOptions {
    pub device: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu_device: Option<String>,
    pub gpu_layers: i32,
    pub ctx_size: u32,
    pub parallel: u8,
    pub threads: Option<u16>,
    pub jinja: bool,
    pub reasoning_format: String,
    pub request_timeout_ms: u64,
    pub idle_unload_seconds: u32,
    #[serde(default)]
    pub translation_protocol: LocalTranslationProtocolSetting,
}

impl Default for LocalLlamaOptions {
    fn default() -> Self {
        Self {
            device: "auto".into(),
            gpu_device: None,
            gpu_layers: -1,
            ctx_size: 4096,
            parallel: 1,
            threads: None,
            jinja: true,
            reasoning_format: "auto".into(),
            request_timeout_ms: 60_000,
            idle_unload_seconds: 300,
            translation_protocol: LocalTranslationProtocolSetting::Auto,
        }
    }
}

impl LocalLlamaOptions {
    pub fn validate(&self) -> Result<(), String> {
        if !matches!(self.device.as_str(), "auto" | "gpu" | "cpu") {
            return Err(format!("Unsupported device mode: {}", self.device));
        }
        if let Some(gpu_device) = &self.gpu_device {
            crate::gpu::validate_gpu_preference(gpu_device)?;
        }
        if !(-1..=999).contains(&self.gpu_layers) {
            return Err("gpu_layers must be -1 (all) or between 0 and 999".into());
        }
        if !(512..=65_536).contains(&self.ctx_size) {
            return Err("ctx_size must be between 512 and 65536".into());
        }
        if !(1..=4).contains(&self.parallel) {
            return Err("parallel must be between 1 and 4".into());
        }
        if let Some(threads) = self.threads
            && !(1..=64).contains(&threads)
        {
            return Err("threads must be between 1 and 64".into());
        }
        if !matches!(self.reasoning_format.as_str(), "auto" | "deepseek" | "none") {
            return Err(format!(
                "Unsupported reasoning_format: {}",
                self.reasoning_format
            ));
        }
        if !(5_000..=300_000).contains(&self.request_timeout_ms) {
            return Err("request_timeout_ms must be between 5000 and 300000".into());
        }
        if self.idle_unload_seconds > 86_400 {
            return Err("idle_unload_seconds must not exceed 86400".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomLocalModelRecord {
    pub id: String,
    pub name: String,
    pub model_path: PathBuf,
    #[serde(default)]
    pub shard_files: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mmproj_path: Option<PathBuf>,
    pub total_bytes: u64,
    pub metadata: GgufMetadata,
    pub capabilities: Vec<String>,
    #[serde(default)]
    pub options: LocalLlamaOptions,
    pub imported_at: String,
}

impl CustomLocalModelRecord {
    pub fn resolved_translation_protocol(&self) -> LocalTranslationProtocol {
        if let Some(explicit) = self.options.translation_protocol.explicit() {
            return explicit;
        }
        self.metadata
            .detected_translation_protocol
            .unwrap_or_else(|| {
                gguf::infer_translation_protocol_from_identity(
                    self.metadata.architecture.as_deref(),
                    self.metadata.name.as_deref(),
                    &self.model_path,
                )
            })
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct CustomLocalModelView {
    #[serde(flatten)]
    pub record: CustomLocalModelRecord,
    pub status: &'static str,
    pub effective_translation_protocol: LocalTranslationProtocol,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportLocalModelInput {
    pub model_path: String,
    #[serde(default)]
    pub mmproj_path: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub capabilities: Option<Vec<String>>,
    #[serde(default)]
    pub options: Option<LocalLlamaOptions>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateLocalModelInput {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub model_path: Option<String>,
    #[serde(default, deserialize_with = "deserialize_nullable_string")]
    pub mmproj_path: Option<Option<String>>,
    #[serde(default)]
    pub capabilities: Option<Vec<String>>,
    #[serde(default)]
    pub options: Option<LocalLlamaOptions>,
}

fn deserialize_nullable_string<'de, D>(deserializer: D) -> Result<Option<Option<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer).map(Some)
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct RegistryFile {
    #[serde(default = "default_registry_version")]
    version: u32,
    #[serde(default)]
    models: Vec<CustomLocalModelRecord>,
}

fn default_registry_version() -> u32 {
    1
}

pub struct CustomLocalModels {
    registry_path: PathBuf,
    write_lock: Mutex<()>,
    records: RwLock<Vec<CustomLocalModelRecord>>,
}

impl CustomLocalModels {
    pub fn load(registry_path: PathBuf) -> Result<Self, String> {
        let records = match std::fs::read(&registry_path) {
            Ok(bytes) => {
                let mut parsed: RegistryFile = serde_json::from_slice(&bytes).map_err(|error| {
                    format!(
                        "Could not parse custom local model registry {}: {error}",
                        registry_path.display()
                    )
                })?;
                for record in &mut parsed.models {
                    record.model_path =
                        gguf::clean_display_path(std::mem::take(&mut record.model_path));
                    record.mmproj_path = record.mmproj_path.take().map(gguf::clean_display_path);
                }
                parsed.models
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(error) => {
                return Err(format!(
                    "Could not read custom local model registry {}: {error}",
                    registry_path.display()
                ));
            }
        };
        Ok(Self {
            registry_path,
            write_lock: Mutex::new(()),
            records: RwLock::new(records),
        })
    }

    fn snapshot_records(&self) -> Vec<CustomLocalModelRecord> {
        self.records
            .read()
            .expect("custom local models lock")
            .clone()
    }

    pub fn inspect(
        model_path: &Path,
        mmproj_path: Option<&Path>,
    ) -> Result<GgufInspection, String> {
        gguf::inspect_model_files(model_path, mmproj_path)
    }

    pub fn list(&self) -> Vec<CustomLocalModelView> {
        self.snapshot_records()
            .into_iter()
            .map(record_to_view)
            .collect()
    }

    pub fn model_ids(&self) -> Vec<String> {
        self.records
            .read()
            .expect("custom local models lock")
            .iter()
            .map(|record| record.id.clone())
            .collect()
    }

    pub fn has_any(&self) -> bool {
        !self
            .records
            .read()
            .expect("custom local models lock")
            .is_empty()
    }

    pub fn has_ready(&self) -> bool {
        self.snapshot_records().iter().any(record_files_ready)
    }

    pub fn get(&self, id: &str) -> Option<CustomLocalModelRecord> {
        self.records
            .read()
            .expect("custom local models lock")
            .iter()
            .find(|record| record.id == id)
            .cloned()
    }

    pub fn import(&self, input: ImportLocalModelInput) -> Result<CustomLocalModelView, String> {
        let model_path = trimmed_path(&input.model_path, "Model path is required")?;
        let mmproj_path = input
            .mmproj_path
            .as_deref()
            .map(str::trim)
            .filter(|path| !path.is_empty())
            .map(PathBuf::from);
        let inspected = Self::inspect(&model_path, mmproj_path.as_deref())?;

        let name = normalize_name(input.name.as_deref(), &inspected.display_name)?;
        let mut options = input.options.unwrap_or_else(|| LocalLlamaOptions {
            ctx_size: inspected.recommended_ctx_size,
            ..LocalLlamaOptions::default()
        });
        options.validate()?;
        if let Some(max_ctx) = inspected.metadata.context_length {
            options.ctx_size = options.ctx_size.min(max_ctx).max(512);
        }

        let resolved_protocol = options.translation_protocol.explicit().unwrap_or_else(|| {
            inspected
                .metadata
                .detected_translation_protocol
                .unwrap_or_else(|| {
                    gguf::infer_translation_protocol_from_identity(
                        inspected.metadata.architecture.as_deref(),
                        inspected.metadata.name.as_deref(),
                        &inspected.model_path,
                    )
                })
        });
        let capabilities = normalize_capabilities(
            input.capabilities,
            inspected.mmproj_path.is_some(),
            resolved_protocol.is_dedicated(),
        )?;

        let record = {
            let _write_guard = self
                .write_lock
                .lock()
                .expect("custom local models write lock");
            let mut updated = self.snapshot_records();
            let id = unique_model_id(&name, &updated);
            let record = CustomLocalModelRecord {
                id,
                name,
                model_path: inspected.model_path,
                shard_files: inspected.shard_files,
                mmproj_path: inspected.mmproj_path,
                total_bytes: inspected.total_bytes,
                metadata: inspected.metadata,
                capabilities,
                options,
                imported_at: crate::models::now_iso8601(),
            };
            updated.push(record.clone());
            save_registry(&self.registry_path, &updated)?;
            *self.records.write().expect("custom local models lock") = updated;
            record
        };
        Ok(record_to_view(record))
    }

    pub fn update(
        &self,
        id: &str,
        patch: UpdateLocalModelInput,
    ) -> Result<CustomLocalModelView, String> {
        self.update_with(id, patch, Self::inspect, save_registry)
    }

    fn update_with<FInspect, FSave>(
        &self,
        id: &str,
        patch: UpdateLocalModelInput,
        inspect_fn: FInspect,
        save_fn: FSave,
    ) -> Result<CustomLocalModelView, String>
    where
        FInspect: FnOnce(&Path, Option<&Path>) -> Result<GgufInspection, String>,
        FSave: FnOnce(&Path, &[CustomLocalModelRecord]) -> Result<(), String>,
    {
        let next = {
            let _write_guard = self
                .write_lock
                .lock()
                .expect("custom local models write lock");
            let mut updated = self.snapshot_records();
            let index = updated
                .iter()
                .position(|record| record.id == id)
                .ok_or_else(|| format!("Unknown custom local model: {id}"))?;
            let mut next = updated[index].clone();

            let next_model_path = match patch.model_path.as_deref() {
                Some(raw) => trimmed_path(raw, "Model path must not be empty")?,
                None => next.model_path.clone(),
            };
            let next_mmproj_path = match &patch.mmproj_path {
                Some(Some(raw)) => {
                    let trimmed = raw.trim();
                    if trimmed.is_empty() {
                        None
                    } else {
                        Some(PathBuf::from(trimmed))
                    }
                }
                Some(None) => None,
                None => next.mmproj_path.clone(),
            };
            let paths_changed = patch.model_path.is_some() || patch.mmproj_path.is_some();
            if paths_changed {
                let inspected = inspect_fn(&next_model_path, next_mmproj_path.as_deref())?;
                next.model_path = inspected.model_path;
                next.shard_files = inspected.shard_files;
                next.mmproj_path = inspected.mmproj_path;
                next.total_bytes = inspected.total_bytes;
                next.metadata = inspected.metadata;
            }
            if let Some(raw_name) = patch.name.as_deref() {
                next.name = normalize_name(Some(raw_name), &next.name)?;
            }
            if let Some(options) = patch.options {
                options.validate()?;
                next.options = options;
            }
            if let Some(capabilities) = patch.capabilities {
                next.capabilities = normalize_capabilities(
                    Some(capabilities),
                    next.mmproj_path.is_some(),
                    next.resolved_translation_protocol().is_dedicated(),
                )?;
            } else if next.mmproj_path.is_none() {
                next.capabilities
                    .retain(|cap| cap != CAPABILITY_IMAGE_UNDERSTANDING);
                if next.capabilities.is_empty() {
                    let fallback = if next.resolved_translation_protocol().is_dedicated() {
                        CAPABILITY_TEXT_TRANSLATION
                    } else {
                        CAPABILITY_TEXT_GENERATION
                    };
                    next.capabilities.push(fallback.into());
                }
            } else if patch.mmproj_path.is_some()
                && next.mmproj_path.is_some()
                && !next
                    .capabilities
                    .iter()
                    .any(|cap| cap == CAPABILITY_IMAGE_UNDERSTANDING)
            {
                next.capabilities
                    .push(CAPABILITY_IMAGE_UNDERSTANDING.into());
            }

            updated[index] = next.clone();
            save_fn(&self.registry_path, &updated)?;
            *self.records.write().expect("custom local models lock") = updated;
            next
        };
        Ok(record_to_view(next))
    }

    /// Removes the registry entry only. Never deletes files referenced on disk.
    pub fn delete(&self, id: &str) -> Result<bool, String> {
        let _write_guard = self
            .write_lock
            .lock()
            .expect("custom local models write lock");
        let mut updated = self.snapshot_records();
        let Some(index) = updated.iter().position(|record| record.id == id) else {
            return Ok(false);
        };
        updated.remove(index);
        save_registry(&self.registry_path, &updated)?;
        *self.records.write().expect("custom local models lock") = updated;
        Ok(true)
    }

    pub fn model_catalog(&self) -> ModelCatalog {
        let records = self.snapshot_records();
        let mut catalog = ModelCatalog::default();
        for record in &records {
            catalog.models.push(record.id.clone());
            let mut details = ModelDetails::default();
            let supports_vision = record.mmproj_path.is_some()
                && record
                    .capabilities
                    .iter()
                    .any(|cap| cap == CAPABILITY_IMAGE_UNDERSTANDING);
            details.input_modalities = if supports_vision {
                vec!["text".into(), "image".into()]
            } else {
                vec!["text".into()]
            };
            details.output_modalities = vec!["text".into()];
            details.context_tokens = Some(record.options.ctx_size);
            if record.options.reasoning_format != "none" {
                details.reasoning = Some(ReasoningOptions {
                    supported: Some(true),
                    can_disable: Some(true),
                    controls: vec![ReasoningControl::Toggle],
                    ..Default::default()
                });
            }
            details
                .field_sources
                .insert("input_modalities".into(), "provider_api".into());
            details.status = Some(
                if record_files_ready(record) {
                    "ready"
                } else {
                    "missing"
                }
                .into(),
            );
            catalog.model_details.insert(record.id.clone(), details);
        }
        catalog
    }
}

pub fn record_files_ready(record: &CustomLocalModelRecord) -> bool {
    gguf::verify_model_files_exist(
        &record.model_path,
        &record.shard_files,
        record.mmproj_path.as_deref(),
    )
}

fn record_to_view(record: CustomLocalModelRecord) -> CustomLocalModelView {
    let status = if record_files_ready(&record) {
        "ready"
    } else {
        "missing"
    };
    let effective_translation_protocol = record.resolved_translation_protocol();
    CustomLocalModelView {
        record,
        status,
        effective_translation_protocol,
    }
}

fn trimmed_path(raw: &str, empty_error: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(empty_error.into());
    }
    Ok(PathBuf::from(trimmed))
}

fn normalize_name(requested: Option<&str>, fallback: &str) -> Result<String, String> {
    let candidate = requested
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(fallback)
        .trim();
    if candidate.is_empty() {
        return Err("Model display name must not be empty".into());
    }
    if candidate.chars().count() > 120 || candidate.chars().any(char::is_control) {
        return Err("Model display name must be at most 120 single-line characters".into());
    }
    Ok(candidate.to_owned())
}

fn normalize_capabilities(
    requested: Option<Vec<String>>,
    has_mmproj: bool,
    is_dedicated_translation: bool,
) -> Result<Vec<String>, String> {
    let items = match requested {
        Some(list) => list,
        None => {
            let mut defaults = if is_dedicated_translation {
                vec![CAPABILITY_TEXT_TRANSLATION.to_owned()]
            } else {
                vec![
                    CAPABILITY_TEXT_GENERATION.to_owned(),
                    CAPABILITY_TEXT_TRANSLATION.to_owned(),
                ]
            };
            if has_mmproj {
                defaults.push(CAPABILITY_IMAGE_UNDERSTANDING.to_owned());
            }
            return Ok(defaults);
        }
    };
    if items.is_empty() {
        return Err("Select at least one model capability".into());
    }
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        if !ALLOWED_CAPABILITIES.contains(&item.as_str()) {
            return Err(format!("Unsupported local model capability: {item}"));
        }
        if item == CAPABILITY_IMAGE_UNDERSTANDING && !has_mmproj {
            return Err("Image understanding requires an mmproj GGUF file".into());
        }
        if seen.insert(item.clone()) {
            out.push(item);
        }
    }
    Ok(out)
}

fn unique_model_id(name: &str, existing: &[CustomLocalModelRecord]) -> String {
    let mut slug = String::new();
    let mut last_dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash && !slug.is_empty() {
            slug.push('-');
            last_dash = true;
        }
        if slug.len() >= 40 {
            break;
        }
    }
    let slug = slug.trim_matches('-');
    let base = if slug.is_empty() { "model" } else { slug };
    loop {
        let suffix = &uuid::Uuid::new_v4().simple().to_string()[..6];
        let candidate = format!("local-{base}-{suffix}");
        if !existing.iter().any(|record| record.id == candidate) {
            return candidate;
        }
    }
}

fn save_registry(path: &Path, records: &[CustomLocalModelRecord]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("Could not create registry directory: {error}"))?;
    }
    let payload = RegistryFile {
        version: default_registry_version(),
        models: records.to_vec(),
    };
    let bytes = serde_json::to_vec_pretty(&payload)
        .map_err(|error| format!("Could not serialize custom local model registry: {error}"))?;
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, bytes)
        .map_err(|error| format!("Could not write custom local model registry: {error}"))?;
    if cfg!(windows) && path.exists() {
        std::fs::remove_file(path)
            .map_err(|error| format!("Could not update custom local model registry: {error}"))?;
    }
    std::fs::rename(&temporary, path)
        .map_err(|error| format!("Could not save custom local model registry: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_test_gguf(path: &Path, arch: &str, name: &str) {
        let mut out = Vec::new();
        out.extend_from_slice(b"GGUF");
        out.extend_from_slice(&3u32.to_le_bytes());
        out.extend_from_slice(&0u64.to_le_bytes());
        out.extend_from_slice(&2u64.to_le_bytes());
        for (k, v) in [("general.architecture", arch), ("general.name", name)] {
            out.extend_from_slice(&(k.len() as u64).to_le_bytes());
            out.extend_from_slice(k.as_bytes());
            out.extend_from_slice(&8u32.to_le_bytes());
            out.extend_from_slice(&(v.len() as u64).to_le_bytes());
            out.extend_from_slice(v.as_bytes());
        }
        std::fs::write(path, out).unwrap();
    }

    #[test]
    fn import_update_catalog_and_delete_preserves_disk_files() {
        let dir = tempfile::tempdir().unwrap();
        let model = dir.path().join("qwen3.gguf");
        let mmproj = dir.path().join("mmproj-f16.gguf");
        write_test_gguf(&model, "qwen3", "Qwen3 Test");
        write_test_gguf(&mmproj, "clip", "CLIP Projector");
        let registry_path = dir.path().join("custom-local-models.json");

        let store = CustomLocalModels::load(registry_path.clone()).unwrap();
        assert!(!store.has_any());

        let view = store
            .import(ImportLocalModelInput {
                model_path: model.to_string_lossy().into_owned(),
                mmproj_path: None,
                name: None,
                capabilities: None,
                options: None,
            })
            .unwrap();
        assert_eq!(view.status, "ready");
        assert_eq!(view.record.name, "Qwen3 Test");
        assert_eq!(
            view.record.capabilities,
            vec![CAPABILITY_TEXT_GENERATION, CAPABILITY_TEXT_TRANSLATION]
        );

        let catalog = store.model_catalog();
        assert_eq!(
            catalog.model_details[&view.record.id].input_modalities,
            vec!["text"]
        );

        let updated = store
            .update(
                &view.record.id,
                UpdateLocalModelInput {
                    name: Some("Qwen3 VL".into()),
                    mmproj_path: Some(Some(mmproj.to_string_lossy().into_owned())),
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(
            updated
                .record
                .capabilities
                .contains(&CAPABILITY_IMAGE_UNDERSTANDING.to_owned())
        );
        let catalog = store.model_catalog();
        assert_eq!(
            catalog.model_details[&view.record.id].input_modalities,
            vec!["text", "image"]
        );

        // Reload from disk verifies persistence.
        let reloaded = CustomLocalModels::load(registry_path).unwrap();
        assert_eq!(reloaded.list().len(), 1);

        // Deleting removes only the registry record and leaves files untouched.
        assert!(reloaded.delete(&view.record.id).unwrap());
        assert!(!reloaded.has_any());
        assert!(model.is_file());
        assert!(mmproj.is_file());
    }

    #[test]
    fn missing_file_is_reported_without_breaking_registry() {
        let dir = tempfile::tempdir().unwrap();
        let model = dir.path().join("temp.gguf");
        write_test_gguf(&model, "llama", "Temp Model");
        let store = CustomLocalModels::load(dir.path().join("custom-local-models.json")).unwrap();
        let view = store
            .import(ImportLocalModelInput {
                model_path: model.to_string_lossy().into_owned(),
                mmproj_path: None,
                name: None,
                capabilities: None,
                options: None,
            })
            .unwrap();
        std::fs::remove_file(&model).unwrap();

        let listed = store.list();
        assert_eq!(listed[0].status, "missing");
        assert!(!store.has_ready());
        assert!(store.get(&view.record.id).is_some());
        assert_eq!(store.model_ids(), vec![view.record.id.clone()]);
        let catalog = store.model_catalog();
        assert_eq!(catalog.models, vec![view.record.id.clone()]);
        assert_eq!(
            catalog.model_details[&view.record.id].status.as_deref(),
            Some("missing")
        );
    }

    #[test]
    fn concurrent_reads_do_not_block_during_update_inspect_and_save() {
        use std::sync::{Arc, Barrier};

        let dir = tempfile::tempdir().unwrap();
        let model_a = dir.path().join("a.gguf");
        let model_b = dir.path().join("b.gguf");
        write_test_gguf(&model_a, "qwen3", "Model A");
        write_test_gguf(&model_b, "qwen3", "Model B");
        let registry_path = dir.path().join("custom-local-models.json");

        let store = Arc::new(CustomLocalModels::load(registry_path).unwrap());
        let imported = store
            .import(ImportLocalModelInput {
                model_path: model_a.to_string_lossy().into_owned(),
                mmproj_path: None,
                name: None,
                capabilities: None,
                options: None,
            })
            .unwrap();
        let id = imported.record.id.clone();

        let inspect_entered = Arc::new(Barrier::new(2));
        let inspect_release = Arc::new(Barrier::new(2));
        let save_entered = Arc::new(Barrier::new(2));
        let save_release = Arc::new(Barrier::new(2));

        let writer_store = Arc::clone(&store);
        let writer_id = id.clone();
        let model_b_str = model_b.to_string_lossy().into_owned();
        let w_inspect_entered = Arc::clone(&inspect_entered);
        let w_inspect_release = Arc::clone(&inspect_release);
        let w_save_entered = Arc::clone(&save_entered);
        let w_save_release = Arc::clone(&save_release);

        let writer = std::thread::spawn(move || {
            writer_store
                .update_with(
                    &writer_id,
                    UpdateLocalModelInput {
                        name: Some("Model B Updated".into()),
                        model_path: Some(model_b_str),
                        ..Default::default()
                    },
                    move |model_path, mmproj_path| {
                        w_inspect_entered.wait();
                        let inspected = CustomLocalModels::inspect(model_path, mmproj_path);
                        w_inspect_release.wait();
                        inspected
                    },
                    move |path, records| {
                        w_save_entered.wait();
                        let result = save_registry(path, records);
                        w_save_release.wait();
                        result
                    },
                )
                .unwrap()
        });

        // While update is paused inside inspect, concurrent reads must not block.
        inspect_entered.wait();
        assert_eq!(store.get(&id).unwrap().name, "Model A");
        assert_eq!(store.model_ids(), vec![id.clone()]);
        assert_eq!(store.model_catalog().models, vec![id.clone()]);
        inspect_release.wait();

        // While update is paused inside save_registry, concurrent reads must not block.
        save_entered.wait();
        assert_eq!(store.get(&id).unwrap().name, "Model A");
        assert_eq!(store.model_ids(), vec![id.clone()]);
        save_release.wait();

        let updated = writer.join().unwrap();
        assert_eq!(updated.record.name, "Model B Updated");
        assert_eq!(store.get(&id).unwrap().name, "Model B Updated");
    }

    #[test]
    fn concurrent_updates_are_serialized_without_lost_writes() {
        use std::sync::{Arc, Barrier};

        let dir = tempfile::tempdir().unwrap();
        let model_a = dir.path().join("a.gguf");
        let model_b = dir.path().join("b.gguf");
        write_test_gguf(&model_a, "qwen3", "Model A");
        write_test_gguf(&model_b, "qwen3", "Model B");
        let registry_path = dir.path().join("custom-local-models.json");

        let store = Arc::new(CustomLocalModels::load(registry_path.clone()).unwrap());
        let first = store
            .import(ImportLocalModelInput {
                model_path: model_a.to_string_lossy().into_owned(),
                mmproj_path: None,
                name: None,
                capabilities: None,
                options: None,
            })
            .unwrap();
        let second = store
            .import(ImportLocalModelInput {
                model_path: model_b.to_string_lossy().into_owned(),
                mmproj_path: None,
                name: None,
                capabilities: None,
                options: None,
            })
            .unwrap();

        let save_entered = Arc::new(Barrier::new(2));
        let save_release = Arc::new(Barrier::new(2));

        let s1 = Arc::clone(&store);
        let id1 = first.record.id.clone();
        let entered1 = Arc::clone(&save_entered);
        let release1 = Arc::clone(&save_release);
        let t1 = std::thread::spawn(move || {
            s1.update_with(
                &id1,
                UpdateLocalModelInput {
                    name: Some("Model A Renamed".into()),
                    ..Default::default()
                },
                CustomLocalModels::inspect,
                move |path, records| {
                    entered1.wait();
                    let result = save_registry(path, records);
                    release1.wait();
                    result
                },
            )
            .unwrap()
        });

        save_entered.wait();
        let s2 = Arc::clone(&store);
        let id2 = second.record.id.clone();
        let t2 = std::thread::spawn(move || {
            s2.update(
                &id2,
                UpdateLocalModelInput {
                    name: Some("Model B Renamed".into()),
                    ..Default::default()
                },
            )
            .unwrap()
        });
        save_release.wait();

        t1.join().unwrap();
        t2.join().unwrap();

        assert_eq!(store.get(&first.record.id).unwrap().name, "Model A Renamed");
        assert_eq!(
            store.get(&second.record.id).unwrap().name,
            "Model B Renamed"
        );
        let reloaded = CustomLocalModels::load(registry_path).unwrap();
        assert_eq!(
            reloaded.get(&first.record.id).unwrap().name,
            "Model A Renamed"
        );
        assert_eq!(
            reloaded.get(&second.record.id).unwrap().name,
            "Model B Renamed"
        );
    }

    #[test]
    fn failed_save_registry_leaves_in_memory_records_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let model = dir.path().join("qwen3.gguf");
        write_test_gguf(&model, "qwen3", "Original Name");
        let store = CustomLocalModels::load(dir.path().join("custom-local-models.json")).unwrap();
        let imported = store
            .import(ImportLocalModelInput {
                model_path: model.to_string_lossy().into_owned(),
                mmproj_path: None,
                name: None,
                capabilities: None,
                options: None,
            })
            .unwrap();

        let err = store
            .update_with(
                &imported.record.id,
                UpdateLocalModelInput {
                    name: Some("Should Not Commit".into()),
                    ..Default::default()
                },
                CustomLocalModels::inspect,
                |_, _| Err("simulated disk error".into()),
            )
            .unwrap_err();
        assert_eq!(err, "simulated disk error");
        assert_eq!(
            store.get(&imported.record.id).unwrap().name,
            "Original Name"
        );
    }

    #[test]
    fn dedicated_translation_models_default_to_translation_only_and_legacy_records_resolve() {
        let dir = tempfile::tempdir().unwrap();
        let plamo = dir.path().join("plamo-3-translate-2b-Q4_K_M.gguf");
        write_test_gguf(&plamo, "plamo3", "PLaMo 3 Translate 2B");
        let store = CustomLocalModels::load(dir.path().join("custom-local-models.json")).unwrap();
        let imported = store
            .import(ImportLocalModelInput {
                model_path: plamo.to_string_lossy().into_owned(),
                mmproj_path: None,
                name: None,
                capabilities: None,
                options: None,
            })
            .unwrap();
        assert_eq!(
            imported.effective_translation_protocol,
            LocalTranslationProtocol::PlamoPfml3
        );
        assert_eq!(
            imported.record.capabilities,
            vec![CAPABILITY_TEXT_TRANSLATION]
        );

        // Manual override takes precedence over auto-detection.
        let overridden = store
            .update(
                &imported.record.id,
                UpdateLocalModelInput {
                    options: Some(LocalLlamaOptions {
                        translation_protocol: LocalTranslationProtocolSetting::StandardChat,
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(
            overridden.effective_translation_protocol,
            LocalTranslationProtocol::StandardChat
        );

        // Legacy registry file lacking translation_protocol and detected_translation_protocol still loads & infers.
        let legacy_path = dir.path().join("legacy-models.json");
        let legacy = serde_json::json!({
            "version": 1,
            "models": [{
                "id": "local-plamo-legacy",
                "name": "plamo-3-translate-2b-q4_k_m",
                "model_path": plamo,
                "shard_files": ["plamo-3-translate-2b-Q4_K_M.gguf"],
                "total_bytes": 123,
                "metadata": {
                    "name": "plamo-3-translate-2b",
                    "architecture": "plamo3",
                    "file_type": 15,
                    "quantization": "Q4_K_M",
                    "context_length": 8192,
                    "has_chat_template": true,
                    "split_no": null,
                    "split_count": null,
                    "is_mmproj": false
                },
                "capabilities": ["text_generation", "text_translation"],
                "options": {
                    "device": "auto",
                    "gpu_layers": -1,
                    "ctx_size": 4096,
                    "parallel": 1,
                    "threads": null,
                    "jinja": true,
                    "reasoning_format": "auto",
                    "request_timeout_ms": 60000,
                    "idle_unload_seconds": 300
                },
                "imported_at": "2026-12-01T00:00:00Z"
            }]
        });
        std::fs::write(&legacy_path, serde_json::to_vec(&legacy).unwrap()).unwrap();
        let reloaded = CustomLocalModels::load(legacy_path).unwrap();
        let record = reloaded.get("local-plamo-legacy").unwrap();
        assert_eq!(
            record.options.translation_protocol,
            LocalTranslationProtocolSetting::Auto
        );
        assert_eq!(
            record.resolved_translation_protocol(),
            LocalTranslationProtocol::PlamoPfml3
        );
    }
}
