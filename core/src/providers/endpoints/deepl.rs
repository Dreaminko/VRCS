use crate::providers::ApiAuthMode;

use super::super::spec::{EndpointSpec, LLM_PURPOSES, connection, translation_service};
use super::super::{
    BaseUrlPolicy, DEEPL_PROVIDER, ProviderCategory, ProviderServiceDefinition, ServiceAdapter,
};

const DEEPL_TRANSLATION_LANGUAGES: &[&str] = &[
    "zh-Hans", "zh-Hant", "en", "ja", "ko", "es", "fr", "de", "ru", "ar", "bg", "cs", "da", "el",
    "he", "id", "it", "nb", "nl", "pl", "pt-BR", "pt-PT", "ro", "sv", "th", "tr", "uk", "vi", "hu",
    "fi",
];

const DEEPL_SERVICES: &[ProviderServiceDefinition] = &[translation_service(
    "deepl_text_translation",
    "DeepL Text Translation",
    ServiceAdapter::DeepLTextTranslation,
)];

pub(crate) const ENDPOINT: EndpointSpec = EndpointSpec {
    supported_languages: DEEPL_TRANSLATION_LANGUAGES,
    supports_custom_translation_language: false,
    ..EndpointSpec::base(
        DEEPL_PROVIDER,
        "DeepL",
        ProviderCategory::CloudProvider,
        connection(
            ApiAuthMode::Bearer,
            BaseUrlPolicy::Fixed("https://api.deepl.com/v2"),
            &["VRCS_DEEPL_API_KEY", "DEEPL_API_KEY"],
            &[],
            false,
        ),
        DEEPL_SERVICES,
        LLM_PURPOSES,
    )
};
