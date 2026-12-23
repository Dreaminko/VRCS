//! Translation request text and target-language validation.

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

#[cfg(test)]
mod tests {
    use super::*;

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
