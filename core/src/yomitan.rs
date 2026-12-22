//! Parser for Yomitan dictionary packages (`zip` + `term_bank_*.json`).
//! Handles archive validation, metadata parsing, and glossary text extraction.

use std::cell::Cell;
use std::io::{Cursor, Read};
use std::rc::Rc;

use serde::Deserialize as _;
use serde::de::{
    DeserializeSeed, Error as DeError, IgnoredAny, MapAccess, SeqAccess, Visitor,
    value::{MapAccessDeserializer, SeqAccessDeserializer},
};
use serde_json::Value;
use zip::ZipArchive;

use std::sync::Mutex;

use crate::db::{Database, DictionaryArchiveImporter};
pub use crate::db::{DictionaryMetadata, DictionaryRecord};
use crate::error::{AppError, AppResult};
use crate::models::DictionarySource;

pub const MAX_ARCHIVE_BYTES: usize = 128 * 1024 * 1024;
const MAX_UNCOMPRESSED_BYTES: u64 = 512 * 1024 * 1024;
const MAX_JSON_FILE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_INDEX_BYTES: u64 = 1024 * 1024;
const MAX_FILES: usize = 4096;
const MAX_COMPRESSION_RATIO: u64 = 100;
const MAX_ENTRIES: u64 = 1_000_000;
const MAX_TOTAL_TEXT_CHARS: u64 = 64_000_000;
const MAX_TERM_CHARS: usize = 512;
const MAX_READING_CHARS: usize = 512;
const MAX_DEFINITION_CHARS: usize = 32_000;
const MAX_METADATA_CHARS: usize = 200;
const MAX_LANGUAGE_CHARS: usize = 32;

pub struct YomitanImporter<'a> {
    archive: &'a [u8],
    prefix: String,
    term_files: Vec<(String, u64)>,
    pub metadata: DictionaryMetadata,
}

impl DictionaryArchiveImporter for YomitanImporter<'_> {
    fn metadata(&self) -> &DictionaryMetadata {
        &self.metadata
    }

    fn for_each_entry_with_progress(
        &self,
        process: impl FnMut(DictionaryRecord) -> AppResult<()>,
        report_progress: impl FnMut(f64),
    ) -> AppResult<u64> {
        YomitanImporter::for_each_entry_with_progress(self, process, report_progress)
    }
}

pub fn import_yomitan_with_progress(
    db: &Mutex<Database>,
    archive: &[u8],
    report_progress: impl FnMut(f64),
    should_cancel: impl Fn() -> bool,
) -> AppResult<DictionarySource> {
    if should_cancel() {
        return Err(AppError::Conflict("Dictionary import was cancelled".into()));
    }
    let importer = YomitanImporter::new(archive).map_err(AppError::validation)?;
    Database::import_dictionary_with_progress(db, &importer, report_progress, should_cancel)
}

fn base_name(name: &str) -> &str {
    name.rsplit('/').next().unwrap_or(name)
}

impl<'a> YomitanImporter<'a> {
    pub fn new(archive: &'a [u8]) -> Result<Self, String> {
        if archive.is_empty() {
            return Err("Dictionary file is empty".into());
        }
        if archive.len() > MAX_ARCHIVE_BYTES {
            return Err("Dictionary archive exceeds the 128 MiB limit".into());
        }
        let mut importer = Self {
            archive,
            prefix: String::new(),
            term_files: Vec::new(),
            metadata: DictionaryMetadata {
                title: String::new(),
                revision: String::new(),
                source_language: String::new(),
                target_language: None,
            },
        };
        importer.inspect()?;
        Ok(importer)
    }

    fn zip_archive(bytes: &[u8]) -> Result<ZipArchive<Cursor<&[u8]>>, String> {
        ZipArchive::new(Cursor::new(bytes))
            .map_err(|_| "Dictionary file is not a valid ZIP archive".to_string())
    }

    /// Scans the archive to locate `index.json` and `term_bank_*.json`, then parses metadata.
    fn inspect(&mut self) -> Result<(), String> {
        let mut zip = Self::zip_archive(self.archive)?;
        if zip.len() > MAX_FILES {
            return Err(format!(
                "Dictionary file count exceeds the limit of {MAX_FILES}"
            ));
        }
        let mut files: Vec<(String, u64)> = Vec::new();
        for i in 0..zip.len() {
            let entry = zip.by_index_data(i).map_err(|e| e.to_string())?;
            if entry.is_dir() {
                continue;
            }
            let name = entry
                .name()
                .map_err(|e| format!("Invalid ZIP entry name: {e}"))?
                .into_owned();
            files.push((name, entry.size()));
        }
        let uncompressed = files.iter().try_fold(0u64, |total, (_, size)| {
            total
                .checked_add(*size)
                .ok_or("Dictionary extracted size overflow")
        })?;
        if uncompressed > MAX_UNCOMPRESSED_BYTES {
            return Err("Extracted dictionary exceeds the 512 MiB limit".into());
        }
        if uncompressed > (self.archive.len() as u64).saturating_mul(MAX_COMPRESSION_RATIO) {
            return Err("Dictionary compression ratio is suspicious; import was rejected".into());
        }

        let mut indexes: Vec<&str> = Vec::new();
        for (name, _) in &files {
            if base_name(name) == "index.json" {
                indexes.push(name.as_str());
            }
        }
        if indexes.is_empty() {
            return Err("Invalid Yomitan dictionary: index.json is missing".into());
        }
        // Pick the shallowest `index.json` path.
        let index_name = indexes
            .into_iter()
            .min_by_key(|name| (name.matches('/').count(), name.len()))
            .unwrap()
            .to_string();
        let prefix = match index_name.rfind('/') {
            Some(pos) => index_name[..=pos].to_string(),
            None => String::new(),
        };
        let index_size = files
            .iter()
            .find(|(name, _)| name == &index_name)
            .map(|(_, size)| *size)
            .unwrap_or(0);
        if index_size > MAX_INDEX_BYTES {
            return Err("index.json exceeds the 1 MiB limit".into());
        }

        let mut banks: Vec<(u64, String, u64)> = Vec::new();
        for (name, size) in &files {
            let Some(relative) = name.strip_prefix(&prefix) else {
                continue;
            };
            if let Some(number) = relative
                .strip_prefix("term_bank_")
                .and_then(|rest| rest.strip_suffix(".json"))
                .filter(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
            {
                if *size > MAX_JSON_FILE_BYTES {
                    return Err(format!("Term bank file is too large: {relative}"));
                }
                banks.push((number.parse().unwrap_or(0), name.clone(), *size));
            }
        }
        if banks.is_empty() {
            return Err("Invalid Yomitan dictionary: term_bank_*.json is missing".into());
        }
        banks.sort_by_key(|(number, _, _)| *number);
        self.term_files = banks
            .into_iter()
            .map(|(_, name, size)| (name, size))
            .collect();
        self.prefix = prefix;

        let index = read_json(&mut zip, &index_name, MAX_INDEX_BYTES)?;
        self.metadata = parse_metadata(&index)?;
        Ok(())
    }

    /// Processes entries one by one, keeping only the current term bank in memory.
    #[cfg(test)]
    pub fn for_each_entry(
        &self,
        process: impl FnMut(DictionaryRecord) -> AppResult<()>,
    ) -> AppResult<u64> {
        self.for_each_entry_with_progress(process, |_| {})
    }

    pub fn for_each_entry_with_progress(
        &self,
        mut process: impl FnMut(DictionaryRecord) -> AppResult<()>,
        mut report_progress: impl FnMut(f64),
    ) -> AppResult<u64> {
        let mut zip = Self::zip_archive(self.archive).map_err(AppError::validation)?;
        let mut count = 0u64;
        let mut total_text_chars = 0u64;
        let total_file_bytes = self
            .term_files
            .iter()
            .map(|(_, size)| *size)
            .sum::<u64>()
            .max(1);
        let mut completed_file_bytes = 0u64;
        report_progress(0.0);
        for (name, file_bytes) in &self.term_files {
            stream_term_bank(
                &mut zip,
                name,
                *file_bytes,
                completed_file_bytes,
                total_file_bytes,
                &self.metadata.source_language,
                &mut count,
                &mut total_text_chars,
                &mut process,
                &mut report_progress,
            )?;
            completed_file_bytes = completed_file_bytes.saturating_add(*file_bytes);
            report_progress(completed_file_bytes as f64 / total_file_bytes as f64);
        }
        report_progress(1.0);
        Ok(count)
    }
}

fn parse_metadata(index: &Value) -> Result<DictionaryMetadata, String> {
    let Value::Object(map) = index else {
        return Err("index.json content is invalid".into());
    };
    let title = map
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let revision = map
        .get("revision")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let format_version = map
        .get("format")
        .or_else(|| map.get("version"))
        .and_then(Value::as_i64)
        .ok_or_else(|| "Dictionary format version in index.json is invalid".to_string())?;
    if title.is_empty()
        || revision.is_empty()
        || title.chars().count() > MAX_METADATA_CHARS
        || revision.chars().count() > MAX_METADATA_CHARS
        || !(1..=3).contains(&format_version)
    {
        return Err("Only Yomitan dictionaries with a title, revision, and format version 1 to 3 are supported".into());
    }
    let source_language = map
        .get("sourceLanguage")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("ja")
        .to_string();
    let target_language = map
        .get("targetLanguage")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    if source_language.chars().count() > MAX_LANGUAGE_CHARS
        || target_language
            .as_deref()
            .is_some_and(|language| language.chars().count() > MAX_LANGUAGE_CHARS)
    {
        return Err("Dictionary language identifier is too long".into());
    }
    Ok(DictionaryMetadata {
        title,
        revision,
        source_language,
        target_language,
    })
}

fn read_json(
    zip: &mut ZipArchive<Cursor<&[u8]>>,
    name: &str,
    max_bytes: u64,
) -> Result<Value, String> {
    let entry = zip
        .by_name(name)
        .map_err(|_| format!("Failed to read {name}"))?;
    if entry.size() > max_bytes {
        return Err(format!("{name} exceeds the size limit"));
    }
    let mut bytes = Vec::new();
    entry
        .take(max_bytes + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| format!("Failed to read {name}"))?;
    if bytes.len() as u64 > max_bytes {
        return Err(format!("{name} exceeds the size limit"));
    }
    // Strip a leading UTF-8 BOM if present.
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        bytes.drain(..3);
    }
    serde_json::from_slice(&bytes).map_err(|_| format!("Failed to read {name}"))
}

struct LimitedJsonReader<'a, R> {
    inner: R,
    bytes_read: Rc<Cell<u64>>,
    max_bytes: u64,
    bom_checked: bool,
    pending: [u8; 3],
    pending_pos: usize,
    pending_len: usize,
    name: &'a str,
}

impl<'a, R: Read> LimitedJsonReader<'a, R> {
    fn new(inner: R, bytes_read: Rc<Cell<u64>>, max_bytes: u64, name: &'a str) -> Self {
        Self {
            inner,
            bytes_read,
            max_bytes,
            bom_checked: false,
            pending: [0; 3],
            pending_pos: 0,
            pending_len: 0,
            name,
        }
    }
}

impl<R: Read> Read for LimitedJsonReader<'_, R> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if !self.bom_checked {
            self.bom_checked = true;
            while self.pending_len < 3 {
                let n = self.inner.read(&mut self.pending[self.pending_len..])?;
                if n == 0 {
                    break;
                }
                self.pending_len += n;
            }
            let total = self.bytes_read.get() + self.pending_len as u64;
            self.bytes_read.set(total);
            if total > self.max_bytes {
                return Err(std::io::Error::other(format!(
                    "{} exceeds the size limit",
                    self.name
                )));
            }
            if self.pending_len == 3 && self.pending == [0xEF, 0xBB, 0xBF] {
                self.pending_len = 0;
            }
        }
        if self.pending_pos < self.pending_len {
            let n = out.len().min(self.pending_len - self.pending_pos);
            out[..n].copy_from_slice(&self.pending[self.pending_pos..self.pending_pos + n]);
            self.pending_pos += n;
            return Ok(n);
        }
        let n = self.inner.read(out)?;
        let total = self.bytes_read.get() + n as u64;
        self.bytes_read.set(total);
        if total > self.max_bytes {
            return Err(std::io::Error::other(format!(
                "{} exceeds the size limit",
                self.name
            )));
        }
        Ok(n)
    }
}

#[allow(clippy::too_many_arguments)]
fn stream_term_bank(
    zip: &mut ZipArchive<Cursor<&[u8]>>,
    name: &str,
    file_bytes: u64,
    completed_file_bytes: u64,
    total_file_bytes: u64,
    source_language: &str,
    count: &mut u64,
    total_text_chars: &mut u64,
    process: &mut impl FnMut(DictionaryRecord) -> AppResult<()>,
    report_progress: &mut impl FnMut(f64),
) -> AppResult<()> {
    let entry = zip
        .by_name(name)
        .map_err(|_| AppError::validation(format!("Failed to read {name}")))?;
    if entry.size() > MAX_JSON_FILE_BYTES {
        return Err(AppError::validation(format!(
            "{name} exceeds the size limit"
        )));
    }
    let bytes_read = Rc::new(Cell::new(0u64));
    let reader = std::io::BufReader::with_capacity(
        64 * 1024,
        LimitedJsonReader::new(
            entry.take(MAX_JSON_FILE_BYTES + 1),
            Rc::clone(&bytes_read),
            MAX_JSON_FILE_BYTES,
            name,
        ),
    );
    let mut app_error: Option<AppError> = None;
    let mut deserializer = serde_json::Deserializer::from_reader(reader);
    let seed = TermBankSeed {
        name,
        file_bytes,
        completed_file_bytes,
        total_file_bytes,
        source_language,
        bytes_read: Rc::clone(&bytes_read),
        count,
        total_text_chars,
        process,
        report_progress,
        app_error: &mut app_error,
    };
    let result = seed.deserialize(&mut deserializer);
    if let Some(error) = app_error {
        return Err(error);
    }
    if bytes_read.get() > MAX_JSON_FILE_BYTES {
        return Err(AppError::validation(format!(
            "{name} exceeds the size limit"
        )));
    }
    result
        .and_then(|()| {
            deserializer
                .end()
                .map_err(|e| DeError::custom(e.to_string()))
        })
        .map_err(|_| AppError::validation(format!("Failed to read {name}")))
}

struct TermBankSeed<'a, P, R> {
    name: &'a str,
    file_bytes: u64,
    completed_file_bytes: u64,
    total_file_bytes: u64,
    source_language: &'a str,
    bytes_read: Rc<Cell<u64>>,
    count: &'a mut u64,
    total_text_chars: &'a mut u64,
    process: &'a mut P,
    report_progress: &'a mut R,
    app_error: &'a mut Option<AppError>,
}

impl<'de, P, R> DeserializeSeed<'de> for TermBankSeed<'_, P, R>
where
    P: FnMut(DictionaryRecord) -> AppResult<()>,
    R: FnMut(f64),
{
    type Value = ();

    fn deserialize<D: serde::Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_seq(self)
    }
}

impl<'de, P, R> Visitor<'de> for TermBankSeed<'_, P, R>
where
    P: FnMut(DictionaryRecord) -> AppResult<()>,
    R: FnMut(f64),
{
    type Value = ();

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a term array")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        let mut index = 0usize;
        while let Some(entry) = seq.next_element_seed(TermEntrySeed)? {
            if index.is_multiple_of(256) {
                let bank_progress = self.bytes_read.get().min(self.file_bytes) as f64;
                (self.report_progress)(
                    (self.completed_file_bytes as f64 + bank_progress)
                        / self.total_file_bytes as f64,
                );
            }
            let ParsedTermEntry::Valid {
                term,
                reading,
                score,
                definition,
            } = entry
            else {
                *self.app_error = Some(AppError::validation(format!(
                    "Term {} in {} has an invalid format",
                    index + 1,
                    self.name
                )));
                return Err(A::Error::custom("app_error"));
            };
            index += 1;
            let Some(mut definition) = definition else {
                continue;
            };
            if term.is_empty() {
                continue;
            }
            let term_chars = term.chars().count();
            let reading_chars = reading.chars().count();
            if term_chars > MAX_TERM_CHARS || reading_chars > MAX_READING_CHARS {
                *self.app_error = Some(AppError::validation(format!(
                    "Term {index} in {} contains text that is too long",
                    self.name
                )));
                return Err(A::Error::custom("app_error"));
            }
            if definition.is_empty() {
                continue;
            }
            if *self.count >= MAX_ENTRIES {
                *self.app_error = Some(AppError::validation(format!(
                    "Dictionary entry count exceeds the limit of {MAX_ENTRIES}"
                )));
                return Err(A::Error::custom("app_error"));
            }
            let definition_chars = truncate_chars(&mut definition, MAX_DEFINITION_CHARS);
            let entry_chars = term_chars as u64 + reading_chars as u64 + definition_chars as u64;
            match self.total_text_chars.checked_add(entry_chars) {
                Some(next) if next <= MAX_TOTAL_TEXT_CHARS => *self.total_text_chars = next,
                Some(_) => {
                    *self.app_error = Some(AppError::validation(
                        "Total dictionary text exceeds the limit",
                    ));
                    return Err(A::Error::custom("app_error"));
                }
                None => {
                    *self.app_error = Some(AppError::validation("Dictionary text size overflow"));
                    return Err(A::Error::custom("app_error"));
                }
            }
            if let Err(err) = (self.process)(DictionaryRecord {
                term,
                reading,
                language: self.source_language.to_owned(),
                definition,
                score,
            }) {
                *self.app_error = Some(err);
                return Err(A::Error::custom("app_error"));
            }
            *self.count += 1;
        }
        Ok(())
    }
}

enum ParsedTermEntry {
    InvalidFormat,
    Valid {
        term: String,
        reading: String,
        score: f64,
        definition: Option<String>,
    },
}

struct TermEntrySeed;

impl<'de> DeserializeSeed<'de> for TermEntrySeed {
    type Value = ParsedTermEntry;

    fn deserialize<D: serde::Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<ParsedTermEntry, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for TermEntrySeed {
    type Value = ParsedTermEntry;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a term entry array")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<ParsedTermEntry, A::Error> {
        let Some(term) = seq.next_element_seed(TermTextSeed)? else {
            return Ok(ParsedTermEntry::InvalidFormat);
        };
        let Some(reading) = seq.next_element_seed(TermTextSeed)? else {
            return Ok(ParsedTermEntry::InvalidFormat);
        };
        if seq.next_element::<IgnoredAny>()?.is_none() {
            return Ok(ParsedTermEntry::InvalidFormat);
        }
        if seq.next_element::<IgnoredAny>()?.is_none() {
            return Ok(ParsedTermEntry::InvalidFormat);
        }
        let Some(score) = seq.next_element_seed(ScoreSeed)? else {
            return Ok(ParsedTermEntry::InvalidFormat);
        };
        let Some(definition) = seq.next_element_seed(GlossaryFieldSeed)? else {
            return Ok(ParsedTermEntry::InvalidFormat);
        };
        while seq.next_element::<IgnoredAny>()?.is_some() {}
        Ok(ParsedTermEntry::Valid {
            term,
            reading,
            score,
            definition,
        })
    }

    fn visit_bool<E: DeError>(self, _: bool) -> Result<ParsedTermEntry, E> {
        Ok(ParsedTermEntry::InvalidFormat)
    }
    fn visit_i64<E: DeError>(self, _: i64) -> Result<ParsedTermEntry, E> {
        Ok(ParsedTermEntry::InvalidFormat)
    }
    fn visit_u64<E: DeError>(self, _: u64) -> Result<ParsedTermEntry, E> {
        Ok(ParsedTermEntry::InvalidFormat)
    }
    fn visit_f64<E: DeError>(self, _: f64) -> Result<ParsedTermEntry, E> {
        Ok(ParsedTermEntry::InvalidFormat)
    }
    fn visit_str<E: DeError>(self, _: &str) -> Result<ParsedTermEntry, E> {
        Ok(ParsedTermEntry::InvalidFormat)
    }
    fn visit_unit<E: DeError>(self) -> Result<ParsedTermEntry, E> {
        Ok(ParsedTermEntry::InvalidFormat)
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<ParsedTermEntry, A::Error> {
        while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
        Ok(ParsedTermEntry::InvalidFormat)
    }
}

struct TermTextSeed;

impl<'de> DeserializeSeed<'de> for TermTextSeed {
    type Value = String;

    fn deserialize<D: serde::Deserializer<'de>>(self, deserializer: D) -> Result<String, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for TermTextSeed {
    type Value = String;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a string or primitive term value")
    }

    fn visit_str<E: DeError>(self, value: &str) -> Result<String, E> {
        Ok(value.trim().to_owned())
    }

    fn visit_string<E: DeError>(self, mut value: String) -> Result<String, E> {
        let trimmed = value.trim();
        if trimmed.len() == value.len() {
            Ok(value)
        } else {
            let owned = trimmed.to_owned();
            value.clear();
            Ok(owned)
        }
    }

    fn visit_bool<E: DeError>(self, value: bool) -> Result<String, E> {
        Ok(if value { "true".into() } else { "false".into() })
    }

    fn visit_i64<E: DeError>(self, value: i64) -> Result<String, E> {
        Ok(value.to_string())
    }

    fn visit_u64<E: DeError>(self, value: u64) -> Result<String, E> {
        Ok(value.to_string())
    }

    fn visit_f64<E: DeError>(self, value: f64) -> Result<String, E> {
        Ok(value.to_string())
    }

    fn visit_unit<E: DeError>(self) -> Result<String, E> {
        Ok("null".into())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<String, A::Error> {
        let val = Value::deserialize(SeqAccessDeserializer::new(seq))?;
        Ok(val.to_string().trim().to_owned())
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<String, A::Error> {
        let val = Value::deserialize(MapAccessDeserializer::new(map))?;
        Ok(val.to_string().trim().to_owned())
    }
}

struct ScoreSeed;

impl<'de> DeserializeSeed<'de> for ScoreSeed {
    type Value = f64;

    fn deserialize<D: serde::Deserializer<'de>>(self, deserializer: D) -> Result<f64, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for ScoreSeed {
    type Value = f64;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a numeric score")
    }

    fn visit_f64<E: DeError>(self, value: f64) -> Result<f64, E> {
        Ok(value)
    }
    fn visit_i64<E: DeError>(self, value: i64) -> Result<f64, E> {
        Ok(value as f64)
    }
    fn visit_u64<E: DeError>(self, value: u64) -> Result<f64, E> {
        Ok(value as f64)
    }
    fn visit_bool<E: DeError>(self, _: bool) -> Result<f64, E> {
        Ok(0.0)
    }
    fn visit_str<E: DeError>(self, _: &str) -> Result<f64, E> {
        Ok(0.0)
    }
    fn visit_unit<E: DeError>(self) -> Result<f64, E> {
        Ok(0.0)
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<f64, A::Error> {
        while seq.next_element::<IgnoredAny>()?.is_some() {}
        Ok(0.0)
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<f64, A::Error> {
        while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
        Ok(0.0)
    }
}

struct GlossaryFieldSeed;

impl<'de> DeserializeSeed<'de> for GlossaryFieldSeed {
    type Value = Option<String>;

    fn deserialize<D: serde::Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<Option<String>, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for GlossaryFieldSeed {
    type Value = Option<String>;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a glossary array")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Option<String>, A::Error> {
        let mut output = String::new();
        while let Some(()) = seq.next_element_seed(GlossaryItemSeed(&mut output))? {}
        normalize_glossary_whitespace(&mut output);
        Ok(Some(output))
    }

    fn visit_bool<E: DeError>(self, _: bool) -> Result<Option<String>, E> {
        Ok(None)
    }
    fn visit_i64<E: DeError>(self, _: i64) -> Result<Option<String>, E> {
        Ok(None)
    }
    fn visit_u64<E: DeError>(self, _: u64) -> Result<Option<String>, E> {
        Ok(None)
    }
    fn visit_f64<E: DeError>(self, _: f64) -> Result<Option<String>, E> {
        Ok(None)
    }
    fn visit_str<E: DeError>(self, _: &str) -> Result<Option<String>, E> {
        Ok(None)
    }
    fn visit_unit<E: DeError>(self) -> Result<Option<String>, E> {
        Ok(None)
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Option<String>, A::Error> {
        while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
        Ok(None)
    }
}

struct GlossaryItemSeed<'a>(&'a mut String);

impl<'de> DeserializeSeed<'de> for GlossaryItemSeed<'_> {
    type Value = ();

    fn deserialize<D: serde::Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        let before_separator = self.0.len();
        if !self.0.is_empty() {
            self.0.push('\n');
        }
        let before_content = self.0.len();
        StructuredContentSeed(self.0).deserialize(deserializer)?;
        if self.0[before_content..].trim().is_empty() {
            self.0.truncate(before_separator);
        }
        Ok(())
    }
}

struct OptStrSeed;

impl<'de> DeserializeSeed<'de> for OptStrSeed {
    type Value = Option<String>;

    fn deserialize<D: serde::Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<Option<String>, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for OptStrSeed {
    type Value = Option<String>;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("an optional string")
    }

    fn visit_str<E: DeError>(self, value: &str) -> Result<Option<String>, E> {
        Ok(Some(value.to_owned()))
    }
    fn visit_string<E: DeError>(self, value: String) -> Result<Option<String>, E> {
        Ok(Some(value))
    }
    fn visit_bool<E: DeError>(self, _: bool) -> Result<Option<String>, E> {
        Ok(None)
    }
    fn visit_i64<E: DeError>(self, _: i64) -> Result<Option<String>, E> {
        Ok(None)
    }
    fn visit_u64<E: DeError>(self, _: u64) -> Result<Option<String>, E> {
        Ok(None)
    }
    fn visit_f64<E: DeError>(self, _: f64) -> Result<Option<String>, E> {
        Ok(None)
    }
    fn visit_unit<E: DeError>(self) -> Result<Option<String>, E> {
        Ok(None)
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Option<String>, A::Error> {
        while seq.next_element::<IgnoredAny>()?.is_some() {}
        Ok(None)
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Option<String>, A::Error> {
        while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
        Ok(None)
    }
}

struct StructuredContentSeed<'a>(&'a mut String);

impl<'de> DeserializeSeed<'de> for StructuredContentSeed<'_> {
    type Value = ();

    fn deserialize<D: serde::Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for StructuredContentSeed<'_> {
    type Value = ();

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Yomitan structured glossary content")
    }

    fn visit_str<E: DeError>(self, text: &str) -> Result<(), E> {
        push_normalized_text(text, self.0);
        Ok(())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        while let Some(()) = seq.next_element_seed(StructuredContentSeed(self.0))? {}
        Ok(())
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        let mut entry_type: Option<String> = None;
        let mut tag: Option<String> = None;
        let mut text: Option<String> = None;
        let mut alt: Option<String> = None;
        let mut description: Option<String> = None;
        let mut title: Option<String> = None;
        let mut content: Option<String> = None;

        while let Some(key) = map.next_key::<String>()? {
            match key.as_str() {
                "type" => entry_type = map.next_value_seed(OptStrSeed)?,
                "tag" => tag = map.next_value_seed(OptStrSeed)?,
                "text" => text = map.next_value_seed(OptStrSeed)?,
                "alt" => alt = map.next_value_seed(OptStrSeed)?,
                "description" => description = map.next_value_seed(OptStrSeed)?,
                "title" => title = map.next_value_seed(OptStrSeed)?,
                "content" => {
                    let buf = content.get_or_insert_with(String::new);
                    buf.clear();
                    map.next_value_seed(StructuredContentSeed(buf))?;
                }
                _ => {
                    let _ = map.next_value::<IgnoredAny>()?;
                }
            }
        }

        if entry_type.as_deref() == Some("text") {
            push_normalized_text(text.as_deref().unwrap_or(""), self.0);
        } else if entry_type.as_deref() == Some("image") || tag.as_deref() == Some("img") {
            let label = alt
                .as_deref()
                .or(description.as_deref())
                .or(title.as_deref())
                .unwrap_or("")
                .trim();
            self.0.push_str(label);
        } else if tag.as_deref() == Some("br") {
            self.0.push('\n');
        } else if let Some(content) = content {
            let is_block = matches!(tag.as_deref(), Some("div" | "p" | "li" | "tr"));
            if is_block && !self.0.is_empty() && !self.0.ends_with('\n') {
                self.0.push('\n');
            }
            self.0.push_str(&content);
            if is_block && !self.0.is_empty() && !self.0.ends_with('\n') {
                self.0.push('\n');
            }
        }
        Ok(())
    }

    fn visit_bool<E: DeError>(self, _: bool) -> Result<(), E> {
        Ok(())
    }
    fn visit_i64<E: DeError>(self, _: i64) -> Result<(), E> {
        Ok(())
    }
    fn visit_u64<E: DeError>(self, _: u64) -> Result<(), E> {
        Ok(())
    }
    fn visit_f64<E: DeError>(self, _: f64) -> Result<(), E> {
        Ok(())
    }
    fn visit_unit<E: DeError>(self) -> Result<(), E> {
        Ok(())
    }
}

fn push_normalized_text(text: &str, output: &mut String) {
    if !text.contains('\r') {
        output.push_str(text);
        return;
    }
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    output.push_str(&normalized);
}

fn normalize_glossary_whitespace(value: &mut String) {
    let mut out = String::with_capacity(value.len());
    let mut empty_run = 0usize;
    for line in value.split('\n') {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if !out.is_empty() {
                empty_run += 1;
            }
            continue;
        }
        if !out.is_empty() {
            out.push('\n');
            if empty_run > 0 {
                out.push('\n');
            }
        }
        empty_run = 0;
        out.push_str(trimmed);
    }
    *value = out;
}

fn truncate_chars(value: &mut String, max_chars: usize) -> usize {
    let mut count = 0;
    let mut truncate_at = None;
    for (index, _) in value.char_indices() {
        if count == max_chars {
            truncate_at = Some(index);
            break;
        }
        count += 1;
    }
    if let Some(index) = truncate_at {
        value.truncate(index);
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// Builds a minimal valid Yomitan dictionary archive.
    fn sample_archive() -> Vec<u8> {
        let buffer = Cursor::new(Vec::new());
        let mut writer = zip::ZipWriter::new(buffer);
        let options = zip::write::SimpleFileOptions::default();
        writer.start_file("index.json", options).unwrap();
        writer
            .write_all(r#"{"title":"TestDict","revision":"1","format":3,"sourceLanguage":"ja","targetLanguage":"zh"}"#.as_bytes())
            .unwrap();
        writer.start_file("term_bank_1.json", options).unwrap();
        writer
            .write_all(r#"[["食べる","たべる","","",5,[{"type":"text","text":"吃"},{"tag":"br"},"食用"]]]"#.as_bytes())
            .unwrap();
        writer.finish().unwrap().into_inner()
    }

    #[test]
    fn imports_minimal_dictionary() {
        let archive = sample_archive();
        let importer = YomitanImporter::new(&archive).unwrap();
        assert_eq!(importer.metadata.title, "TestDict");
        assert_eq!(importer.metadata.source_language, "ja");
        assert_eq!(importer.metadata.target_language.as_deref(), Some("zh"));
        let mut records = Vec::new();
        importer
            .for_each_entry(|record| {
                records.push(record);
                Ok(())
            })
            .unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].term, "食べる");
        assert_eq!(records[0].reading, "たべる");
        assert_eq!(records[0].definition, "吃\n食用");
        assert_eq!(records[0].score, 5.0);
    }

    fn glossary_text(glossary: &[Value]) -> String {
        GlossaryFieldSeed
            .deserialize(Value::Array(glossary.to_vec()))
            .ok()
            .flatten()
            .unwrap_or_default()
    }

    #[test]
    fn preserves_line_breaks_between_structured_block_tags() {
        let glossary = vec![serde_json::json!({
            "type": "structured-content",
            "content": [
                {"tag": "div", "content": "第一义项"},
                {"tag": "ul", "content": [
                    {"tag": "li", "content": "例句一"},
                    {"tag": "li", "content": "例句二"}
                ]}
            ]
        })];
        assert_eq!(glossary_text(&glossary), "第一义项\n例句一\n例句二");

        let inline = vec![serde_json::json!({
            "type": "structured-content",
            "content": ["to ", {"tag": "span", "content": "eat"}]
        })];
        assert_eq!(glossary_text(&inline), "to eat");
    }

    #[test]
    fn rejects_non_zip() {
        assert!(YomitanImporter::new(b"not a zip").is_err());
    }

    #[test]
    fn rejects_missing_index() {
        let buffer = Cursor::new(Vec::new());
        let mut writer = zip::ZipWriter::new(buffer);
        writer
            .start_file("term_bank_1.json", zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"[]").unwrap();
        let bytes = writer.finish().unwrap().into_inner();
        let err = YomitanImporter::new(&bytes).err().unwrap();
        assert!(err.contains("index.json"));
    }

    #[test]
    fn rejects_oversized_index() {
        let buffer = Cursor::new(Vec::new());
        let mut writer = zip::ZipWriter::new(buffer);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        writer.start_file("index.json", options).unwrap();
        let index = serde_json::json!({
            "title": "TestDict",
            "revision": "1",
            "format": 3,
            "padding": "x".repeat(MAX_INDEX_BYTES as usize),
        });
        writer.write_all(index.to_string().as_bytes()).unwrap();
        writer.start_file("term_bank_1.json", options).unwrap();
        writer.write_all(b"[]").unwrap();
        let bytes = writer.finish().unwrap().into_inner();

        assert!(
            YomitanImporter::new(&bytes)
                .err()
                .unwrap()
                .contains("index.json")
        );
    }

    #[test]
    fn rejects_oversized_term() {
        let buffer = Cursor::new(Vec::new());
        let mut writer = zip::ZipWriter::new(buffer);
        let options = zip::write::SimpleFileOptions::default();
        writer.start_file("index.json", options).unwrap();
        writer
            .write_all(br#"{"title":"TestDict","revision":"1","format":3}"#)
            .unwrap();
        writer.start_file("term_bank_1.json", options).unwrap();
        let bank = serde_json::json!([[
            "x".repeat(MAX_TERM_CHARS + 1),
            "",
            "",
            "",
            0,
            ["definition"]
        ]]);
        writer.write_all(bank.to_string().as_bytes()).unwrap();
        let bytes = writer.finish().unwrap().into_inner();
        let importer = YomitanImporter::new(&bytes).unwrap();

        assert!(
            importer
                .for_each_entry(|_| Ok(()))
                .unwrap_err()
                .to_string()
                .contains("text that is too long")
        );
    }
}
