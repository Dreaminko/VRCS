mod finalize;
mod legacy_v11_v25;
mod legacy_v1_v10;
mod profiles;
mod strip;

pub(in crate::config) use finalize::finalize_migrated_config;
pub(in crate::config) use strip::LEGACY_WRIST_MENU_FIELDS;

use super::SCHEMA_VERSION;

pub(in crate::config) fn config_version(raw: &serde_json::Value) -> Result<u64, String> {
    let object = raw
        .as_object()
        .ok_or_else(|| "Configuration root must be an object".to_string())?;
    match object.get("schema_version") {
        None => Ok(1),
        Some(value) => value
            .as_u64()
            .ok_or_else(|| "Configuration schema_version must be an integer".to_string()),
    }
}

pub(in crate::config) fn migrate_config_value(
    raw: &serde_json::Value,
) -> Result<(u64, serde_json::Value), String> {
    let version = config_version(raw)?;
    let mut normalized = raw.clone();
    if version < SCHEMA_VERSION as u64 {
        strip::strip_legacy_pre_schema_fields(version, &mut normalized)?;
    }
    strip::strip_unconditional_legacy_fields(&mut normalized);
    match version {
        11..=25 => {
            legacy_v11_v25::migrate_v11_to_v25(version, &mut normalized)?;
        }
        6..=10 => {
            let config_val = legacy_v1_v10::migrate_v6_to_v10_value(&normalized)?;
            normalized = config_val;
        }
        4 | 5 => {
            let config_val = legacy_v1_v10::migrate_v4_or_v5_value(&normalized)?;
            normalized = config_val;
        }
        2 | 3 => {
            let config_val = legacy_v1_v10::migrate_v2_or_v3_value(&normalized)?;
            normalized = config_val;
        }
        1 => {
            let mut config = legacy_v1_v10::migrate_v1(raw);
            if raw.get("schema_version").and_then(|value| value.as_u64()) == Some(2) {
                finalize::fix_colliding_ports(&mut config);
            }
            normalized = serde_json::to_value(config).map_err(|error| error.to_string())?;
            legacy_v11_v25::normalize_v24(&mut normalized)?;
        }
        26..=54 => {}
        other => return Err(format!("Unsupported configuration schema v{other}")),
    }
    Ok((version, normalized))
}

#[cfg(test)]
pub fn config_from_value(raw: &serde_json::Value) -> Result<super::AppConfig, String> {
    let (version, normalized) = migrate_config_value(raw)?;
    finalize_migrated_config(version, &normalized)
}
