use rusqlite::params;
use uuid::Uuid;

use super::model::{ProjectDto, ProjectHostDto, ProjectInput};
use super::storage::{AutomationDb, now_ms};
use crate::tools::model::{ToolErrorDto, ToolResult};

fn load_hosts(db: &AutomationDb, project_id: &str) -> ToolResult<Vec<ProjectHostDto>> {
    let connection = db.lock();
    let mut statement = connection
        .prepare(
            "SELECT profile_id, name, ip, port, username, auth, key_path, code \
             FROM project_hosts WHERE project_id = ?1 ORDER BY id",
        )
        .map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?;
    let rows = statement
        .query_map(params![project_id], |row| {
            Ok(ProjectHostDto {
                profile_id: row.get(0)?,
                name: row.get(1)?,
                ip: row.get(2)?,
                port: row.get::<_, i64>(3)? as u16,
                username: row.get(4)?,
                auth: row.get(5)?,
                key_path: row.get(6)?,
                code: row.get(7)?,
            })
        })
        .map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?;
    let mut hosts = Vec::new();
    for row in rows {
        hosts.push(row.map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?);
    }
    Ok(hosts)
}

pub fn list_projects(db: &AutomationDb) -> ToolResult<Vec<ProjectDto>> {
    let rows: Vec<(String, String, String, String, String, i64)> = {
        let connection = db.lock();
        let mut statement = connection
            .prepare(
                "SELECT id, name, soft, os, arch, created_at_ms FROM projects \
                 ORDER BY created_at_ms DESC",
            )
            .map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?;
        let mapped = statement
            .query_map([], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            })
            .map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?;
        let mut rows = Vec::new();
        for row in mapped {
            rows.push(row.map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?);
        }
        rows
    };
    let mut projects = Vec::new();
    for (id, name, soft, os, arch, created_at_ms) in rows {
        let hosts = load_hosts(db, &id)?;
        projects.push(ProjectDto {
            id,
            name,
            soft,
            os,
            arch,
            created_at_ms,
            hosts,
        });
    }
    Ok(projects)
}

pub fn get_project(db: &AutomationDb, id: &str) -> ToolResult<Option<ProjectDto>> {
    let row: Option<(String, String, String, String, String, i64)> = {
        let connection = db.lock();
        let mut statement = connection
            .prepare("SELECT id, name, soft, os, arch, created_at_ms FROM projects WHERE id = ?1")
            .map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?;
        statement
            .query_row(params![id], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            })
            .ok()
    };
    let Some((id, name, soft, os, arch, created_at_ms)) = row else {
        return Ok(None);
    };
    let hosts = load_hosts(db, &id)?;
    Ok(Some(ProjectDto {
        id,
        name,
        soft,
        os,
        arch,
        created_at_ms,
        hosts,
    }))
}

fn validate_project(input: &ProjectInput) -> ToolResult<()> {
    if input.name.trim().is_empty() {
        return Err(ToolErrorDto::new("validationFailed", "项目名称不能为空"));
    }
    for host in &input.hosts {
        if host.ip.trim().is_empty() || host.username.trim().is_empty() {
            return Err(ToolErrorDto::new(
                "validationFailed",
                "项目主机必须包含 IP 和用户名",
            ));
        }
    }
    Ok(())
}

fn insert_hosts(
    transaction: &rusqlite::Transaction<'_>,
    project_id: &str,
    input: &ProjectInput,
) -> ToolResult<()> {
    let mut statement = transaction
        .prepare(
            "INSERT INTO project_hosts \
             (project_id, profile_id, name, ip, port, username, auth, key_path, code) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        )
        .map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?;
    for host in &input.hosts {
        statement
            .execute(params![
                project_id,
                host.profile_id,
                host.name,
                host.ip.trim(),
                if host.port == 0 { 22 } else { host.port },
                host.username.trim(),
                if host.auth.is_empty() {
                    "password"
                } else {
                    host.auth.as_str()
                },
                host.key_path.clone().unwrap_or_default(),
                host.code
            ])
            .map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?;
    }
    Ok(())
}

pub fn create_project(db: &AutomationDb, input: ProjectInput) -> ToolResult<ProjectDto> {
    validate_project(&input)?;
    let id = Uuid::new_v4().to_string();
    let created_at_ms = now_ms();
    {
        let mut connection = db.lock();
        let transaction = connection
            .transaction()
            .map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?;
        transaction
            .execute(
                "INSERT INTO projects (id, name, soft, os, arch, created_at_ms) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    id,
                    input.name.trim(),
                    input.soft.trim(),
                    input.os.trim(),
                    input.arch.trim(),
                    created_at_ms
                ],
            )
            .map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?;
        insert_hosts(&transaction, &id, &input)?;
        transaction
            .commit()
            .map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?;
    }
    Ok(ProjectDto {
        id,
        name: input.name.trim().to_owned(),
        soft: input.soft.trim().to_owned(),
        os: input.os.trim().to_owned(),
        arch: input.arch.trim().to_owned(),
        created_at_ms,
        hosts: input
            .hosts
            .into_iter()
            .map(|host| ProjectHostDto {
                profile_id: host.profile_id,
                name: host.name,
                ip: host.ip.trim().to_owned(),
                port: if host.port == 0 { 22 } else { host.port },
                username: host.username.trim().to_owned(),
                auth: if host.auth.is_empty() {
                    "password".to_owned()
                } else {
                    host.auth
                },
                key_path: host.key_path.unwrap_or_default(),
                code: host.code,
            })
            .collect(),
    })
}

pub fn update_project(db: &AutomationDb, id: &str, input: ProjectInput) -> ToolResult<ProjectDto> {
    validate_project(&input)?;
    if get_project(db, id)?.is_none() {
        return Err(ToolErrorDto::new("notFound", "项目不存在"));
    }
    {
        let mut connection = db.lock();
        let transaction = connection
            .transaction()
            .map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?;
        transaction
            .execute(
                "UPDATE projects SET name = ?2, soft = ?3, os = ?4, arch = ?5 WHERE id = ?1",
                params![
                    id,
                    input.name.trim(),
                    input.soft.trim(),
                    input.os.trim(),
                    input.arch.trim()
                ],
            )
            .map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?;
        transaction
            .execute(
                "DELETE FROM project_hosts WHERE project_id = ?1",
                params![id],
            )
            .map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?;
        insert_hosts(&transaction, id, &input)?;
        transaction
            .commit()
            .map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?;
    }
    get_project(db, id)?.ok_or_else(|| ToolErrorDto::new("notFound", "项目不存在"))
}

pub fn delete_project(db: &AutomationDb, id: &str) -> ToolResult<()> {
    let connection = db.lock();
    let transaction = connection
        .unchecked_transaction()
        .map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?;
    transaction
        .execute(
            "DELETE FROM project_hosts WHERE project_id = ?1",
            params![id],
        )
        .map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?;
    transaction
        .execute("DELETE FROM projects WHERE id = ?1", params![id])
        .map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?;
    transaction
        .commit()
        .map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?;
    Ok(())
}
