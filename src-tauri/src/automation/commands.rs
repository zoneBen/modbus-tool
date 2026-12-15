use std::collections::BTreeMap;
use std::sync::Arc;

use tauri::State;

use super::audit::HostAuditRecord;
use super::manager::AutomationManager;
use super::model::{
    HistoryDto, HistoryPageDto, PackageSourceDto, ProjectDto, ProjectInput, RunInfoDto,
    RunTaskInput, TaskListDto, TaskSavedDto,
};
use crate::tools::model::ToolResult;

type Manager<'a> = State<'a, Arc<AutomationManager>>;

fn saved(value: (String, String, String, String)) -> TaskSavedDto {
    TaskSavedDto {
        task_code: value.0,
        md5: value.1,
        version: value.2,
        name: value.3,
    }
}

#[tauri::command]
pub async fn automation_tasks_list(
    state: Manager<'_>,
    server_url: String,
) -> ToolResult<TaskListDto> {
    Ok(state.tasks_list(&server_url).await)
}

#[tauri::command]
pub async fn automation_task_download(
    state: Manager<'_>,
    server_url: String,
    task_code: String,
    md5: Option<String>,
) -> ToolResult<TaskSavedDto> {
    state
        .task_download_async(&server_url, &task_code, md5.as_deref())
        .await
        .map(saved)
}

#[tauri::command]
pub fn automation_task_delete_local(
    state: Manager<'_>,
    task_code: String,
    md5: String,
) -> ToolResult<()> {
    state.task_delete_local(&task_code, &md5)
}

#[tauri::command]
pub fn automation_task_import_zip(
    state: Manager<'_>,
    zip_path: String,
) -> ToolResult<TaskSavedDto> {
    state.task_import_zip(&zip_path).map(saved)
}

#[tauri::command]
pub fn automation_task_export_zip(
    state: Manager<'_>,
    task_code: String,
    md5: String,
    zip_path: String,
) -> ToolResult<()> {
    state.task_export_zip(&task_code, &md5, &zip_path)
}

#[tauri::command]
pub fn automation_task_validate(state: Manager<'_>, yaml: String) -> ToolResult<()> {
    let _ = state;
    state.task_validate(&yaml)
}

#[tauri::command]
pub fn automation_task_load_source(
    state: Manager<'_>,
    task_code: String,
    md5: String,
) -> ToolResult<PackageSourceDto> {
    state.task_load_source(&task_code, &md5)
}

#[tauri::command]
pub fn automation_task_save(
    state: Manager<'_>,
    source: PackageSourceDto,
) -> ToolResult<TaskSavedDto> {
    state.task_save(source).map(saved)
}

#[tauri::command]
pub fn automation_task_package_text(
    state: Manager<'_>,
    task_code: String,
    md5: String,
) -> ToolResult<String> {
    state.task_package_text(&task_code, &md5)
}

#[tauri::command]
pub async fn automation_announcements(
    state: Manager<'_>,
    server_url: String,
) -> ToolResult<serde_json::Value> {
    state.announcements(&server_url).await
}

#[tauri::command]
pub fn automation_projects_list(state: Manager<'_>) -> ToolResult<Vec<ProjectDto>> {
    state.projects_list()
}

#[tauri::command]
pub fn automation_project_create(
    state: Manager<'_>,
    input: ProjectInput,
) -> ToolResult<ProjectDto> {
    state.project_create(input)
}

#[tauri::command]
pub fn automation_project_update(
    state: Manager<'_>,
    id: String,
    input: ProjectInput,
) -> ToolResult<ProjectDto> {
    state.project_update(&id, input)
}

#[tauri::command]
pub fn automation_project_delete(state: Manager<'_>, id: String) -> ToolResult<()> {
    state.project_delete(&id)
}

#[tauri::command]
pub fn automation_history_list(
    state: Manager<'_>,
    project_id: Option<String>,
    task_code: Option<String>,
    page: Option<i64>,
    size: Option<i64>,
) -> ToolResult<HistoryPageDto> {
    let page = page.unwrap_or(1);
    let size = size.unwrap_or(20);
    let (data, total) =
        state.history_list(project_id.as_deref(), task_code.as_deref(), page, size)?;
    Ok(HistoryPageDto {
        data,
        total,
        page,
        size,
    })
}

#[tauri::command]
pub fn automation_history_detail(state: Manager<'_>, history_id: String) -> ToolResult<HistoryDto> {
    state.history_detail(&history_id)
}

#[tauri::command]
pub fn automation_history_delete(state: Manager<'_>, history_id: String) -> ToolResult<()> {
    state.history_delete(&history_id)
}

#[tauri::command]
pub fn automation_history_host_logs(
    state: Manager<'_>,
    history_id: String,
) -> ToolResult<BTreeMap<String, String>> {
    state.history_host_logs(&history_id)
}

#[tauri::command]
pub fn automation_history_export_package(
    state: Manager<'_>,
    history_id: String,
    zip_path: String,
) -> ToolResult<()> {
    state.history_export_package(&history_id, &zip_path)
}

#[tauri::command]
pub fn automation_host_audit(
    state: Manager<'_>,
    history_id: Option<String>,
    host_ip: Option<String>,
    limit: Option<i64>,
) -> ToolResult<Vec<HostAuditRecord>> {
    state.host_audit_list(history_id.as_deref(), host_ip.as_deref(), limit)
}

#[tauri::command]
pub async fn automation_history_retry_upload(
    state: Manager<'_>,
    history_id: String,
    server_url: String,
) -> ToolResult<()> {
    state.history_retry_upload(&history_id, &server_url).await
}

#[tauri::command]
pub async fn automation_run(state: Manager<'_>, input: RunTaskInput) -> ToolResult<RunInfoDto> {
    state.start_run(input).await
}

#[tauri::command]
pub fn automation_stop(state: Manager<'_>, run_id: String) -> ToolResult<()> {
    state.stop_run(&run_id)
}

#[tauri::command]
pub fn automation_runs_list(state: Manager<'_>) -> Vec<RunInfoDto> {
    state.runs_list()
}
