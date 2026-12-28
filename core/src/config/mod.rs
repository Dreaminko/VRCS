//! Service configuration types, defaults, and structural validation.

mod audio;
mod conversation_titles;
mod features;
mod glossary;
mod integrations;
mod io;
mod language;
mod migration;
mod model_assignment;
mod ocr;
mod profile;
mod recognition;
mod ruby;
mod runtime;
mod schema;
mod translation;
mod validation;
mod vr_overlay;
mod vrchat_chatbox;
mod vrchat_context;

#[cfg(test)]
mod docs_drift_tests;
#[cfg(test)]
mod io_tests;
#[cfg(test)]
mod migration_tests;
#[cfg(test)]
mod validation_tests;

#[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
pub use audio::PlayerSourceOverride;
pub use audio::{AudioConfig, MicrophoneConfig, OutputConfig, PlayerAudioConfig, VadConfig};
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
pub use audio::{PlayerProximityConfig, PlayerViewPriorityConfig};
pub use conversation_titles::{ConversationTitleConfig, TITLE_OUTPUT_LANGUAGES};
pub use features::{FeatureConfig, FeatureKey, apply_feature_gates};
pub use glossary::{
    GlossaryCategory, GlossaryConfig, GlossaryEntry, GlossarySource, normalize_v1_glossary_entry,
};
pub use integrations::{
    AnkiConfig, ChatboxMessageFormat, ChatboxOverflowPolicy, DictionaryConfig, OscConfig,
    UniTextConfig,
};
pub(crate) use integrations::{MAX_CUSTOM_FORMAT_LENGTH, validate_custom_format};
pub use io::{load_config, save_config};
pub use language::LanguagePreset;
#[cfg(test)]
pub use model_assignment::ModelBinding;
pub use model_assignment::{LearningAiConfig, ModelDefaultsConfig, ModelSelection};
pub use profile::{ApiAuthMode, ApiProfile, DEFAULT_PROFILE_TIMEOUT_MS, HttpHeaderConfig};
pub use recognition::{
    AsrConfig, ManagedQwenConfig, QWEN_MANAGED_BACKEND, RecognitionServiceSettings,
    default_service_settings,
};
pub use runtime::{
    ExternalApiConfig, LanDisplayConfig, LanServerConfig, LocalInferenceConfig, McpConfig,
    McpPermissionsConfig, ModelDownloadSource, ServerConfig, StorageConfig, VrcxConfig,
};
#[cfg(test)]
pub use runtime::{LanDisplayPermissionsConfig, LanServerExportsConfig};
pub use schema::{AppConfig, SCHEMA_VERSION};
#[cfg(test)]
pub use translation::DEFAULT_TRANSLATION_SYSTEM_PROMPT;
pub use translation::{
    LocalTranslationConfig, ReasoningSetting, TranslationBackend, TranslationConfig,
    TranslationPromptConfig, TranslationTargetConfig,
};
pub(crate) use validation::is_vrchat_user_id;
pub use validation::{
    ASR_LANGUAGES, MAX_EFFECTIVE_GLOSSARY_ENTRIES, MAX_STORED_GLOSSARY_ENTRIES,
    SettingsValidationError, canonical_glossary_language_tag, contains_glossary_control_marker,
    is_glossary_loopback_url, is_safe_glossary_id, is_safe_glossary_ip, validate_glossary_entries,
    validate_glossary_source_url, validate_glossary_target_url, validate_gpu_preference,
    validate_translation_prompt,
};
pub use vr_overlay::{
    DEFAULT_WRIST_MENU_ITEMS, MAX_WRIST_MENU_ITEMS, VrOverlayConfig, VrOverlayHeadsetConfig,
    VrOverlayWristConfig, VrOverlayWristMenuConfig, WristMenuItemId,
};
pub use vrchat_chatbox::VrchatChatboxConfig;
pub use vrchat_context::VrchatContextConfig;

pub use ocr::{
    OcrDevice, OcrVisionModelConfig, VisionConfig, VisionDisplayMode, VrOcrConfig,
    VrOcrDisplayMode, VrOcrWristConfig,
};
pub use ruby::{
    JaRubyLanguageConfig, JaRubyScript, MAX_RUBY_FONT_SCALE, MIN_RUBY_FONT_SCALE,
    RubyAnkiExportMode, RubyConfig, RubyLanguagesConfig, RubySurfacesConfig,
};
