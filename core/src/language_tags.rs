//! Pure BCP-47 language-tag normalization and same-language comparison helpers.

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
}
