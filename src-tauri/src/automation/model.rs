use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ssh_automation::report::RunSummary;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationHostInput {
    #[serde(default)]
    pub profile_id: String,
    #[serde(default)]
    pub name: String,
    pub ip: String,
    #[serde(default = "default_port")]
    pub port: u16,
    pub username: String,
    #[serde(default = "default_auth")]
    pub auth: String,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub key_path: Option<String>,
    #[serde(default)]
    pub key_passphrase: Option<String>,
    #[serde(default)]
    pub code: String,
}

fn default_port() -> u16 {
    22
}

fn default_auth() -> String {
    "password".to_owned()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunTaskInput {
    pub task_code: String,
    pub md5: String,
    pub command: String,
    #[serde(default)]
    pub params: BTreeMap<String, String>,
    pub hosts: Vec<AutomationHostInput>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub project_name: Option<String>,
    #[serde(default)]
    pub project_soft: Option<String>,
    #[serde(default)]
    pub project_os: Option<String>,
    #[serde(default)]
    pub project_arch: Option<String>,
    #[serde(default)]
    pub dry_run: bool,
    #[serde(default)]
    pub verbose: bool,
    #[serde(default)]
    pub strict_vars: bool,
    #[serde(default = "default_true")]
    pub auto_become: bool,
    #[serde(default)]
    pub diff: bool,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub start_at: Option<usize>,
    #[serde(default)]
    pub concurrency: Option<usize>,
    #[serde(default)]
    pub serial: Option<usize>,
    #[serde(default)]
    pub serial_pause: Option<u64>,
    #[serde(default)]
    pub connect_timeout_secs: Option<u64>,
    #[serde(default)]
    pub upload_history: Option<bool>,
    #[serde(default)]
    pub server_url: Option<String>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectInput {
    pub name: String,
    #[serde(default)]
    pub soft: String,
    #[serde(default)]
    pub os: String,
    #[serde(default)]
    pub arch: String,
    #[serde(default)]
    pub hosts: Vec<AutomationHostInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectHostDto {
    #[serde(default)]
    pub profile_id: String,
    #[serde(default)]
    pub name: String,
    pub ip: String,
    pub port: u16,
    pub username: String,
    #[serde(default)]
    pub auth: String,
    #[serde(default)]
    pub key_path: String,
    #[serde(default)]
    pub code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectDto {
    pub id: String,
    pub name: String,
    pub soft: String,
    pub os: String,
    pub arch: String,
    pub created_at_ms: i64,
    pub hosts: Vec<ProjectHostDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnlineTaskDto {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub task_code: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub download_url: String,
    #[serde(default)]
    pub task_type: String,
    #[serde(default)]
    pub md5: String,
    #[serde(default)]
    pub created_at: i64,
    #[serde(default)]
    pub version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskVersionDto {
    pub id: String,
    pub task_code: String,
    pub name: String,
    pub author: String,
    pub download_url: String,
    pub task_type: String,
    pub md5: String,
    pub created_at: i64,
    pub version: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub local_path: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub local_version: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub remote_version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskGroupDto {
    pub task_code: String,
    pub name: String,
    pub versions: Vec<TaskVersionDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskListDto {
    pub groups: Vec<TaskGroupDto>,
    pub remote_error: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageInfoDto {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub task_code: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub download_url: String,
    #[serde(default)]
    pub task_type: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParamDto {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub code: String,
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enum_values: Option<String>,
    #[serde(default)]
    pub default: serde_json::Value,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<i64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandDto {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub task_file: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub params: Vec<ParamDto>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageSourceDto {
    #[serde(default)]
    pub info: PackageInfoDto,
    #[serde(default)]
    pub commands: Vec<CommandDto>,
    /// Task YAML / auxiliary files by relative path.
    #[serde(default)]
    pub files: BTreeMap<String, String>,
    #[serde(default)]
    pub info_text: String,
    #[serde(default)]
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_task_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_md5: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryDto {
    pub history_id: String,
    pub project_id: String,
    pub project_name: String,
    pub task_code: String,
    pub task_name: String,
    pub md5: String,
    pub command: String,
    pub params: serde_json::Value,
    pub output_log: String,
    pub selected_hosts: Vec<String>,
    pub status: String,
    pub started_at_ms: i64,
    pub finished_at_ms: i64,
    pub log_uploaded: bool,
    pub result: serde_json::Value,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationLogEvent {
    pub run_id: String,
    pub host: String,
    pub seq: u64,
    pub level: String,
    pub text: String,
    pub timestamp_ms: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostRunStateDto {
    pub host: String,
    pub state: String,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationStateEvent {
    pub run_id: String,
    pub status: String,
    pub hosts: Vec<HostRunStateDto>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationDoneEvent {
    pub run_id: String,
    pub status: String,
    pub history_id: String,
    pub result: RunSummary,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunInfoDto {
    pub run_id: String,
    pub status: String,
    pub task_code: String,
    pub md5: String,
    pub command: String,
    pub started_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OnlineTaskPage {
    #[serde(default)]
    pub data: Vec<OnlineTaskDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskSavedDto {
    pub task_code: String,
    pub md5: String,
    pub version: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryPageDto {
    pub data: Vec<HistoryDto>,
    pub total: i64,
    pub page: i64,
    pub size: i64,
}
