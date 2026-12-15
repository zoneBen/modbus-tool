use std::fs;
use std::io::{Read, Write};
use std::path::Path;

use rusqlite::params;
use serde_json::json;

use super::model::{HistoryDto, ProjectDto};
use super::storage::AutomationDb;
use crate::tools::model::{ToolErrorDto, ToolResult};

pub struct NewHistory<'a> {
    pub history_id: &'a str,
    pub project_id: &'a str,
    pub project_name: &'a str,
    pub task_code: &'a str,
    pub task_name: &'a str,
    pub md5: &'a str,
    pub command: &'a str,
    pub params_json: &'a str,
    pub output_log: &'a str,
    pub selected_hosts_json: &'a str,
    pub status: &'a str,
    pub started_at_ms: i64,
    pub finished_at_ms: i64,
    pub result_json: &'a str,
}

pub fn insert_history(db: &AutomationDb, record: &NewHistory<'_>) -> ToolResult<()> {
    let connection = db.lock();
    connection
        .execute(
            "INSERT OR REPLACE INTO history_records \
             (history_id, project_id, project_name, task_code, task_name, md5, command, \
              params_json, output_log, selected_hosts_json, status, started_at_ms, \
              finished_at_ms, log_uploaded, result_json) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, 0, ?14)",
            params![
                record.history_id,
                record.project_id,
                record.project_name,
                record.task_code,
                record.task_name,
                record.md5,
                record.command,
                record.params_json,
                record.output_log,
                record.selected_hosts_json,
                record.status,
                record.started_at_ms,
                record.finished_at_ms,
                record.result_json,
            ],
        )
        .map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?;
    Ok(())
}

fn row_to_dto(row: &rusqlite::Row<'_>) -> rusqlite::Result<HistoryDto> {
    let params_json: String = row.get(7)?;
    let selected_hosts_json: String = row.get(9)?;
    let result_json: String = row.get(13)?;
    Ok(HistoryDto {
        history_id: row.get(0)?,
        project_id: row.get(1)?,
        project_name: row.get(2)?,
        task_code: row.get(3)?,
        task_name: row.get(4)?,
        md5: row.get(5)?,
        command: row.get(6)?,
        params: serde_json::from_str(&params_json).unwrap_or_else(|_| json!({})),
        output_log: row.get(8)?,
        selected_hosts: serde_json::from_str(&selected_hosts_json).unwrap_or_default(),
        status: row.get(10)?,
        started_at_ms: row.get(11)?,
        finished_at_ms: row.get(12)?,
        log_uploaded: row.get::<_, i64>(14)? != 0,
        result: serde_json::from_str(&result_json).unwrap_or_else(|_| json!({})),
    })
}

pub fn list_history(
    db: &AutomationDb,
    project_id: Option<&str>,
    task_code: Option<&str>,
    page: i64,
    size: i64,
) -> ToolResult<(Vec<HistoryDto>, i64)> {
    let page = page.max(1);
    let size = size.clamp(1, 100);
    let offset = (page - 1) * size;
    let connection = db.lock();
    let mut conditions = Vec::new();
    let mut values: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
    if let Some(project_id) = project_id.filter(|value| !value.is_empty()) {
        conditions.push("project_id = ?");
        values.push(Box::new(project_id.to_owned()));
    }
    if let Some(task_code) = task_code.filter(|value| !value.is_empty()) {
        conditions.push("task_code = ?");
        values.push(Box::new(task_code.to_owned()));
    }
    let where_clause = if conditions.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", conditions.join(" AND "))
    };
    let count_sql = format!("SELECT COUNT(*) FROM history_records{where_clause}");
    let total: i64 = connection
        .query_row(
            &count_sql,
            rusqlite::params_from_iter(values.iter().map(|value| value.as_ref())),
            |row| row.get(0),
        )
        .map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?;

    let list_sql = format!(
        "SELECT history_id, project_id, project_name, task_code, task_name, md5, command, \
         params_json, output_log, selected_hosts_json, status, started_at_ms, finished_at_ms, \
         result_json, log_uploaded FROM history_records{where_clause} \
         ORDER BY started_at_ms DESC LIMIT ? OFFSET ?"
    );
    values.push(Box::new(size));
    values.push(Box::new(offset));
    let mut statement = connection
        .prepare(&list_sql)
        .map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?;
    let rows = statement
        .query_map(
            rusqlite::params_from_iter(values.iter().map(|value| value.as_ref())),
            row_to_dto,
        )
        .map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?;
    let mut records = Vec::new();
    for row in rows {
        records.push(row.map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?);
    }
    Ok((records, total))
}

pub fn get_history(db: &AutomationDb, history_id: &str) -> ToolResult<Option<HistoryDto>> {
    let connection = db.lock();
    let mut statement = connection
        .prepare(
            "SELECT history_id, project_id, project_name, task_code, task_name, md5, command, \
             params_json, output_log, selected_hosts_json, status, started_at_ms, finished_at_ms, \
             result_json, log_uploaded FROM history_records WHERE history_id = ?1",
        )
        .map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?;
    let mut rows = statement
        .query_map(params![history_id], row_to_dto)
        .map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?;
    match rows.next() {
        Some(row) => Ok(Some(row.map_err(|error| {
            ToolErrorDto::new("automationDb", error.to_string())
        })?)),
        None => Ok(None),
    }
}

pub fn delete_history(db: &AutomationDb, history_id: &str) -> ToolResult<()> {
    let connection = db.lock();
    connection
        .execute(
            "DELETE FROM history_records WHERE history_id = ?1",
            params![history_id],
        )
        .map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?;
    Ok(())
}

pub fn mark_uploaded(db: &AutomationDb, history_id: &str, uploaded: bool) -> ToolResult<()> {
    let connection = db.lock();
    connection
        .execute(
            "UPDATE history_records SET log_uploaded = ?2 WHERE history_id = ?1",
            params![history_id, if uploaded { 1 } else { 0 }],
        )
        .map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?;
    Ok(())
}

pub fn collect_output_log(run_dir: &Path) -> String {
    let log_dir = run_dir.join("log");
    let Ok(entries) = fs::read_dir(&log_dir) else {
        return String::new();
    };
    let mut files: Vec<_> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .collect();
    files.sort();
    let mut chunks = Vec::new();
    for path in files {
        if let Ok(content) = fs::read_to_string(&path) {
            chunks.push(format!(
                "===== {} =====\n{}",
                path.file_name().unwrap_or_default().to_string_lossy(),
                content
            ));
        }
    }
    chunks.join("\n")
}

fn write_zip_file(
    writer: &mut zip::ZipWriter<std::io::Cursor<Vec<u8>>>,
    name: &str,
    bytes: &[u8],
    options: zip::write::SimpleFileOptions,
) -> ToolResult<()> {
    writer
        .start_file(name, options)
        .map_err(|error| ToolErrorDto::new("zipWrite", error.to_string()))?;
    writer
        .write_all(bytes)
        .map_err(|error| ToolErrorDto::new("zipWrite", error.to_string()))
}

/// Build the assistant-compatible complete history package.
pub fn build_history_package(
    run_dir: &Path,
    record: &HistoryDto,
    project: Option<&ProjectDto>,
) -> ToolResult<Vec<u8>> {
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);

    if let Some(project) = project {
        let project_json = serde_json::to_vec_pretty(project)
            .map_err(|error| ToolErrorDto::new("zipWrite", error.to_string()))?;
        write_zip_file(&mut writer, "project.json", &project_json, options)?;
    }

    let meta = json!({
        "history_id": record.history_id,
        "task_code": record.task_code,
        "md5": record.md5,
        "command": record.command,
        "project_id": record.project_id,
        "status": record.status,
        "started_at": record.started_at_ms,
        "finished_at": record.finished_at_ms,
        "selected_ips": record.selected_hosts,
    });
    let meta_bytes = serde_json::to_vec_pretty(&meta)
        .map_err(|error| ToolErrorDto::new("zipWrite", error.to_string()))?;
    write_zip_file(&mut writer, "meta.json", &meta_bytes, options)?;
    write_zip_file(
        &mut writer,
        "output.log",
        record.output_log.as_bytes(),
        options,
    )?;

    let log_dir = run_dir.join("log");
    if log_dir.exists() {
        for entry in fs::read_dir(&log_dir)
            .map_err(|error| ToolErrorDto::new("zipWrite", error.to_string()))?
            .flatten()
        {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let mut file = fs::File::open(&path)
                .map_err(|error| ToolErrorDto::new("zipWrite", error.to_string()))?;
            let mut buffer = Vec::new();
            file.read_to_end(&mut buffer)
                .map_err(|error| ToolErrorDto::new("zipWrite", error.to_string()))?;
            let name = format!(
                "logs/log/{}",
                path.file_name().unwrap_or_default().to_string_lossy()
            );
            write_zip_file(&mut writer, &name, &buffer, options)?;
        }
    }

    let cursor = writer
        .finish()
        .map_err(|error| ToolErrorDto::new("zipWrite", error.to_string()))?;
    Ok(cursor.into_inner())
}
