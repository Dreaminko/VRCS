use crate::providers::ApiAuthMode;

use super::endpoints;
use super::spec::EndpointSpec;
use super::{
    CAPABILITY_IMAGE_UNDERSTANDING, CAPABILITY_SPEECH_TO_TEXT, CAPABILITY_TEXT_GENERATION,
    CAPABILITY_TEXT_TRANSLATION, CapabilitySupportLevels, ProviderCapabilities, ProviderCategory,
    ProviderDefinition, ProviderServiceDefinition, SupportLevel,
};

pub(crate) const ALL_ENDPOINTS: &[&EndpointSpec] = &[
    &endpoints::alibaba::model_studio::ENDPOINT,
    &endpoints::alibaba::qwen_ai::ENDPOINT,
    &endpoints::alibaba::qwen_cloud::ENDPOINT,
    &endpoints::alibaba::token_plan::ENDPOINT,
    &endpoints::openai::ENDPOINT,
    &endpoints::groq::ENDPOINT,
    &endpoints::openrouter::ENDPOINT,
    &endpoints::deepseek::ENDPOINT,
    &endpoints::mimo::ENDPOINT,
    &endpoints::index_translate::ENDPOINT,
    &endpoints::gemini::ENDPOINT,
    &endpoints::deepl::ENDPOINT,
    &endpoints::microsoft_translator::ENDPOINT,
    &endpoints::local::LM_STUDIO_ENDPOINT,
    &endpoints::local::OLLAMA_ENDPOINT,
    &endpoints::local::QWEN_LOCAL_ENDPOINT,
    &endpoints::local::VRCS_LAN_ENDPOINT,
    &endpoints::openai_compatible::ENDPOINT,
    &endpoints::local::LOCAL_LLAMA_ENDPOINT,
];

pub(crate) fn endpoint(id: &str) -> Option<&'static EndpointSpec> {
    ALL_ENDPOINTS.iter().copied().find(|spec| spec.id == id)
}

pub fn catalog() -> Vec<ProviderDefinition> {
    ALL_ENDPOINTS
        .iter()
        .copied()
        .filter(|spec| spec.in_catalog)
        .map(to_definition)
        .collect()
}

pub fn definition(provider: &str) -> Option<ProviderDefinition> {
    endpoint(provider).map(to_definition)
}

fn to_definition(spec: &'static EndpointSpec) -> ProviderDefinition {
    let support_levels = service_support_levels(spec.services);
    let capabilities = capabilities_from_services(
        spec.services,
        spec.connection.auth_mode == ApiAuthMode::Bearer,
        spec.category == ProviderCategory::LocalService,
        spec.supported_languages,
        spec.supports_custom_translation_language,
    );
    ProviderDefinition {
        id: spec.id,
        display_name: spec.display_name,
        category: spec.category,
        connection: spec.connection,
        services: spec.services,
        diagnostic_models: spec.diagnostic_models,
        purposes: spec.purposes,
        support_levels,
        capabilities,
        presets: spec.presets,
    }
}

pub(crate) fn service_support_levels(
    services: &[ProviderServiceDefinition],
) -> CapabilitySupportLevels {
    CapabilitySupportLevels {
        asr: best_support(services.iter().filter_map(|service| service.asr_support)),
        translation: best_support(
            services
                .iter()
                .filter_map(|service| service.translation_support),
        ),
    }
}

fn best_support(levels: impl Iterator<Item = SupportLevel>) -> Option<SupportLevel> {
    levels.reduce(|current, next| {
        if current == SupportLevel::Native || next == SupportLevel::Native {
            SupportLevel::Native
        } else {
            SupportLevel::ProtocolCompatible
        }
    })
}

pub(crate) fn capabilities_from_services(
    services: &[ProviderServiceDefinition],
    requires_api_key: bool,
    is_local: bool,
    supported_languages: &'static [&'static str],
    supports_custom_translation_language: bool,
) -> ProviderCapabilities {
    ProviderCapabilities {
        supports_streaming: services.iter().any(|service| service.supports_streaming),
        supports_model_listing: services
            .iter()
            .any(|service| service.supports_model_listing),
        requires_api_key,
        is_local,
        supports_context: services.iter().any(|service| service.supports_context),
        supports_text_generation: services
            .iter()
            .any(|service| service.capabilities.contains(&CAPABILITY_TEXT_GENERATION)),
        supports_image_understanding: services.iter().any(|service| {
            service
                .capabilities
                .contains(&CAPABILITY_IMAGE_UNDERSTANDING)
        }),
        supports_translation: services
            .iter()
            .any(|service| service.capabilities.contains(&CAPABILITY_TEXT_TRANSLATION)),
        supports_asr: services
            .iter()
            .any(|service| service.capabilities.contains(&CAPABILITY_SPEECH_TO_TEXT)),
        supports_custom_translation_language,
        supported_languages,
    }
}
