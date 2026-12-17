//! System font enumeration and VR overlay font synchronization.

use std::collections::HashMap;

use cosmic_text::fontdb::{self, Language};
use serde::{Deserialize, Serialize};
use tauri::Manager;
use tauri_plugin_store::StoreExt;

const CUSTOM_FONT_PREF_KEY: &str = "customFont";
const STORE_FILENAME: &str = "preferences.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemFontInfo {
    pub family: String,
    pub display_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "mode", rename_all = "camelCase")]
pub enum CustomFontConfig {
    #[default]
    Default,
    System {
        family: String,
    },
}

fn sanitize_family_name(value: &str) -> String {
    value
        .chars()
        .filter(|ch| !ch.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(128)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn preferred_localized_languages(locale: Option<&str>) -> &'static [Language] {
    let lower = locale.unwrap_or("").trim().to_ascii_lowercase();
    if lower.starts_with("zh-hk") || lower.starts_with("zh-mo") {
        &[
            Language::Chinese_HongKongSAR,
            Language::Chinese_MacaoSAR,
            Language::Chinese_Taiwan,
        ]
    } else if lower.starts_with("zh-hant") || lower.starts_with("zh-tw") {
        &[
            Language::Chinese_Taiwan,
            Language::Chinese_HongKongSAR,
            Language::Chinese_MacaoSAR,
        ]
    } else if lower.starts_with("zh") {
        &[
            Language::Chinese_PeoplesRepublicOfChina,
            Language::Chinese_Singapore,
        ]
    } else if lower.starts_with("ja") {
        &[Language::Japanese_Japan]
    } else if lower.starts_with("ko") {
        &[Language::Korean_Korea]
    } else {
        &[]
    }
}

fn usable_family_name(name: &str) -> bool {
    let trimmed = name.trim();
    !trimmed.is_empty() && !trimmed.starts_with('@')
}

fn pick_canonical_family(families: &[(String, Language)]) -> Option<String> {
    families
        .iter()
        .find(|(name, lang)| *lang == Language::English_UnitedStates && usable_family_name(name))
        .or_else(|| families.iter().find(|(name, _)| usable_family_name(name)))
        .map(|(name, _)| name.trim().to_owned())
}

fn pick_localized_display_name(
    families: &[(String, Language)],
    preferred_langs: &[Language],
    canonical: &str,
) -> String {
    for target in preferred_langs {
        if let Some((name, _)) = families
            .iter()
            .find(|(name, lang)| lang == target && usable_family_name(name))
        {
            return name.trim().to_owned();
        }
    }
    canonical.to_owned()
}

pub fn enumerate_system_fonts(locale: Option<&str>) -> Vec<SystemFontInfo> {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    let preferred_langs = preferred_localized_languages(locale);
    let mut by_key: HashMap<String, SystemFontInfo> = HashMap::new();

    for face in db.faces() {
        let Some(canonical) = pick_canonical_family(&face.families) else {
            continue;
        };
        let display_name = pick_localized_display_name(&face.families, preferred_langs, &canonical);
        let key = canonical.to_ascii_lowercase();
        if let Some(existing) = by_key.get_mut(&key) {
            if existing.display_name == existing.family && display_name != canonical {
                existing.display_name = display_name;
            }
        } else {
            by_key.insert(
                key,
                SystemFontInfo {
                    family: canonical,
                    display_name,
                },
            );
        }
    }

    let mut list: Vec<SystemFontInfo> = by_key.into_values().collect();
    list.sort_by(|a, b| {
        a.display_name
            .to_lowercase()
            .cmp(&b.display_name.to_lowercase())
            .then_with(|| a.family.to_lowercase().cmp(&b.family.to_lowercase()))
    });
    list
}

fn read_stored_config(app: &tauri::AppHandle) -> Result<CustomFontConfig, String> {
    let store = app
        .store(STORE_FILENAME)
        .map_err(|error| error.to_string())?;
    let Some(raw) = store.get(CUSTOM_FONT_PREF_KEY) else {
        return Ok(CustomFontConfig::Default);
    };
    Ok(serde_json::from_value(raw).unwrap_or_default())
}

fn write_stored_config(app: &tauri::AppHandle, config: &CustomFontConfig) -> Result<(), String> {
    let store = app
        .store(STORE_FILENAME)
        .map_err(|error| error.to_string())?;
    let value = serde_json::to_value(config).map_err(|error| error.to_string())?;
    store.set(CUSTOM_FONT_PREF_KEY, value);
    store.save().map_err(|error| error.to_string())
}

fn sync_vr_overlay_font(app: &tauri::AppHandle, font: Option<String>) {
    #[cfg(any(windows, linux_vr))]
    if let Some(hub) = app.try_state::<crate::vr_overlay::surface::SurfaceHub>() {
        hub.set_custom_font(font);
    }
    #[cfg(not(any(windows, linux_vr)))]
    let _ = (app, font);
}

pub fn restore_vr_overlay_font(app: &tauri::AppHandle) {
    let Ok(config) = read_stored_config(app) else {
        return;
    };
    let font = match config {
        CustomFontConfig::Default => None,
        CustomFontConfig::System { family } => {
            let cleaned = sanitize_family_name(&family);
            (!cleaned.is_empty()).then_some(cleaned)
        }
    };
    sync_vr_overlay_font(app, font);
}

#[tauri::command]
pub async fn list_system_fonts(locale: Option<String>) -> Result<Vec<SystemFontInfo>, String> {
    tauri::async_runtime::spawn_blocking(move || enumerate_system_fonts(locale.as_deref()))
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub fn set_custom_font(
    app: tauri::AppHandle,
    mode: String,
    family: Option<String>,
) -> Result<(), String> {
    match mode.as_str() {
        "default" => {
            write_stored_config(&app, &CustomFontConfig::Default)?;
            sync_vr_overlay_font(&app, None);
            Ok(())
        }
        "system" => {
            let cleaned = sanitize_family_name(family.as_deref().unwrap_or(""));
            if cleaned.is_empty() {
                return Err("custom_font.invalid_family".into());
            }
            write_stored_config(
                &app,
                &CustomFontConfig::System {
                    family: cleaned.clone(),
                },
            )?;
            sync_vr_overlay_font(&app, Some(cleaned));
            Ok(())
        }
        _ => Err("custom_font.invalid_mode".into()),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::{CustomFontConfig, enumerate_system_fonts, sanitize_family_name};

    #[test]
    fn sanitize_family_name_strips_controls_and_clamps() {
        assert_eq!(sanitize_family_name("  Segoe\u{0000} UI\n "), "Segoe UI");
        let long = "a".repeat(200);
        assert_eq!(sanitize_family_name(&long).len(), 128);
    }

    #[test]
    fn custom_font_config_defaults_and_deserializes_system() {
        let default: CustomFontConfig = serde_json::from_str(r#"{"mode":"default"}"#).unwrap();
        assert_eq!(default, CustomFontConfig::Default);

        let system: CustomFontConfig =
            serde_json::from_str(r#"{"mode":"system","family":"Consolas"}"#).unwrap();
        assert_eq!(
            system,
            CustomFontConfig::System {
                family: "Consolas".to_owned(),
            }
        );

        let legacy: CustomFontConfig =
            serde_json::from_str(r#"{"mode":"file","family":"Old"}"#).unwrap_or_default();
        assert_eq!(legacy, CustomFontConfig::Default);
    }

    #[test]
    fn enumerate_system_fonts_filters_vertical_and_duplicates() {
        let fonts = enumerate_system_fonts(Some("zh-CN"));
        assert!(!fonts.is_empty(), "expected at least one system font");
        let mut seen = HashSet::new();
        for font in &fonts {
            assert!(
                !font.family.starts_with('@') && !font.family.trim().is_empty(),
                "invalid family {:?}",
                font
            );
            assert!(
                seen.insert(font.family.to_ascii_lowercase()),
                "duplicate family {}",
                font.family
            );
        }
    }
}
