use crate::config::AppConfig;

#[test]
fn rejects_zero_osc_port() {
    let mut config = AppConfig::default();
    config.osc.port = 0;
    assert!(config.validate_settings().is_err());
}

#[test]
fn anki_name_limits_count_unicode_characters() {
    let mut config = AppConfig::default();
    assert_eq!(config.anki.deck, "");
    assert_eq!(config.anki.model, "");
    assert_eq!(config.anki.front_field, "");
    assert_eq!(config.anki.back_field, "");
    assert!(config.validate_settings().is_ok());

    config.anki.deck = "学".repeat(100);
    assert!(config.validate_settings().is_ok());
    config.anki.deck.push('ぶ');
    assert!(config.validate_settings().is_err());

    config.anki.deck = "Par défaut".into();
    config.anki.front_field = "Recto".into();
    config.anki.back_field = "Recto".into();
    assert!(config.validate_settings().is_err());
    config.anki.back_field = "Verso".into();
    assert!(config.validate_settings().is_ok());
}

#[test]
fn validates_osc_custom_message_format() {
    let mut config = AppConfig::default();
    config.osc.message_format = crate::chatbox::ChatboxMessageFormat::SlashSeparated;
    assert!(config.validate_settings().is_ok());
    config.osc.message_format = crate::chatbox::ChatboxMessageFormat::Custom;
    assert!(config.validate_settings().is_err());
    config.osc.custom_format = Some("{original}".into());
    assert!(config.validate_settings().is_err());
    config.osc.custom_format = Some("{translation} / {original}".into());
    assert!(config.validate_settings().is_ok());
}
