use std::sync::atomic::{AtomicBool, Ordering};

use crate::config::{TranslationConfig, TranslationTargetConfig};
use crate::translation::same_translation_language;

pub(super) fn normalize_asr_output(
    prefer_traditional_chinese: &AtomicBool,
    text: String,
    language: Option<String>,
) -> (String, Option<String>) {
    if !prefer_traditional_chinese.load(Ordering::Relaxed)
        || !crate::language_detect::should_convert_asr_to_traditional(language.as_deref(), &text)
    {
        return (text, language);
    }
    let converted = crate::language_detect::to_traditional_chinese_s2t(&text);
    let normalized_language = match language.as_deref() {
        Some(lang) if crate::language_detect::has_explicit_language(Some(lang)) => {
            let base = lang
                .trim()
                .split(['-', '_'])
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            if matches!(base.as_str(), "zh" | "cmn") {
                Some("zh-Hant".into())
            } else {
                language
            }
        }
        _ => Some("zh-Hant".into()),
    };
    (converted, normalized_language)
}

pub(super) fn automatic_translation_targets(
    config: &TranslationConfig,
    source: &str,
    source_language: Option<&str>,
) -> Option<Vec<TranslationTargetConfig>> {
    if config.mode != "automatic" {
        return None;
    }
    let targets = if source == "microphone" {
        &config.microphone_targets
    } else {
        &config.speaker_targets
    };
    let targets = targets
        .iter()
        .filter(|target| {
            !source_language
                .is_some_and(|source| same_translation_language(source, &target.target_language))
        })
        .cloned()
        .collect::<Vec<_>>();
    (!targets.is_empty()).then_some(targets)
}

#[cfg(test)]
mod tests {
    use super::automatic_translation_targets;
    use crate::config::{TranslationConfig, TranslationTargetConfig};

    #[test]
    fn automatic_mode_translates_microphone_with_its_own_target() {
        let config = TranslationConfig {
            mode: "automatic".into(),
            speaker_targets: vec![TranslationTargetConfig::new("zh-Hans")],
            microphone_targets: vec![TranslationTargetConfig::new("ja")],
            ..TranslationConfig::default()
        };

        let microphone = automatic_translation_targets(&config, "microphone", None).unwrap();
        assert_eq!(microphone[0].target_language, "ja");
        let speaker = automatic_translation_targets(&config, "speaker", None).unwrap();
        assert_eq!(speaker[0].target_language, "zh-Hans");
    }

    #[test]
    fn automatic_mode_skips_matching_source_and_target_languages() {
        let config = TranslationConfig {
            mode: "automatic".into(),
            speaker_targets: vec![TranslationTargetConfig::new("zh-Hans")],
            microphone_targets: vec![TranslationTargetConfig::new("ja")],
            ..TranslationConfig::default()
        };

        assert!(automatic_translation_targets(&config, "speaker", Some("zh-Hans")).is_none());
        assert!(automatic_translation_targets(&config, "microphone", Some("ja")).is_none());
        assert!(automatic_translation_targets(&config, "speaker", Some("ja")).is_some());
        assert!(automatic_translation_targets(&config, "speaker", None).is_some());
    }

    #[test]
    fn non_automatic_modes_do_not_translate_any_voice_automatically() {
        for mode in ["disabled", "manual"] {
            let config = TranslationConfig {
                mode: mode.into(),
                ..TranslationConfig::default()
            };

            assert!(automatic_translation_targets(&config, "microphone", Some("ja")).is_none());
            assert!(automatic_translation_targets(&config, "speaker", Some("en")).is_none());
        }
    }
}
