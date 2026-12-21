//! Bounded GGUF v2/v3 header parser and file-set inspector for local llama.cpp models.

use std::collections::HashSet;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const GGUF_MAGIC: [u8; 4] = *b"GGUF";
const MAX_KV_COUNT: u64 = 16_384;
const MAX_STRING_BYTES: usize = 1024 * 1024;
const MAX_ARRAY_LEN: usize = 2_000_000;
const MAX_ARRAY_DEPTH: u8 = 4;
const MAX_HEADER_BYTES: u64 = 128 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalTranslationProtocol {
    #[default]
    StandardChat,
    PlamoPfml3,
    TranslateGemma,
    IndexTranslate,
    HunyuanMt,
}

impl LocalTranslationProtocol {
    pub fn is_dedicated(self) -> bool {
        self != Self::StandardChat
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GgufMetadata {
    pub name: Option<String>,
    pub architecture: Option<String>,
    pub file_type: Option<u32>,
    pub quantization: Option<String>,
    pub context_length: Option<u32>,
    pub has_chat_template: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detected_translation_protocol: Option<LocalTranslationProtocol>,
    pub split_no: Option<u16>,
    pub split_count: Option<u16>,
    pub is_mmproj: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GgufInspection {
    pub model_path: PathBuf,
    pub mmproj_path: Option<PathBuf>,
    pub display_name: String,
    pub total_bytes: u64,
    pub shard_files: Vec<String>,
    pub metadata: GgufMetadata,
    pub mmproj_metadata: Option<GgufMetadata>,
    pub recommended_ctx_size: u32,
    pub estimated_memory_bytes: u64,
}

pub fn inspect_model_files(
    model_path: &Path,
    mmproj_path: Option<&Path>,
) -> Result<GgufInspection, String> {
    let canonical_model = canonical_gguf_file(model_path, "Model")?;
    let (primary_path, shard_files, model_bytes) = resolve_shards(&canonical_model)?;
    let metadata = read_gguf_metadata(&primary_path)?;
    if metadata.is_mmproj {
        return Err(
            "Selected file is a multimodal projector (mmproj), not a base LLM GGUF model".into(),
        );
    }
    if let Some(split_count) = metadata.split_count
        && split_count > 1
        && shard_files.len() != usize::from(split_count)
    {
        return Err(format!(
            "Split GGUF expects {split_count} shards, but found {}",
            shard_files.len()
        ));
    }

    let (resolved_mmproj, mmproj_metadata, mmproj_bytes) = match mmproj_path {
        Some(path) => {
            let canonical = canonical_gguf_file(path, "Multimodal projector")?;
            let meta = read_gguf_metadata(&canonical)?;
            if !meta.is_mmproj {
                return Err(
                    "Selected multimodal projector file does not appear to be an mmproj GGUF"
                        .into(),
                );
            }
            let bytes = canonical
                .metadata()
                .map_err(|error| format!("Could not read mmproj metadata: {error}"))?
                .len();
            (Some(canonical), Some(meta), bytes)
        }
        None => (None, None, 0),
    };

    let total_bytes = model_bytes.saturating_add(mmproj_bytes);
    let recommended_ctx_size = metadata.context_length.unwrap_or(4096).clamp(512, 4096);
    let estimated_memory_bytes = estimate_memory_bytes(total_bytes, recommended_ctx_size);
    let display_name = metadata
        .name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| fallback_display_name(&primary_path));

    Ok(GgufInspection {
        model_path: primary_path,
        mmproj_path: resolved_mmproj,
        display_name,
        total_bytes,
        shard_files,
        metadata,
        mmproj_metadata,
        recommended_ctx_size,
        estimated_memory_bytes,
    })
}

pub fn verify_model_files_exist(
    model_path: &Path,
    shard_files: &[String],
    mmproj_path: Option<&Path>,
) -> bool {
    if !model_path.is_file() {
        return false;
    }
    if shard_files.len() > 1 {
        let Some(parent) = model_path.parent() else {
            return false;
        };
        if !shard_files.iter().all(|name| parent.join(name).is_file()) {
            return false;
        }
    }
    mmproj_path.is_none_or(|path| path.is_file())
}

pub fn read_gguf_metadata(path: &Path) -> Result<GgufMetadata, String> {
    let file =
        File::open(path).map_err(|error| format!("Could not open {}: {error}", path.display()))?;
    let mut reader = BoundedReader::new(BufReader::new(file), MAX_HEADER_BYTES);

    let magic = reader.read_exact_array::<4>()?;
    if magic != GGUF_MAGIC {
        return Err("File is not a valid GGUF model".into());
    }
    let version = reader.read_u32()?;
    if version != 2 && version != 3 {
        return Err(format!("Unsupported GGUF version: {version}"));
    }
    let _tensor_count = reader.read_u64()?;
    let kv_count = reader.read_u64()?;
    if kv_count > MAX_KV_COUNT {
        return Err(format!(
            "GGUF metadata entry count exceeds limit: {kv_count}"
        ));
    }

    let mut name = None;
    let mut architecture = None;
    let mut file_type = None;
    let mut chat_template: Option<String> = None;
    let mut has_chat_template = false;
    let mut split_no = None;
    let mut split_count = None;
    let mut has_clip_key = false;
    let mut context_entries: Vec<(String, u32)> = Vec::new();

    for _ in 0..kv_count {
        let key = reader.read_string()?;
        let value_type = reader.read_u32()?;
        if key.starts_with("clip.") {
            has_clip_key = true;
        }
        match key.as_str() {
            "general.name" => {
                if let GgufValue::String(value) = read_kv_value(&mut reader, value_type, true)? {
                    name = Some(value);
                }
            }
            "general.architecture" => {
                if let GgufValue::String(value) = read_kv_value(&mut reader, value_type, true)? {
                    architecture = Some(value);
                }
            }
            "general.file_type" => {
                if let Some(value) = read_kv_value(&mut reader, value_type, false)?.as_u32() {
                    file_type = Some(value);
                }
            }
            "tokenizer.chat_template" => {
                if let GgufValue::String(value) = read_kv_value(&mut reader, value_type, true)?
                    && !value.trim().is_empty()
                {
                    has_chat_template = true;
                    chat_template = Some(value);
                }
            }
            "split.no" => {
                if let Some(value) = read_kv_value(&mut reader, value_type, false)?.as_u32() {
                    split_no = u16::try_from(value).ok();
                }
            }
            "split.count" => {
                if let Some(value) = read_kv_value(&mut reader, value_type, false)?.as_u32() {
                    split_count = u16::try_from(value).ok();
                }
            }
            other if other.ends_with(".context_length") => {
                if let Some(value) = read_kv_value(&mut reader, value_type, false)?.as_u32() {
                    context_entries.push((other.to_owned(), value));
                }
            }
            _ => {
                skip_kv_value(&mut reader, value_type)?;
            }
        }
    }

    let context_length = architecture
        .as_deref()
        .and_then(|arch| {
            let expected = format!("{arch}.context_length");
            context_entries
                .iter()
                .find(|(key, _)| key == &expected)
                .map(|(_, value)| *value)
        })
        .or_else(|| context_entries.first().map(|(_, value)| *value));

    let filename_mmproj = path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.to_ascii_lowercase().contains("mmproj"));
    let is_mmproj = architecture.as_deref() == Some("clip") || has_clip_key || filename_mmproj;
    let quantization = file_type.and_then(file_type_label).map(str::to_owned);
    let detected_translation_protocol = (!is_mmproj).then(|| {
        detect_translation_protocol(
            architecture.as_deref(),
            name.as_deref(),
            path,
            chat_template.as_deref(),
        )
    });

    Ok(GgufMetadata {
        name,
        architecture,
        file_type,
        quantization,
        context_length,
        has_chat_template,
        detected_translation_protocol,
        split_no,
        split_count,
        is_mmproj,
    })
}

pub fn infer_translation_protocol_from_identity(
    architecture: Option<&str>,
    name: Option<&str>,
    path: &Path,
) -> LocalTranslationProtocol {
    detect_translation_protocol(architecture, name, path, None)
}

fn detect_translation_protocol(
    architecture: Option<&str>,
    name: Option<&str>,
    path: &Path,
    chat_template: Option<&str>,
) -> LocalTranslationProtocol {
    let arch_lower = architecture
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_default();
    let name_lower = name
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_default();
    let file_lower = path
        .file_name()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    if let Some(template) = chat_template {
        let template_lower = template.to_ascii_lowercase();
        if template.contains("<|plamo:tag|>")
            && (template_lower.contains("translation")
                || template_lower.contains("[plamo-translate]"))
        {
            return LocalTranslationProtocol::PlamoPfml3;
        }
        if template.contains("source_lang_code") && template.contains("target_lang_code") {
            return LocalTranslationProtocol::TranslateGemma;
        }
    }

    let identity_contains =
        |needle: &str| name_lower.contains(needle) || file_lower.contains(needle);

    if matches!(arch_lower.as_str(), "plamo3" | "plamo2") && identity_contains("translate") {
        return LocalTranslationProtocol::PlamoPfml3;
    }
    if identity_contains("translategemma") || identity_contains("translate-gemma") {
        return LocalTranslationProtocol::TranslateGemma;
    }
    if identity_contains("index-translate") || identity_contains("indextranslate") {
        return LocalTranslationProtocol::IndexTranslate;
    }
    if identity_contains("hy-mt")
        || identity_contains("hunyuan-mt")
        || identity_contains("hunyuan_mt")
    {
        return LocalTranslationProtocol::HunyuanMt;
    }
    LocalTranslationProtocol::StandardChat
}

pub fn clean_display_path(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(cleaned) = path.to_str().and_then(strip_verbatim_prefix) {
            return PathBuf::from(cleaned);
        }
    }
    path
}

#[cfg_attr(not(windows), allow(dead_code))]
fn strip_verbatim_prefix(raw: &str) -> Option<String> {
    let rest = raw.strip_prefix(r"\\?\")?;
    if let Some(unc) = rest.strip_prefix("UNC\\") {
        return Some(format!(r"\\{unc}"));
    }
    let bytes = rest.as_bytes();
    if bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\' {
        return Some(rest.to_owned());
    }
    None
}

fn canonical_gguf_file(path: &Path, label: &str) -> Result<PathBuf, String> {
    let canonical = clean_display_path(
        std::fs::canonicalize(path)
            .map_err(|error| format!("{label} file {} is unavailable: {error}", path.display()))?,
    );
    if !canonical.is_file() {
        return Err(format!("{label} path {} is not a file", path.display()));
    }
    let is_gguf = canonical
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("gguf"));
    if !is_gguf {
        return Err(format!("{label} file must have a .gguf extension"));
    }
    Ok(canonical)
}

fn resolve_shards(canonical_model: &Path) -> Result<(PathBuf, Vec<String>, u64), String> {
    let Some(file_name) = canonical_model.file_name().and_then(|name| name.to_str()) else {
        return Err("Model path has no valid file name".into());
    };
    if let Some((prefix, _index, count, width)) = parse_split_filename(file_name) {
        let parent = canonical_model
            .parent()
            .ok_or("Split model path has no parent directory")?;
        let mut shard_files = Vec::with_capacity(count as usize);
        let mut total_bytes = 0u64;
        let mut seen = HashSet::new();
        for shard in 1..=count {
            let shard_name = format!("{prefix}-{shard:0width$}-of-{count:0width$}.gguf");
            let shard_path = parent.join(&shard_name);
            let meta = std::fs::metadata(&shard_path).map_err(|_| {
                format!(
                    "Missing split GGUF shard {shard_name} in {}",
                    parent.display()
                )
            })?;
            if !meta.is_file() {
                return Err(format!("Split GGUF shard {shard_name} is not a file"));
            }
            total_bytes = total_bytes.saturating_add(meta.len());
            if seen.insert(shard_name.clone()) {
                shard_files.push(shard_name);
            }
        }
        let primary = parent.join(&shard_files[0]);
        return Ok((primary, shard_files, total_bytes));
    }

    let bytes = canonical_model
        .metadata()
        .map_err(|error| format!("Could not inspect model file size: {error}"))?
        .len();
    Ok((
        canonical_model.to_path_buf(),
        vec![file_name.to_owned()],
        bytes,
    ))
}

fn parse_split_filename(name: &str) -> Option<(&str, u16, u16, usize)> {
    let stem = name
        .strip_suffix(".gguf")
        .or_else(|| name.strip_suffix(".GGUF"))?;
    let (prefix_and_index, count_str) = stem.rsplit_once("-of-")?;
    let (prefix, index_str) = prefix_and_index.rsplit_once('-')?;
    if index_str.len() < 4 || index_str.len() != count_str.len() {
        return None;
    }
    if !index_str.bytes().all(|b| b.is_ascii_digit())
        || !count_str.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let index: u16 = index_str.parse().ok()?;
    let count: u16 = count_str.parse().ok()?;
    if count < 2 || index == 0 || index > count {
        return None;
    }
    Some((prefix, index, count, index_str.len()))
}

fn fallback_display_name(path: &Path) -> String {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Local GGUF Model");
    if let Some(name) = path.file_name().and_then(|s| s.to_str())
        && let Some((prefix, _, _, _)) = parse_split_filename(name)
    {
        return prefix.to_owned();
    }
    stem.to_owned()
}

fn estimate_memory_bytes(total_bytes: u64, ctx_size: u32) -> u64 {
    // Model weights plus an approximate KV cache / scratch buffer allowance.
    let kv_overhead = u64::from(ctx_size).saturating_mul(128 * 1024);
    total_bytes.saturating_add(kv_overhead.max(256 * 1024 * 1024))
}

fn file_type_label(file_type: u32) -> Option<&'static str> {
    Some(match file_type {
        0 => "F32",
        1 => "F16",
        2 => "Q4_0",
        3 => "Q4_1",
        7 => "Q8_0",
        8 => "Q5_0",
        9 => "Q5_1",
        10 => "Q2_K",
        11 => "Q3_K_S",
        12 => "Q3_K_M",
        13 => "Q3_K_L",
        14 => "Q4_K_S",
        15 => "Q4_K_M",
        16 => "Q5_K_S",
        17 => "Q5_K_M",
        18 => "Q6_K",
        19 => "IQ2_XXS",
        20 => "IQ2_XS",
        21 => "Q2_K_S",
        22 => "IQ3_XS",
        23 => "IQ3_XXS",
        24 => "IQ1_S",
        25 => "IQ4_NL",
        26 => "IQ3_S",
        27 => "IQ3_M",
        28 => "IQ2_S",
        29 => "IQ2_M",
        30 => "IQ4_XS",
        31 => "IQ1_M",
        32 => "BF16",
        36 => "TQ1_0",
        37 => "TQ2_0",
        _ => return None,
    })
}

enum GgufValue {
    UInt(u64),
    String(String),
    Other,
}

impl GgufValue {
    fn as_u32(&self) -> Option<u32> {
        match self {
            Self::UInt(value) => u32::try_from(*value).ok(),
            _ => None,
        }
    }
}

struct BoundedReader<R> {
    inner: R,
    remaining: u64,
}

impl<R: Read> BoundedReader<R> {
    fn new(inner: R, limit: u64) -> Self {
        Self {
            inner,
            remaining: limit,
        }
    }

    fn consume(&mut self, bytes: u64) -> Result<(), String> {
        if bytes > self.remaining {
            return Err("GGUF metadata header exceeds maximum permitted size".into());
        }
        self.remaining -= bytes;
        Ok(())
    }

    fn read_exact_array<const N: usize>(&mut self) -> Result<[u8; N], String> {
        self.consume(N as u64)?;
        let mut buf = [0u8; N];
        self.inner
            .read_exact(&mut buf)
            .map_err(|error| format!("Unexpected end of GGUF header: {error}"))?;
        Ok(buf)
    }

    fn skip_bytes(&mut self, count: u64) -> Result<(), String> {
        self.consume(count)?;
        if count <= 64 {
            let mut buf = [0u8; 64];
            return self
                .inner
                .read_exact(&mut buf[..count as usize])
                .map_err(|error| format!("Could not read GGUF metadata value: {error}"));
        }
        std::io::copy(&mut self.inner.by_ref().take(count), &mut std::io::sink())
            .map_err(|error| format!("Could not read GGUF metadata value: {error}"))
            .and_then(|copied| {
                if copied == count {
                    Ok(())
                } else {
                    Err("Unexpected end of GGUF metadata".into())
                }
            })
    }

    fn read_u8(&mut self) -> Result<u8, String> {
        Ok(self.read_exact_array::<1>()?[0])
    }

    fn read_u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_le_bytes(self.read_exact_array::<2>()?))
    }

    fn read_u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.read_exact_array::<4>()?))
    }

    fn read_u64(&mut self) -> Result<u64, String> {
        Ok(u64::from_le_bytes(self.read_exact_array::<8>()?))
    }

    fn read_string(&mut self) -> Result<String, String> {
        let len = self.read_u64()?;
        let len = usize::try_from(len)
            .ok()
            .filter(|&len| len <= MAX_STRING_BYTES)
            .ok_or_else(|| format!("GGUF metadata string length exceeds limit: {len}"))?;
        self.consume(len as u64)?;
        let mut buf = vec![0u8; len];
        self.inner
            .read_exact(&mut buf)
            .map_err(|error| format!("Unexpected end of GGUF string: {error}"))?;
        String::from_utf8(buf).map_err(|_| "GGUF metadata contains invalid UTF-8".into())
    }
}

fn fixed_scalar_size(value_type: u32) -> Option<u64> {
    match value_type {
        0 | 1 | 7 => Some(1),
        2 | 3 => Some(2),
        4..=6 => Some(4),
        10..=12 => Some(8),
        _ => None,
    }
}

fn read_kv_value<R: Read>(
    reader: &mut BoundedReader<R>,
    value_type: u32,
    capture_string: bool,
) -> Result<GgufValue, String> {
    read_kv_value_depth(reader, value_type, capture_string, 0)
}

fn read_kv_value_depth<R: Read>(
    reader: &mut BoundedReader<R>,
    value_type: u32,
    capture_string: bool,
    depth: u8,
) -> Result<GgufValue, String> {
    match value_type {
        0 => Ok(GgufValue::UInt(u64::from(reader.read_u8()?))),
        2 => Ok(GgufValue::UInt(u64::from(reader.read_u16()?))),
        4 => Ok(GgufValue::UInt(u64::from(reader.read_u32()?))),
        10 => Ok(GgufValue::UInt(reader.read_u64()?)),
        8 => {
            if capture_string {
                Ok(GgufValue::String(reader.read_string()?))
            } else {
                let len = reader.read_u64()?;
                if len > MAX_STRING_BYTES as u64 {
                    return Err(format!("GGUF metadata string length exceeds limit: {len}"));
                }
                reader.skip_bytes(len)?;
                Ok(GgufValue::Other)
            }
        }
        9 => {
            if depth >= MAX_ARRAY_DEPTH {
                return Err("GGUF metadata array nesting exceeds limit".into());
            }
            let item_type = reader.read_u32()?;
            let count = reader.read_u64()?;
            let count_usize = usize::try_from(count)
                .ok()
                .filter(|&c| c <= MAX_ARRAY_LEN)
                .ok_or_else(|| format!("GGUF metadata array length exceeds limit: {count}"))?;
            if let Some(elem_size) = fixed_scalar_size(item_type) {
                let total = (count_usize as u64).saturating_mul(elem_size);
                reader.skip_bytes(total)?;
            } else {
                for _ in 0..count_usize {
                    skip_kv_value_depth(reader, item_type, depth + 1)?;
                }
            }
            Ok(GgufValue::Other)
        }
        other => {
            let Some(size) = fixed_scalar_size(other) else {
                return Err(format!("Unsupported GGUF value type: {other}"));
            };
            reader.skip_bytes(size)?;
            Ok(GgufValue::Other)
        }
    }
}

fn skip_kv_value<R: Read>(reader: &mut BoundedReader<R>, value_type: u32) -> Result<(), String> {
    skip_kv_value_depth(reader, value_type, 0)
}

fn skip_kv_value_depth<R: Read>(
    reader: &mut BoundedReader<R>,
    value_type: u32,
    depth: u8,
) -> Result<(), String> {
    read_kv_value_depth(reader, value_type, false, depth).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gguf_string(out: &mut Vec<u8>, value: &str) {
        out.extend_from_slice(&(value.len() as u64).to_le_bytes());
        out.extend_from_slice(value.as_bytes());
    }

    fn gguf_kv_str(out: &mut Vec<u8>, key: &str, value: &str) {
        gguf_string(out, key);
        out.extend_from_slice(&8u32.to_le_bytes());
        gguf_string(out, value);
    }

    fn gguf_kv_u32(out: &mut Vec<u8>, key: &str, value: u32) {
        gguf_string(out, key);
        out.extend_from_slice(&4u32.to_le_bytes());
        out.extend_from_slice(&value.to_le_bytes());
    }

    fn gguf_kv_u16(out: &mut Vec<u8>, key: &str, value: u16) {
        gguf_string(out, key);
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&value.to_le_bytes());
    }

    fn build_gguf(version: u32, entries: &[(&str, TestVal<'_>)]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"GGUF");
        out.extend_from_slice(&version.to_le_bytes());
        out.extend_from_slice(&0u64.to_le_bytes());
        out.extend_from_slice(&(entries.len() as u64).to_le_bytes());
        for (key, value) in entries {
            match value {
                TestVal::Str(v) => gguf_kv_str(&mut out, key, v),
                TestVal::U32(v) => gguf_kv_u32(&mut out, key, *v),
                TestVal::U16(v) => gguf_kv_u16(&mut out, key, *v),
            }
        }
        out
    }

    enum TestVal<'a> {
        Str(&'a str),
        U32(u32),
        U16(u16),
    }

    #[test]
    fn parses_gguf_v2_and_v3_metadata() {
        let dir = tempfile::tempdir().unwrap();
        for version in [2u32, 3u32] {
            let path = dir.path().join(format!("model-v{version}.gguf"));
            let bytes = build_gguf(
                version,
                &[
                    ("general.name", TestVal::Str("Qwen3 4B")),
                    ("general.architecture", TestVal::Str("qwen3")),
                    ("general.file_type", TestVal::U32(15)),
                    ("qwen3.context_length", TestVal::U32(32768)),
                    (
                        "tokenizer.chat_template",
                        TestVal::Str("{% for m in messages %}"),
                    ),
                ],
            );
            std::fs::write(&path, bytes).unwrap();
            let inspected = inspect_model_files(&path, None).unwrap();
            assert_eq!(inspected.display_name, "Qwen3 4B");
            assert_eq!(inspected.metadata.architecture.as_deref(), Some("qwen3"));
            assert_eq!(inspected.metadata.quantization.as_deref(), Some("Q4_K_M"));
            assert_eq!(inspected.metadata.context_length, Some(32768));
            assert!(inspected.metadata.has_chat_template);
            assert_eq!(inspected.recommended_ctx_size, 4096);
        }
    }

    #[test]
    fn resolves_split_shards_and_rejects_missing_shard() {
        let dir = tempfile::tempdir().unwrap();
        let shard1 = dir.path().join("qwen-00001-of-00002.gguf");
        let shard2 = dir.path().join("qwen-00002-of-00002.gguf");
        let bytes = build_gguf(
            3,
            &[
                ("general.name", TestVal::Str("Split Model")),
                ("general.architecture", TestVal::Str("llama")),
                ("split.no", TestVal::U16(0)),
                ("split.count", TestVal::U16(2)),
            ],
        );
        std::fs::write(&shard1, &bytes).unwrap();
        let err = inspect_model_files(&shard1, None).unwrap_err();
        assert!(err.contains("Missing split GGUF shard"));

        std::fs::write(&shard2, b"GGUF").unwrap();
        let inspected = inspect_model_files(&shard2, None).unwrap();
        assert_eq!(
            inspected.model_path,
            clean_display_path(std::fs::canonicalize(&shard1).unwrap())
        );
        assert_eq!(
            inspected.shard_files,
            vec!["qwen-00001-of-00002.gguf", "qwen-00002-of-00002.gguf"]
        );
        assert_eq!(inspected.total_bytes, (bytes.len() + 4) as u64);
    }

    #[test]
    fn detects_mmproj_and_prevents_swapping_with_base_model() {
        let dir = tempfile::tempdir().unwrap();
        let model = dir.path().join("vl.gguf");
        let mmproj = dir.path().join("mmproj-F16.gguf");
        std::fs::write(
            &model,
            build_gguf(3, &[("general.architecture", TestVal::Str("qwen25vl"))]),
        )
        .unwrap();
        std::fs::write(
            &mmproj,
            build_gguf(3, &[("general.architecture", TestVal::Str("clip"))]),
        )
        .unwrap();

        let err = inspect_model_files(&mmproj, None).unwrap_err();
        assert!(err.contains("mmproj"));

        let err = inspect_model_files(&model, Some(&model)).unwrap_err();
        assert!(err.contains("mmproj"));

        let inspected = inspect_model_files(&model, Some(&mmproj)).unwrap();
        assert!(inspected.mmproj_path.is_some());
        assert!(inspected.mmproj_metadata.as_ref().unwrap().is_mmproj);
    }

    #[test]
    fn rejects_non_gguf_and_oversized_string_lengths() {
        let dir = tempfile::tempdir().unwrap();
        let bad = dir.path().join("bad.gguf");
        std::fs::write(&bad, b"NOT_GGUF").unwrap();
        assert!(inspect_model_files(&bad, None).is_err());

        let mut evil = Vec::new();
        evil.extend_from_slice(b"GGUF");
        evil.extend_from_slice(&3u32.to_le_bytes());
        evil.extend_from_slice(&0u64.to_le_bytes());
        evil.extend_from_slice(&1u64.to_le_bytes());
        evil.extend_from_slice(&(u64::MAX).to_le_bytes());
        std::fs::write(&bad, evil).unwrap();
        let err = inspect_model_files(&bad, None).unwrap_err();
        assert!(err.contains("exceeds limit"));
    }

    #[test]
    fn skips_large_tokenizer_arrays_above_65k() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("large-vocab.gguf");
        let count = 110_000usize;
        let mut out = Vec::new();
        out.extend_from_slice(b"GGUF");
        out.extend_from_slice(&3u32.to_le_bytes());
        out.extend_from_slice(&0u64.to_le_bytes());
        out.extend_from_slice(&5u64.to_le_bytes());

        // Large scalar array (u32 token types)
        gguf_string(&mut out, "tokenizer.ggml.token_type");
        out.extend_from_slice(&9u32.to_le_bytes());
        out.extend_from_slice(&4u32.to_le_bytes());
        out.extend_from_slice(&(count as u64).to_le_bytes());
        out.resize(out.len() + count * 4, 1);

        // Large string array (vocabulary tokens)
        gguf_string(&mut out, "tokenizer.ggml.tokens");
        out.extend_from_slice(&9u32.to_le_bytes());
        out.extend_from_slice(&8u32.to_le_bytes());
        out.extend_from_slice(&(count as u64).to_le_bytes());
        for _ in 0..count {
            gguf_string(&mut out, "tok");
        }

        gguf_kv_str(&mut out, "general.name", "Qwen3 Large Vocab");
        gguf_kv_str(&mut out, "general.architecture", "qwen3");
        gguf_kv_u32(&mut out, "qwen3.context_length", 32768);
        std::fs::write(&path, out).unwrap();

        let inspected = inspect_model_files(&path, None).unwrap();
        assert_eq!(inspected.display_name, "Qwen3 Large Vocab");
        assert_eq!(inspected.metadata.context_length, Some(32768));

        // Arrays beyond MAX_ARRAY_LEN must still be rejected.
        let oversized_path = dir.path().join("oversized-array.gguf");
        let mut oversized = Vec::new();
        oversized.extend_from_slice(b"GGUF");
        oversized.extend_from_slice(&3u32.to_le_bytes());
        oversized.extend_from_slice(&0u64.to_le_bytes());
        oversized.extend_from_slice(&1u64.to_le_bytes());
        gguf_string(&mut oversized, "tokenizer.ggml.tokens");
        oversized.extend_from_slice(&9u32.to_le_bytes());
        oversized.extend_from_slice(&8u32.to_le_bytes());
        oversized.extend_from_slice(&((MAX_ARRAY_LEN as u64) + 1).to_le_bytes());
        std::fs::write(&oversized_path, oversized).unwrap();

        let err = inspect_model_files(&oversized_path, None).unwrap_err();
        assert!(err.contains("exceeds limit"));
    }

    #[test]
    fn strips_windows_verbatim_prefixes() {
        assert_eq!(
            strip_verbatim_prefix(r"\\?\F:\Models\Qwen3\model.gguf").as_deref(),
            Some(r"F:\Models\Qwen3\model.gguf")
        );
        assert_eq!(
            strip_verbatim_prefix(r"\\?\UNC\nas\models\model.gguf").as_deref(),
            Some(r"\\nas\models\model.gguf")
        );
        assert_eq!(strip_verbatim_prefix(r"F:\Models\model.gguf"), None);
    }

    #[test]
    fn detects_dedicated_translation_protocols_without_false_positives() {
        let dir = tempfile::tempdir().unwrap();
        let cases = [
            (
                "plamo-3-translate-2b-Q4_K_M.gguf",
                "plamo3",
                "PLaMo 3 Translate 2B",
                Some("<|plamo:tag|>dataset<|plamo:msg|>translation"),
                LocalTranslationProtocol::PlamoPfml3,
            ),
            (
                "custom-name.gguf",
                "plamo3",
                "PLaMo 3 2B Translate",
                None,
                LocalTranslationProtocol::PlamoPfml3,
            ),
            (
                "plamo-3-nict-8b-Q4_K_M.gguf",
                "plamo3",
                "PLaMo 3 NICT 8B",
                Some("{% for m in messages %}{{ m.content }}{% endfor %}"),
                LocalTranslationProtocol::StandardChat,
            ),
            (
                "my-model.gguf",
                "gemma3",
                "Custom Model",
                Some("{% set s = item.source_lang_code %}{% set t = item.target_lang_code %}"),
                LocalTranslationProtocol::TranslateGemma,
            ),
            (
                "translategemma-4b-it-Q4_K_M.gguf",
                "gemma3",
                "Gemma",
                None,
                LocalTranslationProtocol::TranslateGemma,
            ),
            (
                "gemma-3-4b-it-Q4_K_M.gguf",
                "gemma3",
                "Gemma 3 4B IT",
                Some("{% for m in messages %}{{ m.content }}{% endfor %}"),
                LocalTranslationProtocol::StandardChat,
            ),
            (
                "Index-Translate-2B-Q4_K_M.gguf",
                "qwen3",
                "Index Translate 2B",
                Some("{% for m in messages %}{{ m.content }}{% endfor %}"),
                LocalTranslationProtocol::IndexTranslate,
            ),
            (
                "HY-MT1.5-1.8B-Q4_K_M.gguf",
                "hunyuan",
                "HY-MT 1.5 1.8B",
                Some("{% for m in messages %}{{ m.content }}{% endfor %}"),
                LocalTranslationProtocol::HunyuanMt,
            ),
            (
                "qwen3-4b-instruct.gguf",
                "qwen3",
                "Qwen3 4B Instruct",
                Some("{% for m in messages %}{{ m.content }}{% endfor %}"),
                LocalTranslationProtocol::StandardChat,
            ),
        ];

        for (filename, arch, name, template, expected) in cases {
            let path = dir.path().join(filename);
            let mut entries = vec![
                ("general.architecture", TestVal::Str(arch)),
                ("general.name", TestVal::Str(name)),
            ];
            if let Some(tpl) = template {
                entries.push(("tokenizer.chat_template", TestVal::Str(tpl)));
            }
            std::fs::write(&path, build_gguf(3, &entries)).unwrap();
            let inspected = inspect_model_files(&path, None).unwrap();
            assert_eq!(
                inspected.metadata.detected_translation_protocol,
                Some(expected),
                "unexpected protocol for {filename}"
            );
        }
    }
}
