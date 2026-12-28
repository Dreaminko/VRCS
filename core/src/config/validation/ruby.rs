use super::shared::validate_range;
use crate::config::{MAX_RUBY_FONT_SCALE, MIN_RUBY_FONT_SCALE, RubyConfig};

pub(super) fn validate_ruby(config: &RubyConfig) -> Result<(), String> {
    validate_range(
        "Ruby font_scale",
        config.font_scale,
        MIN_RUBY_FONT_SCALE,
        MAX_RUBY_FONT_SCALE,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{JaRubyScript, RubyAnkiExportMode};

    #[test]
    fn ruby_config_defaults_and_bounds_validate() {
        let mut config = RubyConfig::default();
        assert!(!config.enabled);
        assert_eq!(config.font_scale, 0.55);
        assert_eq!(config.languages.ja.script, JaRubyScript::Hiragana);
        assert_eq!(config.surfaces.anki_export, RubyAnkiExportMode::BackOnly);
        assert!(validate_ruby(&config).is_ok());

        config.font_scale = 0.40;
        assert!(validate_ruby(&config).is_ok());
        config.font_scale = 0.80;
        assert!(validate_ruby(&config).is_ok());

        config.font_scale = 0.39;
        assert!(validate_ruby(&config).is_err());
        config.font_scale = 0.81;
        assert!(validate_ruby(&config).is_err());
        config.font_scale = f32::NAN;
        assert!(validate_ruby(&config).is_err());
    }

    #[test]
    fn ruby_config_rejects_unknown_fields_and_invalid_enums() {
        assert!(
            serde_json::from_value::<RubyConfig>(serde_json::json!({
                "unknown": true
            }))
            .is_err()
        );
        assert!(
            serde_json::from_value::<RubyConfig>(serde_json::json!({
                "languages": { "ja": { "script": "romaji" } }
            }))
            .is_err()
        );
        assert!(
            serde_json::from_value::<RubyConfig>(serde_json::json!({
                "surfaces": { "anki_export": "always" }
            }))
            .is_err()
        );
    }
}
