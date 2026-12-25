use rusqlite::Connection;

use crate::error::AppResult;

pub(super) fn migrate_to_version_19(conn: &mut Connection) -> AppResult<()> {
    let transaction = conn.transaction()?;
    transaction.execute_batch(
        "CREATE TABLE IF NOT EXISTS automations (
             id TEXT PRIMARY KEY,
             name TEXT NOT NULL,
             icon TEXT NOT NULL,
             color TEXT NOT NULL,
             enabled INTEGER NOT NULL DEFAULT 1,
             sort_order INTEGER NOT NULL DEFAULT 0,
             trigger_type TEXT NOT NULL,
             definition_json TEXT NOT NULL,
             created_at TEXT NOT NULL,
             updated_at TEXT NOT NULL
         );
         CREATE INDEX IF NOT EXISTS idx_automations_trigger_order
             ON automations(trigger_type, enabled, sort_order, created_at);
         CREATE TABLE IF NOT EXISTS automation_runs (
             id TEXT PRIMARY KEY,
             automation_id TEXT NOT NULL REFERENCES automations(id) ON DELETE CASCADE,
             trigger_type TEXT NOT NULL,
             status TEXT NOT NULL,
             dry_run INTEGER NOT NULL DEFAULT 0,
             context_json TEXT NOT NULL,
             trace_json TEXT NOT NULL,
             error TEXT,
             started_at TEXT NOT NULL,
             finished_at TEXT NOT NULL
         );
         CREATE INDEX IF NOT EXISTS idx_automation_runs_automation_started
             ON automation_runs(automation_id, started_at DESC);",
    )?;
    transaction.pragma_update(None, "user_version", 19)?;
    transaction.commit()?;
    Ok(())
}
