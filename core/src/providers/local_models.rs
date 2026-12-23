//! Pure local-model identifiers and language-support invariants shared across
//! configuration validation and domain runtimes without upward dependencies.

pub(crate) const PLAMO_MODEL_ID: &str = "plamo-3-translate-0.8b-q4_k_m";
pub(crate) const PLAMO_SUPPORTED_LANGUAGE_CODES: [&str; 53] = [
    "ja", "en", "zh-hans", "zh-hant", "ko", "ar", "az", "be", "bg", "bn", "ca", "ceb", "de", "es",
    "et", "eu", "fa", "fr", "gu", "he", "hi", "hr", "hu", "hy", "id", "it", "jv", "ka", "kk", "km",
    "lt", "lv", "ml", "mr", "ms", "my", "ne", "nl", "pa", "pl", "ru", "si", "sk", "sl", "sr", "sw",
    "ta", "te", "th", "tl", "ur", "uz", "vi",
];

pub(crate) fn plamo_canonical_language(language: &str) -> Option<String> {
    let language = language.replace('_', "-").to_ascii_lowercase();
    let language = match language.as_str() {
        "zh-cn" | "zh-sg" => "zh-hans",
        "zh-tw" | "zh-hk" | "zh-mo" => "zh-hant",
        "zh" | "auto" | "und" | "" => return None,
        language => language,
    };
    PLAMO_SUPPORTED_LANGUAGE_CODES
        .contains(&language)
        .then(|| language.to_owned())
}

pub(crate) fn plamo_supports_language(language: &str) -> bool {
    plamo_canonical_language(language)
        .is_some_and(|language| PLAMO_SUPPORTED_LANGUAGE_CODES.contains(&language.as_str()))
}

pub(crate) const QWEN_ASR_PACKAGE_IDS: [&str; 2] = ["qwen3-asr-0.6b-q8_0", "qwen3-asr-1.7b-q8_0"];

pub(crate) fn is_supported_qwen_package(id: &str) -> bool {
    QWEN_ASR_PACKAGE_IDS.contains(&id)
}
