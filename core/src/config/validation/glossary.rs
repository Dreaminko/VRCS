use std::collections::HashSet;

use super::glossary_url::validate_glossary_source_url;
use super::shared::contains_control;
use crate::config::{GlossaryConfig, GlossaryEntry, GlossarySource};

pub const MAX_STORED_GLOSSARY_ENTRIES: usize = 2_000;
pub const MAX_EFFECTIVE_GLOSSARY_ENTRIES: usize = 500;
const MAX_GLOSSARY_ALIASES: usize = 32;
const MAX_GLOSSARY_NOTE_CHARS: usize = 120;

pub fn is_safe_glossary_id(id: &str) -> bool {
    let trimmed = id.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 100
        && !trimmed.starts_with('.')
        && !trimmed.contains("..")
        && trimmed
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
}

pub fn contains_glossary_control_marker(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    [
        "--- glossary",
        "--- end glossary",
        "<|plamo:",
        "<|im_start|>",
        "<|im_end|>",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
}

pub fn validate_glossary(glossary: &GlossaryConfig) -> Result<(), String> {
    let mut source_ids = HashSet::new();
    for source in &glossary.sources {
        let id = match source {
            GlossarySource::Local {
                id,
                name,
                enabled: _,
            } => {
                let name_length = name.chars().count();
                if name.trim().is_empty() || !(1..=100).contains(&name_length) {
                    return Err("Local glossary name must contain 1 to 100 characters".into());
                }
                if !is_safe_glossary_id(id) {
                    return Err(format!("Local glossary id is invalid: {id}"));
                }
                id
            }
            GlossarySource::Subscription {
                id,
                url,
                display_name,
                enabled: _,
            } => {
                validate_glossary_source_url(url)?;
                if display_name
                    .as_ref()
                    .is_some_and(|name| name.chars().count() > 100)
                {
                    return Err(
                        "Glossary subscription display_name cannot exceed 100 characters".into(),
                    );
                }
                id
            }
        };
        let id = id.trim();
        if id.is_empty() {
            return Err("Glossary source id cannot be empty".into());
        }
        if !source_ids.insert(id) {
            return Err(format!("Glossary source id must be unique: {id}"));
        }
    }
    Ok(())
}

pub fn canonical_glossary_language_tag(value: &str) -> Option<String> {
    let trimmed = value.trim().replace('_', "-");
    if !(2..=35).contains(&trimmed.len()) {
        return None;
    }
    let mut parts = trimmed.split('-');
    let first = parts.next()?;
    if !(2..=8).contains(&first.len()) || !first.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    for part in parts {
        if !(1..=8).contains(&part.len()) || !part.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return None;
        }
    }
    let (base, variant) = crate::language_tags::canonical_translation_language(&trimmed);
    if base.is_empty() {
        return None;
    }
    if base == "zh" {
        return Some(match variant.as_deref() {
            Some("hans") => "zh-Hans".into(),
            Some("hant") => "zh-Hant".into(),
            _ => "zh".into(),
        });
    }
    let Some(variant) = variant else {
        return Some(base);
    };
    let formatted_subtags = variant
        .split('-')
        .map(|sub| {
            if sub.len() == 4 && sub.bytes().all(|b| b.is_ascii_alphabetic()) {
                let mut chars = sub.chars();
                match chars.next() {
                    Some(first) => {
                        let mut out = first.to_ascii_uppercase().to_string();
                        out.push_str(&chars.as_str().to_ascii_lowercase());
                        out
                    }
                    None => String::new(),
                }
            } else if sub.len() == 2 && sub.bytes().all(|b| b.is_ascii_alphabetic()) {
                sub.to_ascii_uppercase()
            } else {
                sub.to_ascii_lowercase()
            }
        })
        .collect::<Vec<_>>()
        .join("-");
    Some(format!("{base}-{formatted_subtags}"))
}

fn validate_glossary_term_text(
    value: &str,
    max_chars: usize,
    allow_empty: bool,
    field: &str,
    label: &str,
) -> Result<(), String> {
    let trimmed = value.trim();
    if !allow_empty && trimmed.is_empty() {
        return Err(format!(
            "{label} {field} must contain 1 to {max_chars} single-line characters"
        ));
    }
    if trimmed.chars().count() > max_chars || contains_control(value) {
        return Err(format!(
            "{label} {field} must contain at most {max_chars} single-line characters"
        ));
    }
    if contains_glossary_control_marker(trimmed) {
        return Err(format!(
            "{label} {field} contains a reserved prompt boundary marker"
        ));
    }
    Ok(())
}

pub fn validate_glossary_entries(entries: &[GlossaryEntry], label: &str) -> Result<(), String> {
    if entries.len() > MAX_STORED_GLOSSARY_ENTRIES {
        return Err(format!(
            "{label} cannot exceed {MAX_STORED_GLOSSARY_ENTRIES} entries"
        ));
    }
    let mut keys = HashSet::new();
    for entry in entries {
        let source = entry.source.trim();
        if source.is_empty() || source.chars().count() > 200 || contains_control(&entry.source) {
            return Err(format!(
                "{label} source must contain 1 to 200 single-line characters"
            ));
        }
        if contains_glossary_control_marker(source) {
            return Err(format!(
                "{label} source contains a reserved prompt boundary marker"
            ));
        }
        let canonical_source_lang = match entry
            .source_lang
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(lang) => Some(
                canonical_glossary_language_tag(lang)
                    .ok_or_else(|| format!("{label} contains an invalid source_lang: {lang}"))?,
            ),
            None => None,
        };
        if entry.aliases.len() > MAX_GLOSSARY_ALIASES {
            return Err(format!(
                "{label} entry cannot exceed {MAX_GLOSSARY_ALIASES} aliases"
            ));
        }
        for alias in &entry.aliases {
            validate_glossary_term_text(alias, 200, false, "alias", label)?;
        }
        let mut target_langs = HashSet::new();
        for (lang, value) in &entry.targets {
            let canonical_lang = canonical_glossary_language_tag(lang)
                .ok_or_else(|| format!("{label} contains an invalid target language: {lang}"))?;
            if !target_langs.insert(canonical_lang) {
                return Err(format!(
                    "{label} contains duplicate canonical target language: {lang}"
                ));
            }
            validate_glossary_term_text(value, 200, false, "target", label)?;
        }
        if let Some(target) = entry.target.as_deref() {
            validate_glossary_term_text(target, 200, true, "target", label)?;
        }
        if let Some(note) = entry.note.as_deref() {
            validate_glossary_term_text(note, MAX_GLOSSARY_NOTE_CHARS, true, "note", label)?;
        }
        let key = (
            if entry.case_sensitive {
                source.to_owned()
            } else {
                source.to_lowercase()
            },
            entry.case_sensitive,
            canonical_source_lang,
        );
        if !keys.insert(key) {
            return Err(format!(
                "{label} contains a duplicate source term: {source}"
            ));
        }
    }
    Ok(())
}
