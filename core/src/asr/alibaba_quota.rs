use crate::config::{ApiProfile, AsrConfig};

pub(crate) const PROVIDER_CODE: &str = "AllocationQuota.FreeTierOnly";
pub(crate) const ERROR_CODE: &str = "asr.alibaba_free_tier_exhausted";

// Public recognition APIs return diagnostic strings. Only tag a structured
// provider code, never infer billing state from a close reason or a 403.
pub(crate) fn exhausted(detail: &str) -> bool {
    detail == PROVIDER_CODE
        || detail
            .strip_prefix(PROVIDER_CODE)
            .is_some_and(|s| s.starts_with(": "))
}

pub(super) fn with_context(detail: String, config: &AsrConfig, profile: &ApiProfile) -> String {
    if detail != PROVIDER_CODE {
        return detail;
    }
    let model = config
        .service_settings
        .get(&config.backend)
        .map_or(config.backend.as_str(), |s| &s.model);
    format!("{PROVIDER_CODE}: {} / {model}", profile.name)
}
