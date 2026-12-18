//! Task automation tools (projects, tasks, history/audit, run control).

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::automation::model::{AutomationHostInput, ProjectDto, ProjectHostDto, RunTaskInput};

use super::super::model::{AiUiContext, ToolFeature, ToolRisk};
use super::super::runtime::{AiRuntime, ToolCallCtx, error_message, load_secret};
use super::{ToolDef, optional_string, string_arg, to_value};

pub fn definitions() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "automation_projects_list",
            description: "List automation projects and their configured hosts (names, IPs, usernames; no passwords).",
            feature: ToolFeature::Automation,
            risk: ToolRisk::Read,
            schema: || json!({ "type": "object", "properties": {} }),
        },
        ToolDef {
            name: "automation_tasks_list",
            description: "List local automation task packages (and remote tasks when a server URL is configured).",
            feature: ToolFeature::Automation,
            risk: ToolRisk::Read,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "serverUrl": { "type": "string", "description": "Optional task server URL; defaults to settings" }
                    }
                })
            },
        },
        ToolDef {
            name: "automation_task_source",
            description: "Read a local task package source (info, commands and YAML files).",
            feature: ToolFeature::Automation,
            risk: ToolRisk::Read,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "taskCode": { "type": "string" },
                        "md5": { "type": "string" }
                    },
                    "required": ["taskCode", "md5"]
                })
            },
        },
        ToolDef {
            name: "automation_task_validate",
            description: "Validate an automation task YAML against the built-in Rust engine rules.",
            feature: ToolFeature::Automation,
            risk: ToolRisk::Read,
            schema: || {
                json!({
                    "type": "object",
                    "properties": { "yaml": { "type": "string" } },
                    "required": ["yaml"]
                })
            },
        },
        ToolDef {
            name: "automation_history_list",
            description: "List automation run history records.",
            feature: ToolFeature::Automation,
            risk: ToolRisk::Read,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "projectId": { "type": "string" },
                        "taskCode": { "type": "string" },
                        "page": { "type": "integer", "default": 1 },
                        "size": { "type": "integer", "default": 20 }
                    }
                })
            },
        },
        ToolDef {
            name: "automation_history_detail",
            description: "Get one automation history record including output log and structured result.",
            feature: ToolFeature::Automation,
            risk: ToolRisk::Read,
            schema: || {
                json!({
                    "type": "object",
                    "properties": { "historyId": { "type": "string" } },
                    "required": ["historyId"]
                })
            },
        },
        ToolDef {
            name: "automation_host_audit",
            description: "List per-host/per-step operation audit records of automation runs.",
            feature: ToolFeature::Automation,
            risk: ToolRisk::Read,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "historyId": { "type": "string" },
                        "hostIp": { "type": "string" },
                        "limit": { "type": "integer", "default": 200 }
                    }
                })
            },
        },
        ToolDef {
            name: "automation_run",
            description: "Run an installed local task package against a project's configured hosts. Credentials for project hosts are loaded from the local SecretStore; never ask for passwords. Requires confirmation.",
            feature: ToolFeature::Automation,
            risk: ToolRisk::Sensitive,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "projectId": { "type": "string" },
                        "projectName": { "type": "string" },
                        "taskCode": { "type": "string" },
                        "md5": { "type": "string" },
                        "command": { "type": "string" },
                        "params": { "type": "object", "additionalProperties": { "type": "string" } },
                        "hostNames": { "type": "array", "items": { "type": "string" }, "description": "Empty = all project hosts" },
                        "dryRun": { "type": "boolean", "default": false },
                        "verbose": { "type": "boolean", "default": false },
                        "autoBecome": { "type": "boolean", "default": true },
                        "diff": { "type": "boolean", "default": false },
                        "concurrency": { "type": "integer" },
                        "serial": { "type": "integer" },
                        "uploadHistory": { "type": "boolean", "default": false },
                        "serverUrl": { "type": "string" }
                    },
                    "required": ["taskCode", "md5"]
                })
            },
        },
        ToolDef {
            name: "automation_stop",
            description: "Stop a running automation task.",
            feature: ToolFeature::Automation,
            risk: ToolRisk::Write,
            schema: || {
                json!({
                    "type": "object",
                    "properties": { "runId": { "type": "string" } },
                    "required": ["runId"]
                })
            },
        },
        ToolDef {
            name: "automation_runs_list",
            description: "List currently running automation tasks.",
            feature: ToolFeature::Automation,
            risk: ToolRisk::Read,
            schema: || json!({ "type": "object", "properties": {} }),
        },
    ]
}

pub async fn dispatch(
    runtime: &AiRuntime,
    ctx: &ToolCallCtx<'_>,
    name: &str,
    args: Value,
) -> Option<Result<Value, String>> {
    let result = match name {
        "automation_projects_list" => match runtime.automation.projects_list() {
            Ok(projects) => to_value(&projects),
            Err(error) => Err(error_message(error)),
        },
        "automation_tasks_list" => {
            let url = optional_string(&args, "serverUrl")
                .or_else(|| ctx.inventory.automation_server_url.clone())
                .unwrap_or_default();
            let list = runtime.automation.tasks_list(&url).await;
            to_value(&list)
        }
        "automation_task_source" => {
            let task_code = match string_arg(&args, "taskCode") {
                Ok(value) => value,
                Err(error) => return Some(Err(error)),
            };
            let md5 = match string_arg(&args, "md5") {
                Ok(value) => value,
                Err(error) => return Some(Err(error)),
            };
            match runtime.automation.task_load_source(&task_code, &md5) {
                Ok(source) => to_value(&source),
                Err(error) => Err(error_message(error)),
            }
        }
        "automation_task_validate" => {
            let yaml = match string_arg(&args, "yaml") {
                Ok(value) => value,
                Err(error) => return Some(Err(error)),
            };
            match runtime.automation.task_validate(&yaml) {
                Ok(()) => Ok(json!({ "valid": true })),
                Err(error) => Err(error_message(error)),
            }
        }
        "automation_history_list" => {
            let project_id = optional_string(&args, "projectId");
            let task_code = optional_string(&args, "taskCode");
            let page = args.get("page").and_then(Value::as_i64).unwrap_or(1).max(1);
            let size = args
                .get("size")
                .and_then(Value::as_i64)
                .unwrap_or(20)
                .clamp(1, 100);
            match runtime.automation.history_list(
                project_id.as_deref(),
                task_code.as_deref(),
                page,
                size,
            ) {
                Ok((data, total)) => Ok(json!({
                    "data": data,
                    "total": total,
                    "page": page,
                    "size": size,
                })),
                Err(error) => Err(error_message(error)),
            }
        }
        "automation_history_detail" => {
            let history_id = match string_arg(&args, "historyId") {
                Ok(value) => value,
                Err(error) => return Some(Err(error)),
            };
            match runtime.automation.history_detail(&history_id) {
                Ok(record) => to_value(&record),
                Err(error) => Err(error_message(error)),
            }
        }
        "automation_host_audit" => {
            let history_id = optional_string(&args, "historyId");
            let host_ip = optional_string(&args, "hostIp");
            let limit = args
                .get("limit")
                .and_then(Value::as_i64)
                .unwrap_or(200)
                .clamp(1, 2000);
            match runtime.automation.host_audit_list(
                history_id.as_deref(),
                host_ip.as_deref(),
                Some(limit),
            ) {
                Ok(records) => to_value(&records),
                Err(error) => Err(error_message(error)),
            }
        }
        "automation_run" => automation_run(runtime, ctx, args).await,
        "automation_stop" => {
            let run_id = match string_arg(&args, "runId") {
                Ok(value) => value,
                Err(error) => return Some(Err(error)),
            };
            match runtime.automation.stop_run(&run_id) {
                Ok(()) => Ok(json!({ "runId": run_id, "stopped": true })),
                Err(error) => Err(error_message(error)),
            }
        }
        "automation_runs_list" => to_value(&runtime.automation.runs_list()),
        _ => return None,
    };
    Some(result)
}

fn build_host_input(
    runtime: &AiRuntime,
    inventory: &AiUiContext,
    host: &ProjectHostDto,
    project_name: &str,
) -> Result<AutomationHostInput, String> {
    let profile_id = host.profile_id.trim().to_owned();
    if profile_id.is_empty() {
        return Err(format!(
            "项目“{project_name}”的主机“{}”（{}）没有关联的 SSH/凭据配置，请先在项目主机中选择或保存凭据。",
            host.name, host.ip
        ));
    }
    let is_key = host.auth.eq_ignore_ascii_case("key");
    let password = if is_key {
        None
    } else {
        let keys = [
            format!("ssh:{profile_id}:password"),
            format!("automation:host:{profile_id}:password"),
        ];
        Some(
            keys.iter()
                .find_map(|key| load_secret(runtime, key))
                .ok_or_else(|| {
                    format!(
                        "主机“{}”（{}）未保存密码，无法执行自动化任务。请在 SSH/项目主机配置中保存凭据。",
                        host.name, host.ip
                    )
                })?,
        )
    };
    let key_passphrase = if is_key {
        [
            format!("ssh:{profile_id}:passphrase"),
            format!("automation:host:{profile_id}:passphrase"),
        ]
        .iter()
        .find_map(|key| load_secret(runtime, key))
    } else {
        None
    };
    let key_path = if is_key {
        let value = if !host.key_path.trim().is_empty() {
            host.key_path.trim().to_owned()
        } else {
            inventory
                .ssh_profiles
                .iter()
                .find(|profile| profile.id == profile_id)
                .map(|profile| profile.key_path.trim().to_owned())
                .filter(|path| !path.is_empty())
                .ok_or_else(|| {
                    format!(
                        "主机“{}”（{}）使用密钥认证但没有私钥路径。",
                        host.name, host.ip
                    )
                })?
        };
        Some(value)
    } else {
        None
    };
    Ok(AutomationHostInput {
        profile_id,
        name: if host.name.trim().is_empty() {
            host.ip.clone()
        } else {
            host.name.trim().to_owned()
        },
        ip: host.ip.trim().to_owned(),
        port: host.port,
        username: host.username.trim().to_owned(),
        auth: if is_key {
            "key".to_owned()
        } else {
            "password".to_owned()
        },
        password,
        key_path,
        key_passphrase,
        code: if host.code.trim().is_empty() {
            "888888".to_owned()
        } else {
            host.code.trim().to_owned()
        },
    })
}

fn resolve_project(runtime: &AiRuntime, args: &Value) -> Result<ProjectDto, String> {
    let projects = runtime.automation.projects_list().map_err(error_message)?;
    let project_id = optional_string(args, "projectId");
    let project_name = optional_string(args, "projectName");
    if project_id.is_none() && project_name.is_none() {
        let names = projects
            .iter()
            .map(|project| project.name.as_str())
            .collect::<Vec<_>>()
            .join("、");
        return Err(format!(
            "请指定 projectId 或 projectName。可用项目：{}",
            if names.is_empty() {
                "（暂无）"
            } else {
                &names
            }
        ));
    }
    let matched = projects
        .into_iter()
        .find(|project| {
            project_id
                .as_deref()
                .map(|id| project.id == id || project.name == id)
                .unwrap_or(false)
                || project_name
                    .as_deref()
                    .map(|name| project.name.eq_ignore_ascii_case(name))
                    .unwrap_or(false)
        })
        .ok_or_else(|| {
            format!(
                "未找到自动化项目（projectId={:?}, projectName={:?}）。请先调用 automation_projects_list 查看。",
                project_id, project_name
            )
        })?;
    Ok(matched)
}

fn string_map(args: &Value) -> BTreeMap<String, String> {
    args.get("params")
        .and_then(Value::as_object)
        .map(|object| {
            object
                .iter()
                .map(|(key, value)| {
                    let text = match value {
                        Value::String(text) => text.clone(),
                        other => other.to_string(),
                    };
                    (key.clone(), text)
                })
                .collect()
        })
        .unwrap_or_default()
}

async fn automation_run(
    runtime: &AiRuntime,
    ctx: &ToolCallCtx<'_>,
    args: Value,
) -> Result<Value, String> {
    let project = resolve_project(runtime, &args)?;
    let task_code = string_arg(&args, "taskCode")?;
    let md5 = string_arg(&args, "md5")?;
    let requested_hosts: Vec<String> = args
        .get("hostNames")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(|value| value.trim().to_lowercase())
                .filter(|value| !value.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let selected: Vec<&ProjectHostDto> = project
        .hosts
        .iter()
        .filter(|host| {
            requested_hosts.is_empty()
                || requested_hosts.iter().any(|wanted| {
                    host.name.to_lowercase() == *wanted
                        || host.ip.to_lowercase() == *wanted
                        || host.profile_id.to_lowercase() == *wanted
                })
        })
        .collect();
    if selected.is_empty() {
        let names = project
            .hosts
            .iter()
            .map(|host| format!("{} ({})", host.name, host.ip))
            .collect::<Vec<_>>()
            .join("、");
        return Err(format!(
            "项目“{}”中没有匹配的主机。可用主机：{}",
            project.name,
            if names.is_empty() {
                "（暂无）"
            } else {
                &names
            }
        ));
    }
    let mut hosts = Vec::with_capacity(selected.len());
    for host in selected {
        hosts.push(build_host_input(
            runtime,
            ctx.inventory,
            host,
            &project.name,
        )?);
    }
    let host_ips: Vec<String> = hosts.iter().map(|host| host.ip.clone()).collect();
    let server_url =
        optional_string(&args, "serverUrl").or_else(|| ctx.inventory.automation_server_url.clone());
    let input = RunTaskInput {
        task_code,
        md5,
        command: args
            .get("command")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_owned(),
        params: string_map(&args),
        hosts,
        project_id: Some(project.id.clone()),
        project_name: Some(project.name.clone()),
        project_soft: Some(project.soft.clone()),
        project_os: Some(project.os.clone()),
        project_arch: Some(project.arch.clone()),
        dry_run: args.get("dryRun").and_then(Value::as_bool).unwrap_or(false),
        verbose: args
            .get("verbose")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        strict_vars: false,
        auto_become: args
            .get("autoBecome")
            .and_then(Value::as_bool)
            .unwrap_or(true),
        diff: args.get("diff").and_then(Value::as_bool).unwrap_or(false),
        tags: Vec::new(),
        start_at: None,
        concurrency: args
            .get("concurrency")
            .and_then(Value::as_u64)
            .map(|value| value as usize),
        serial: args
            .get("serial")
            .and_then(Value::as_u64)
            .map(|value| value as usize),
        serial_pause: args.get("serialPause").and_then(Value::as_u64),
        connect_timeout_secs: args.get("connectTimeoutSecs").and_then(Value::as_u64),
        upload_history: Some(
            args.get("uploadHistory")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        ),
        server_url,
    };
    match runtime.automation.start_run(input).await {
        Ok(info) => Ok(json!({
            "runId": info.run_id,
            "status": info.status,
            "taskCode": info.task_code,
            "md5": info.md5,
            "project": project.name,
            "hosts": host_ips,
        })),
        Err(error) => Err(error_message(error)),
    }
}
