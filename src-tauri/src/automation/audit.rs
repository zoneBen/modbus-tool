use rusqlite::params;
use serde::{Deserialize, Serialize};
use ssh_automation::report::RunSummary;

use super::storage::{AutomationDb, now_ms};
use crate::tools::model::{ToolErrorDto, ToolResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostAuditRecord {
    pub id: i64,
    pub history_id: String,
    pub host_ip: String,
    pub host_code: String,
    pub task_name: String,
    pub step_index: i64,
    pub step_label: String,
    pub status: String,
    pub reason: String,
    pub stdout_tail: String,
    pub error: String,
    pub timestamp_ms: i64,
    pub log_file: String,
}

fn insert(connection: &rusqlite::Connection, record: &HostAuditRecord) -> ToolResult<()> {
    connection
        .execute(
            "INSERT INTO host_audit_records \
             (history_id, host_ip, host_code, task_name, step_index, step_label, status, \
              reason, stdout_tail, error, timestamp_ms, log_file) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                record.history_id,
                record.host_ip,
                record.host_code,
                record.task_name,
                record.step_index,
                record.step_label,
                record.status,
                record.reason,
                record.stdout_tail,
                record.error,
                record.timestamp_ms,
                record.log_file,
            ],
        )
        .map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?;
    Ok(())
}

/// Persist one audit record per host / task / step for a finished run.
pub fn record_run_audit(
    db: &AutomationDb,
    history_id: &str,
    summary: &RunSummary,
    finished_at_ms: i64,
) -> ToolResult<()> {
    let connection = db.lock();
    for host in &summary.hosts {
        let log_file = host.log_file.clone().unwrap_or_default();
        if host.tasks.is_empty() {
            insert(
                &connection,
                &HostAuditRecord {
                    id: 0,
                    history_id: history_id.to_owned(),
                    host_ip: host.ip.clone(),
                    host_code: host.code.clone(),
                    task_name: String::new(),
                    step_index: -1,
                    step_label: "host".to_owned(),
                    status: host.status.clone(),
                    reason: String::new(),
                    stdout_tail: String::new(),
                    error: host.error.clone().unwrap_or_default(),
                    timestamp_ms: finished_at_ms,
                    log_file: log_file.clone(),
                },
            )?;
            continue;
        }
        for task in &host.tasks {
            let steps = &task.steps;
            if steps.is_empty() {
                insert(
                    &connection,
                    &HostAuditRecord {
                        id: 0,
                        history_id: history_id.to_owned(),
                        host_ip: host.ip.clone(),
                        host_code: host.code.clone(),
                        task_name: task.name.clone(),
                        step_index: -1,
                        step_label: task.name.clone(),
                        status: task.status.clone(),
                        reason: task.reason.clone(),
                        stdout_tail: String::new(),
                        error: task.error.clone().unwrap_or_default(),
                        timestamp_ms: finished_at_ms,
                        log_file: log_file.clone(),
                    },
                )?;
            }
            for step in steps {
                insert(
                    &connection,
                    &HostAuditRecord {
                        id: 0,
                        history_id: history_id.to_owned(),
                        host_ip: host.ip.clone(),
                        host_code: host.code.clone(),
                        task_name: task.name.clone(),
                        step_index: step.index as i64,
                        step_label: step.label.clone(),
                        status: step.status.clone(),
                        reason: step.reason.clone(),
                        stdout_tail: step.stdout_tail.clone(),
                        error: step.error.clone().unwrap_or_default(),
                        timestamp_ms: if step.finished_at_ms > 0 {
                            step.finished_at_ms
                        } else {
                            finished_at_ms
                        },
                        log_file: log_file.clone(),
                    },
                )?;
            }
        }
    }
    Ok(())
}

pub fn record_stopped_audit(
    db: &AutomationDb,
    history_id: &str,
    selected_hosts: &[String],
    finished_at_ms: i64,
) -> ToolResult<()> {
    let connection = db.lock();
    for host in selected_hosts {
        insert(
            &connection,
            &HostAuditRecord {
                id: 0,
                history_id: history_id.to_owned(),
                host_ip: host.clone(),
                host_code: String::new(),
                task_name: String::new(),
                step_index: -1,
                step_label: "stop".to_owned(),
                status: "stopped".to_owned(),
                reason: "任务被用户停止".to_owned(),
                stdout_tail: String::new(),
                error: String::new(),
                timestamp_ms: finished_at_ms,
                log_file: String::new(),
            },
        )?;
    }
    Ok(())
}

pub fn list_audit(
    db: &AutomationDb,
    history_id: Option<&str>,
    host_ip: Option<&str>,
    limit: i64,
) -> ToolResult<Vec<HostAuditRecord>> {
    let connection = db.lock();
    let mut conditions = Vec::new();
    let mut values: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
    if let Some(history_id) = history_id.filter(|value| !value.is_empty()) {
        conditions.push("history_id = ?");
        values.push(Box::new(history_id.to_owned()));
    }
    if let Some(host_ip) = host_ip.filter(|value| !value.is_empty()) {
        conditions.push("host_ip = ?");
        values.push(Box::new(host_ip.to_owned()));
    }
    let where_clause = if conditions.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", conditions.join(" AND "))
    };
    let sql = format!(
        "SELECT id, history_id, host_ip, host_code, task_name, step_index, step_label, \
         status, reason, stdout_tail, error, timestamp_ms, log_file \
         FROM host_audit_records{where_clause} ORDER BY timestamp_ms ASC, id ASC LIMIT ?"
    );
    values.push(Box::new(limit.clamp(1, 5000)));
    let mut statement = connection
        .prepare(&sql)
        .map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?;
    let rows = statement
        .query_map(
            rusqlite::params_from_iter(values.iter().map(|value| value.as_ref())),
            |row| {
                Ok(HostAuditRecord {
                    id: row.get(0)?,
                    history_id: row.get(1)?,
                    host_ip: row.get(2)?,
                    host_code: row.get(3)?,
                    task_name: row.get(4)?,
                    step_index: row.get(5)?,
                    step_label: row.get(6)?,
                    status: row.get(7)?,
                    reason: row.get(8)?,
                    stdout_tail: row.get(9)?,
                    error: row.get(10)?,
                    timestamp_ms: row.get(11)?,
                    log_file: row.get(12)?,
                })
            },
        )
        .map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?;
    let mut records = Vec::new();
    for row in rows {
        records.push(row.map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?);
    }
    Ok(records)
}

pub fn delete_audit_for_history(db: &AutomationDb, history_id: &str) -> ToolResult<()> {
    let connection = db.lock();
    connection
        .execute(
            "DELETE FROM host_audit_records WHERE history_id = ?1",
            params![history_id],
        )
        .map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?;
    Ok(())
}

#[allow(dead_code)]
fn _now() -> i64 {
    now_ms()
}
