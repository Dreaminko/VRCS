//! SQLite schema migrations from version 1 through `LATEST_SCHEMA_VERSION`.

use rusqlite::{Connection, Transaction};

use crate::error::{AppError, AppResult};

mod schema_v13_v17;
mod schema_v18;
mod schema_v19;
mod schema_v1_v3;
mod schema_v4_v12;

#[cfg(test)]
pub(super) use schema_v1_v3::MIGRATION_1_SCHEMA;

pub(super) const LATEST_SCHEMA_VERSION: u32 = 19;

/// Applies pending schema migrations in order and returns the pre-v11 version
/// snapshot used by startup recovery to decide whether learning storage needs
/// initialization.
pub(super) fn run(conn: &mut Connection) -> AppResult<u32> {
    let mut version = conn.query_row("PRAGMA user_version", [], |row| row.get::<_, u32>(0))?;
    if version > LATEST_SCHEMA_VERSION {
        return Err(AppError::internal(format!(
            "Database schema version {version} is newer than supported version {LATEST_SCHEMA_VERSION}"
        )));
    }
    if version < 1 {
        schema_v1_v3::migrate_to_version_1(conn)?;
        version = 1;
    }
    if version < 2 {
        schema_v1_v3::migrate_to_version_2(conn)?;
        version = 2;
    }
    if version < 3 {
        schema_v1_v3::migrate_to_version_3(conn)?;
    }
    if version < 4 {
        schema_v4_v12::migrate_to_version_4(conn)?;
    }
    if version < 5 {
        schema_v4_v12::migrate_to_version_5(conn)?;
    }
    if version < 6 {
        schema_v4_v12::migrate_to_version_6(conn)?;
    }
    if version < 7 {
        schema_v4_v12::migrate_to_version_7(conn)?;
    }
    if version < 8 {
        schema_v4_v12::migrate_to_version_8(conn)?;
    }
    if version < 9 {
        schema_v4_v12::migrate_to_version_9(conn)?;
    }
    if version < 10 {
        schema_v4_v12::migrate_to_version_10(conn)?;
    }

    let initial_version = version;
    if version < 11 {
        schema_v4_v12::migrate_to_version_11(conn)?;
    }
    if version < 12 {
        schema_v4_v12::migrate_to_version_12(conn)?;
    }
    if version < 13 {
        schema_v13_v17::migrate_to_version_13(conn)?;
    }
    if version < 14 {
        schema_v13_v17::migrate_to_version_14(conn)?;
    }
    if version < 15 {
        schema_v13_v17::migrate_to_version_15(conn)?;
    }
    if version < 16 {
        schema_v13_v17::migrate_to_version_16(conn)?;
    }
    if version < 17 {
        schema_v13_v17::migrate_to_version_17(conn)?;
    }
    if version < 18 {
        schema_v18::migrate_to_version_18(conn)?;
    }
    if version < 19 {
        schema_v19::migrate_to_version_19(conn)?;
    }

    Ok(initial_version)
}

pub(super) fn ensure_column(
    transaction: &Transaction<'_>,
    table: &str,
    column: &str,
    definition: &str,
) -> AppResult<()> {
    let exists = transaction
        .prepare(&format!("PRAGMA table_info({table})"))?
        .query_map([], |row| row.get::<_, String>(1))?
        .any(|name| name.as_deref() == Ok(column));
    if !exists {
        transaction.execute(
            &format!("ALTER TABLE {table} ADD COLUMN {column} {definition}"),
            [],
        )?;
    }
    Ok(())
}
