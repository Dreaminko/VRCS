mod audio;
mod conversation_titles;
mod glossary;
mod integrations;
mod ocr;
mod recognition;
mod runtime;
mod translation;
mod vr_overlay;

use super::AppConfig;
use crate::providers::{CAPABILITY_TEXT_GENERATION, CAPABILITY_TEXT_TRANSLATION};

pub(super) fn text_capabilities() -> Vec<String> {
    vec![
        CAPABILITY_TEXT_GENERATION.into(),
        CAPABILITY_TEXT_TRANSLATION.into(),
    ]
}

pub(super) fn set_translation_profile(config: &mut AppConfig, profile_id: Option<&str>) {
    for target in config
        .translation
        .speaker_targets
        .iter_mut()
        .chain(&mut config.translation.microphone_targets)
    {
        target.profile_id = profile_id.map(str::to_owned);
        target.use_default_model = false;
        if target.model.is_empty() {
            target.model = "gpt-5-mini".into();
        }
    }
}

#[test]
fn shared_wrist_geometry_preserves_domain_specific_error_messages() {
    let mut ocr_cfg = AppConfig::default();
    ocr_cfg.ocr.wrist = Some(super::VrOcrWristConfig {
        hand: "either".into(),
        ..Default::default()
    });
    assert_eq!(
        ocr_cfg.validate_settings().unwrap_err(),
        "Unsupported OCR wrist hand: either"
    );
    ocr_cfg.ocr.wrist.as_mut().unwrap().hand = "left".into();
    ocr_cfg.ocr.wrist.as_mut().unwrap().dominant_hand = "dominant".into();
    assert_eq!(
        ocr_cfg.validate_settings().unwrap_err(),
        "Unsupported OCR wrist dominant_hand: dominant"
    );
    ocr_cfg.ocr.wrist.as_mut().unwrap().dominant_hand = "right".into();
    ocr_cfg.ocr.wrist.as_mut().unwrap().font_size_px = 17;
    assert_eq!(
        ocr_cfg.validate_settings().unwrap_err(),
        "OCR wrist font_size_px must be between 18 and 72"
    );

    let mut vision_cfg = AppConfig::default();
    vision_cfg.vision.wrist.as_mut().unwrap().dominant_hand = "either".into();
    assert_eq!(
        vision_cfg.validate_settings().unwrap_err(),
        "Unsupported vision wrist hand"
    );
    vision_cfg.vision.wrist.as_mut().unwrap().dominant_hand = "right".into();
    vision_cfg.vision.wrist.as_mut().unwrap().font_size_px = 73;
    assert_eq!(
        vision_cfg.validate_settings().unwrap_err(),
        "vision.wrist.font_size_px must be between 18 and 72"
    );

    let mut overlay_cfg = AppConfig::default();
    overlay_cfg.vr_overlay.wrist.hand = "either".into();
    assert_eq!(
        overlay_cfg.validate_settings().unwrap_err(),
        "Unsupported VR Overlay wrist hand: either"
    );
    overlay_cfg.vr_overlay.wrist.hand = "left".into();
    overlay_cfg.vr_overlay.wrist.dominant_hand = "either".into();
    assert_eq!(
        overlay_cfg.validate_settings().unwrap_err(),
        "Unsupported VR Overlay wrist dominant_hand: either"
    );
    overlay_cfg.vr_overlay.wrist.dominant_hand = "right".into();
    overlay_cfg.vr_overlay.wrist.font_size_px = 17;
    assert_eq!(
        overlay_cfg.validate_settings().unwrap_err(),
        "VR Overlay wrist font_size_px must be between 18 and 72"
    );
}
