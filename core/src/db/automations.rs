use rusqlite::{OptionalExtension, params};

use crate::error::{AppError, AppResult};
use crate::models::automation::{
    AutomationDefinition, AutomationInput, AutomationRule, AutomationRunRecord, RunStatus,
    TriggerType,
};
use crate::models::now_iso8601;

use super::Database;

const MAX_RUNS_PER_AUTOMATION: i64 = 30;

impl Database {
    pub fn list_automations(&self) -> AppResult<Vec<AutomationRule>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, icon, color, enabled, sort_order, definition_json, created_at, updated_at
             FROM automations
             ORDER BY sort_order ASC, created_at ASC",
        )?;
        let rows = stmt.query_map([], map_rule_row)?;
        let mut rules = Vec::new();
        for row in rows {
            rules.push(row?);
        }
        Ok(rules)
    }

    pub fn get_automation(&self, id: &str) -> AppResult<Option<AutomationRule>> {
        self.conn
            .query_row(
                "SELECT id, name, icon, color, enabled, sort_order, definition_json, created_at, updated_at
                 FROM automations WHERE id = ?1",
                [id],
                map_rule_row,
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn list_enabled_automations_by_trigger(
        &self,
        trigger_type: &str,
    ) -> AppResult<Vec<AutomationRule>> {
        let target: TriggerType =
            serde_json::from_value(serde_json::Value::String(trigger_type.to_owned()))
                .map_err(|err| AppError::validation(err.to_string()))?;
        let mut stmt = self.conn.prepare(
            "SELECT id, name, icon, color, enabled, sort_order, definition_json, created_at, updated_at
             FROM automations
             WHERE enabled = 1
             ORDER BY sort_order ASC, created_at ASC",
        )?;
        let rows = stmt.query_map([], map_rule_row)?;
        let mut rules = Vec::new();
        for row in rows {
            let rule = row?;
            if rule.definition.has_enabled_trigger(target) {
                rules.push(rule);
            }
        }
        Ok(rules)
    }

    pub fn create_automation(&self, input: AutomationInput) -> AppResult<AutomationRule> {
        let id = uuid::Uuid::new_v4().to_string();
        let now = now_iso8601();
        let next_order: i64 = self.conn.query_row(
            "SELECT COALESCE(MAX(sort_order) + 1, 0) FROM automations",
            [],
            |row| row.get(0),
        )?;
        let definition_json = serde_json::to_string(&input.definition)
            .map_err(|err| AppError::internal(format!("Failed to serialize automation: {err}")))?;
        let trigger_type = input.definition.primary_trigger_type().as_str();
        let name = input.name.trim().to_owned();

        self.conn.execute(
            "INSERT INTO automations
                (id, name, icon, color, enabled, sort_order, trigger_type, definition_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                id,
                name,
                input.icon,
                input.color,
                i64::from(input.enabled),
                next_order,
                trigger_type,
                definition_json,
                now,
                now
            ],
        )?;

        Ok(AutomationRule {
            id,
            name,
            icon: input.icon,
            color: input.color,
            enabled: input.enabled,
            sort_order: next_order,
            definition: input.definition,
            created_at: now.clone(),
            updated_at: now,
        })
    }

    pub fn update_automation(
        &self,
        id: &str,
        input: AutomationInput,
    ) -> AppResult<Option<AutomationRule>> {
        let Some(existing) = self.get_automation(id)? else {
            return Ok(None);
        };
        let updated_at = now_iso8601();
        let definition_json = serde_json::to_string(&input.definition)
            .map_err(|err| AppError::internal(format!("Failed to serialize automation: {err}")))?;
        let trigger_type = input.definition.primary_trigger_type().as_str();
        let name = input.name.trim().to_owned();

        self.conn.execute(
            "UPDATE automations
             SET name = ?2, icon = ?3, color = ?4, enabled = ?5,
                 trigger_type = ?6, definition_json = ?7, updated_at = ?8
             WHERE id = ?1",
            params![
                id,
                name,
                input.icon,
                input.color,
                i64::from(input.enabled),
                trigger_type,
                definition_json,
                updated_at
            ],
        )?;

        Ok(Some(AutomationRule {
            id: existing.id,
            name,
            icon: input.icon,
            color: input.color,
            enabled: input.enabled,
            sort_order: existing.sort_order,
            definition: input.definition,
            created_at: existing.created_at,
            updated_at,
        }))
    }

    pub fn set_automation_enabled(&self, id: &str, enabled: bool) -> AppResult<bool> {
        let updated_at = now_iso8601();
        let changed = self.conn.execute(
            "UPDATE automations SET enabled = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, i64::from(enabled), updated_at],
        )?;
        Ok(changed > 0)
    }

    pub fn reorder_automations(&mut self, ordered_ids: &[String]) -> AppResult<()> {
        let tx = self.conn.transaction()?;
        for (index, id) in ordered_ids.iter().enumerate() {
            tx.execute(
                "UPDATE automations SET sort_order = ?2 WHERE id = ?1",
                params![id, index as i64],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn delete_automation(&self, id: &str) -> AppResult<bool> {
        let changed = self
            .conn
            .execute("DELETE FROM automations WHERE id = ?1", [id])?;
        Ok(changed > 0)
    }

    pub fn record_automation_run(&self, record: &AutomationRunRecord) -> AppResult<()> {
        let context_json = serde_json::to_string(&record.context)
            .map_err(|err| AppError::internal(format!("Failed to serialize context: {err}")))?;
        let trace_json = serde_json::to_string(&record.trace)
            .map_err(|err| AppError::internal(format!("Failed to serialize trace: {err}")))?;
        self.conn.execute(
            "INSERT INTO automation_runs
                (id, automation_id, trigger_type, status, dry_run, context_json, trace_json, error, started_at, finished_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                record.id,
                record.automation_id,
                record.trigger_type.as_str(),
                record.status.as_str(),
                i64::from(record.dry_run),
                context_json,
                trace_json,
                record.error,
                record.started_at,
                record.finished_at
            ],
        )?;
        self.conn.execute(
            "DELETE FROM automation_runs
             WHERE automation_id = ?1
               AND id NOT IN (
                   SELECT id FROM automation_runs
                   WHERE automation_id = ?1
                   ORDER BY started_at DESC
                   LIMIT ?2
               )",
            params![record.automation_id, MAX_RUNS_PER_AUTOMATION],
        )?;
        Ok(())
    }

    pub fn list_automation_runs(
        &self,
        automation_id: &str,
        limit: usize,
    ) -> AppResult<Vec<AutomationRunRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, automation_id, trigger_type, status, dry_run, context_json, trace_json, error, started_at, finished_at
             FROM automation_runs
             WHERE automation_id = ?1
             ORDER BY started_at DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![automation_id, limit as i64], |row| {
            let trigger_raw: String = row.get(2)?;
            let status_raw: String = row.get(3)?;
            let context_json: String = row.get(5)?;
            let trace_json: String = row.get(6)?;
            let trigger_type: TriggerType =
                serde_json::from_value(serde_json::Value::String(trigger_raw)).map_err(|err| {
                    rusqlite::Error::FromSqlConversionFailure(
                        2,
                        rusqlite::types::Type::Text,
                        Box::new(err),
                    )
                })?;
            let context = serde_json::from_str(&context_json).map_err(|err| {
                rusqlite::Error::FromSqlConversionFailure(
                    5,
                    rusqlite::types::Type::Text,
                    Box::new(err),
                )
            })?;
            let trace = serde_json::from_str(&trace_json).map_err(|err| {
                rusqlite::Error::FromSqlConversionFailure(
                    6,
                    rusqlite::types::Type::Text,
                    Box::new(err),
                )
            })?;
            Ok(AutomationRunRecord {
                id: row.get(0)?,
                automation_id: row.get(1)?,
                trigger_type,
                status: RunStatus::parse(&status_raw),
                dry_run: row.get::<_, i64>(4)? != 0,
                context,
                trace,
                error: row.get(7)?,
                started_at: row.get(8)?,
                finished_at: row.get(9)?,
            })
        })?;
        let mut records = Vec::new();
        for row in rows {
            records.push(row?);
        }
        Ok(records)
    }
}

fn map_rule_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<AutomationRule> {
    let definition_json: String = row.get(6)?;
    let definition: AutomationDefinition =
        serde_json::from_str(&definition_json).map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(6, rusqlite::types::Type::Text, Box::new(err))
        })?;
    Ok(AutomationRule {
        id: row.get(0)?,
        name: row.get(1)?,
        icon: row.get(2)?,
        color: row.get(3)?,
        enabled: row.get::<_, i64>(4)? != 0,
        sort_order: row.get(5)?,
        definition,
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
    })
}
