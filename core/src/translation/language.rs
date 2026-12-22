//! Language normalization, same-language comparison, and translation request validation.

use crate::providers;

use super::{TranslationError, error};

pub(super) fn validate_and_trim_text(text: &str) -> Result<&str, TranslationError> {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 5_000 {
        return Err(error(
            "translation.invalid_text",
            "Translation text must contain between 1 and 5000 characters",
            false,
        ));
    }
    Ok(trimmed)
}

pub(super) fn validate_target_language(target: &str) -> Result<(), TranslationError> {
    if !providers::is_valid_translation_language(target) {
        return Err(error(
            "translation.invalid_target_language",
            format!("Invalid translation target language: {target}"),
            false,
        ));
    }
    Ok(())
}

pub fn same_translation_language(source: &str, target: &str) -> bool {
    let (source_base, source_variant) = canonical_translation_language(source);
    let (target_base, target_variant) = canonical_translation_language(target);
    if source_base.is_empty() || source_base != target_base {
        return false;
    }
    match (source_variant, target_variant) {
        (Some(source), Some(target)) => source == target,
        _ => true,
    }
}

pub(crate) fn canonical_translation_language(language: &str) -> (String, Option<String>) {
    let normalized = language.trim().replace('_', "-").to_ascii_lowercase();
    let mut parts = normalized.split('-').filter(|part| !part.is_empty());
    let Some(raw_base) = parts.next() else {
        return (String::new(), None);
    };
    let base = match raw_base {
        "cmn" => "zh",
        "tl" => "fil",
        "in" => "id",
        "iw" => "he",
        other => other,
    };
    let subtags: Vec<&str> = parts.collect();
    let variant = if base == "zh" {
        subtags.iter().find_map(|tag| match *tag {
            "hans" | "cn" | "sg" => Some("hans".to_owned()),
            "hant" | "tw" | "hk" | "mo" => Some("hant".to_owned()),
            _ => None,
        })
    } else if subtags.is_empty() {
        None
    } else {
        Some(subtags.join("-"))
    };
    (base.to_owned(), variant)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_language_codes_by_script_and_base_language() {
        assert!(same_translation_language("zh", "zh"));
        assert!(same_translation_language("zh", "zh-Hans"));
        assert!(same_translation_language("zh", "zh-Hant"));
        assert!(same_translation_language("cmn-Hans-CN", "zh-Hans"));
        assert!(same_translation_language("zh_SG", "zh-Hans"));
        assert!(same_translation_language("zh-CN", "zh-Hans"));
        assert!(same_translation_language("zh-HK", "zh-Hant"));
        assert!(same_translation_language("yue", "yue-Hant"));
        assert!(same_translation_language("pt", "pt-BR"));
        assert!(same_translation_language("tl", "fil"));
        assert!(same_translation_language("en-US", "en"));
        assert!(!same_translation_language("zh-Hans", "zh-Hant"));
        assert!(!same_translation_language("zh-CN", "zh-Hant"));
        assert!(!same_translation_language("ja", "en"));
        assert!(!same_translation_language("en-US", "en-GB"));
        assert!(!same_translation_language("pt-BR", "pt-PT"));
    }

    #[test]
    fn validates_text_length_and_target_language() {
        assert_eq!(validate_and_trim_text("  hello  ").unwrap(), "hello");
        assert_eq!(
            validate_and_trim_text("   ").unwrap_err().code,
            "translation.invalid_text"
        );
        let too_long = "a".repeat(5_001);
        assert_eq!(
            validate_and_trim_text(&too_long).unwrap_err().code,
            "translation.invalid_text"
        );

        assert!(validate_target_language("ja").is_ok());
        assert_eq!(
            validate_target_language("not-a-valid-lang-code-12345")
                .unwrap_err()
                .code,
            "translation.invalid_target_language"
        );
    }
}
