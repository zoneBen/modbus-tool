//! Task automation tools (projects, tasks, history/audit, run control).

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::automation::model::{
    AutomationHostInput, AutomationTasksChangedEvent, CommandDto, PackageInfoDto, PackageSourceDto,
    ParamDto, ProjectDto, ProjectHostDto, RunTaskInput,
};
use crate::event::{AppEvent, emit};

use super::super::skills;

use super::super::model::{AiUiContext, ToolFeature, ToolRisk};
use super::super::runtime::{AiRuntime, ToolCallCtx, error_message, load_secret};
use super::{ToolDef, optional_string, parse_args, string_arg, to_value};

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
            name: "automation_task_skill",
            description: "Read the built-in automation task authoring skill (authoritative schema reference): package structure, task/step YAML fields, all 12 step actions and their exact nested fields, template and expression syntax, built-in host variables/functions, complete examples and common pitfalls. Call this BEFORE writing YAML for automation_task_validate / automation_task_save to avoid repeated validation errors. Omit section (or use 'all') for the complete guide, or request a single section to save tokens.",
            feature: ToolFeature::Automation,
            risk: ToolRisk::Read,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "section": {
                            "type": "string",
                            "enum": ["all", "overview", "package", "schema", "actions", "expressions", "examples", "pitfalls"],
                            "default": "all",
                            "description": "Optional guide section to return"
                        }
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
            description: "Validate an automation task YAML against the built-in Rust engine rules. If validation fails, call automation_task_skill to check exact field names before retrying.",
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
            name: "automation_task_save",
            description: "Create or update an authored automation task package in the local task library (requires confirmation). Call automation_task_skill first and follow its exact YAML schema. Provide task metadata and one or more commands; each command references a YAML file (taskFile) and its script content (yaml). The result returns packageDir/bundleDir: the absolute automation task package directory. Download any offline files (installers, archives, binaries) into packageDir with network_download_file so they are preserved across saves and included when the task zip is exported. In YAML reference package files with `${.bundle_dir}<filename>` (e.g. `upload: { src: \"${.bundle_dir}installer.msi\", dst: \"/tmp/installer.msi\" }`); the leading dot is mandatory, `${bundle_dir}` is invalid. Use `${.param_code}` for command params (leading dot required). YAML format: top-level `tasks:` list; each task has `name`, `steps` (or `run` / `condition` + `then`/`else`), and steps support run, become, if/then/else, upload, download, template, lineinfile, wait_for, kill_process, set_fact, assert, loop, retries, until, changed_when, failed_when, notify. Set `become: true` on a task or step to auto-elevate via sudo using saved credentials. Example YAML:\ntasks:\n  - name: Install nginx\n    steps:\n      - run: apt-get update\n        become: true\n      - run: apt-get install -y nginx\n        become: true\n      - run: systemctl enable --now nginx\n        become: true",
            feature: ToolFeature::Automation,
            risk: ToolRisk::Write,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "taskCode": { "type": "string", "description": "Unique task id using letters, digits, dot, underscore or dash, e.g. install-nginx" },
                        "name": { "type": "string", "description": "Task display name" },
                        "version": { "type": "string", "default": "v1.0", "description": "Task version; a new authored version replaces stale authored versions with the same taskCode" },
                        "description": { "type": "string" },
                        "author": { "type": "string", "default": "AI" },
                        "taskType": { "type": "string", "default": "custom" },
                        "infoText": { "type": "string", "description": "Optional info.txt content (defaults to description)" },
                        "baseTaskCode": { "type": "string", "description": "When editing an existing local authored task, its taskCode (preserves extra attachments)" },
                        "baseMd5": { "type": "string", "description": "When editing an existing local authored task, its md5" },
                        "commands": {
                            "type": "array",
                            "minItems": 1,
                            "items": {
                                "type": "object",
                                "properties": {
                                    "name": { "type": "string", "description": "Command display name in the run dialog" },
                                    "taskFile": { "type": "string", "description": "YAML filename in package root, e.g. task.yaml" },
                                    "description": { "type": "string" },
                                    "yaml": { "type": "string", "description": "Task script YAML content" },
                                    "params": {
                                        "type": "array",
                                        "items": {
                                            "type": "object",
                                            "properties": {
                                                "name": { "type": "string" },
                                                "code": { "type": "string", "description": "Identifier used in YAML templates as ${.code} (leading dot required)" },
                                                "type": { "type": "string", "enum": ["string", "number", "boolean", "enum", "file"], "default": "string" },
                                                "enumValues": { "type": "string", "description": "Comma separated options when type=enum" },
                                                "default": {},
                                                "required": { "type": "boolean", "default": false },
                                                "description": { "type": "string" },
                                                "min": { "type": "integer" },
                                                "max": { "type": "integer" }
                                            },
                                            "required": ["code"]
                                        }
                                    }
                                },
                                "required": ["name", "taskFile", "yaml"]
                            }
                        },
                        "files": {
                            "type": "object",
                            "additionalProperties": { "type": "string" },
                            "description": "Optional extra small text package files (relative filename -> text content). For binary or large offline files, save the task first, then download them into the returned packageDir using network_download_file."
                        }
                    },
                    "required": ["taskCode", "name", "commands"]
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
                Ok(source) => {
                    let package_dir = runtime.automation.task_package_dir(&task_code, &md5);
                    to_value(&source).map(|mut value| {
                        if let Value::Object(map) = &mut value {
                            map.insert("packageDir".to_owned(), json!(package_dir));
                            map.insert("bundleDir".to_owned(), json!(package_dir));
                        }
                        value
                    })
                }
                Err(error) => Err(error_message(error)),
            }
        }
        "automation_task_skill" => {
            skills::automation_task_skill(optional_string(&args, "section").as_deref())
        }
        "automation_task_validate" => {
            let yaml = match string_arg(&args, "yaml") {
                Ok(value) => value,
                Err(error) => return Some(Err(error)),
            };
            if let Some(hint) = missing_dot_template_hint(&yaml, &[]) {
                return Some(Err(hint));
            }
            match runtime.automation.task_validate(&yaml) {
                Ok(()) => Ok(json!({ "valid": true })),
                Err(error) => Err(format!(
                    "{}（如为字段名或语法错误，请先调用 automation_task_skill 查阅准确字段）",
                    error_message(error)
                )),
            }
        }
        "automation_task_save" => automation_task_save_tool(runtime, args).await,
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

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SaveTaskArgs {
    task_code: String,
    name: String,
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    author: Option<String>,
    #[serde(default)]
    task_type: Option<String>,
    #[serde(default)]
    info_text: Option<String>,
    #[serde(default)]
    base_task_code: Option<String>,
    #[serde(default)]
    base_md5: Option<String>,
    #[serde(default)]
    commands: Vec<SaveTaskCommand>,
    #[serde(default)]
    files: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SaveTaskCommand {
    #[serde(default)]
    name: String,
    task_file: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    yaml: String,
    #[serde(default)]
    params: Vec<SaveTaskParam>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SaveTaskParam {
    #[serde(default)]
    name: String,
    code: String,
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default, alias = "enum")]
    enum_values: Option<String>,
    #[serde(default)]
    default: Option<Value>,
    #[serde(default)]
    required: bool,
    #[serde(default)]
    description: String,
    #[serde(default)]
    min: Option<i64>,
    #[serde(default)]
    max: Option<i64>,
}

fn build_package_source(args: Value) -> Result<PackageSourceDto, String> {
    let input: SaveTaskArgs = parse_args(args)?;
    let task_code = input.task_code.trim().to_owned();
    if task_code.is_empty() {
        return Err("缺少参数 taskCode".to_owned());
    }
    let name = input.name.trim().to_owned();
    if name.is_empty() {
        return Err("缺少参数 name（任务名称）".to_owned());
    }
    if input.commands.is_empty() {
        return Err("至少需要一个命令（commands）".to_owned());
    }
    let version = input
        .version
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("v1.0")
        .to_owned();
    let author = input
        .author
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("AI")
        .to_owned();
    let task_type = input
        .task_type
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("custom")
        .to_owned();
    let description = input.description.unwrap_or_default();
    let info_text = input
        .info_text
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| description.clone());

    let mut files: BTreeMap<String, String> = BTreeMap::new();
    for (file_name, content) in input.files {
        let file_name = file_name.trim().to_owned();
        if file_name.is_empty() {
            return Err("files 中存在空文件名".to_owned());
        }
        files.insert(file_name, content);
    }

    let mut commands: Vec<CommandDto> = Vec::with_capacity(input.commands.len());
    for command in input.commands {
        let task_file = command.task_file.trim().to_owned();
        if task_file.is_empty() {
            return Err("命令 taskFile 不能为空".to_owned());
        }
        if command.yaml.trim().is_empty() {
            return Err(format!("命令 {task_file} 缺少 yaml 脚本内容"));
        }
        if files.contains_key(&task_file) {
            return Err(format!("文件定义重复: {task_file}"));
        }
        files.insert(task_file.clone(), command.yaml);
        let params = command
            .params
            .into_iter()
            .map(|param| {
                let code = param.code.trim().to_owned();
                let name = if param.name.trim().is_empty() {
                    code.clone()
                } else {
                    param.name.trim().to_owned()
                };
                ParamDto {
                    name,
                    code,
                    kind: if param.kind.trim().is_empty() {
                        "string".to_owned()
                    } else {
                        param.kind.trim().to_owned()
                    },
                    enum_values: param.enum_values,
                    default: param
                        .default
                        .unwrap_or_else(|| Value::String(String::new())),
                    required: param.required,
                    description: param.description,
                    min: param.min,
                    max: param.max,
                }
            })
            .collect();
        commands.push(CommandDto {
            name: if command.name.trim().is_empty() {
                "执行任务".to_owned()
            } else {
                command.name.trim().to_owned()
            },
            task_file,
            description: command.description,
            params,
        });
    }

    let base_task_code = input
        .base_task_code
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let base_md5 = input
        .base_md5
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    Ok(PackageSourceDto {
        info: PackageInfoDto {
            id: String::new(),
            task_code,
            name,
            author,
            download_url: String::new(),
            task_type,
            version: version.clone(),
            description,
        },
        commands,
        files,
        info_text,
        version,
        base_task_code,
        base_md5,
    })
}

const BUILTIN_TEMPLATE_VARS: [&str; 14] = [
    "bundle_dir",
    "app_root",
    "backup_root",
    "task_code",
    "task_md5",
    "command",
    "run_id",
    "project_id",
    "project_name",
    "project_soft",
    "project_os",
    "project_arch",
    "script",
    "ssh_ip",
];

fn missing_dot_template_hint(yaml: &str, extra_names: &[String]) -> Option<String> {
    for name in BUILTIN_TEMPLATE_VARS
        .iter()
        .map(|name| (*name).to_owned())
        .chain(extra_names.iter().cloned())
    {
        let wrong = format!("${{{name}}}");
        if yaml.contains(&wrong) {
            let right = format!("${{.{name}}}");
            return Some(format!(
                "YAML 模板中的变量 {wrong} 缺少前导点，请写成 {right}（模板变量必须带前导点，如 ${{.bundle_dir}}、${{.param_code}}；表达式 condition/if/assert/until 中才不加 ${{}} 和点）"
            ));
        }
    }
    None
}

fn validate_template_dots(source: &PackageSourceDto) -> Result<(), String> {
    for command in &source.commands {
        let codes: Vec<String> = command
            .params
            .iter()
            .map(|param| param.code.clone())
            .collect();
        if let Some(yaml) = source.files.get(&command.task_file)
            && let Some(hint) = missing_dot_template_hint(yaml, &codes)
        {
            return Err(format!("{}：{hint}", command.task_file));
        }
    }
    Ok(())
}

async fn automation_task_save_tool(runtime: &AiRuntime, args: Value) -> Result<Value, String> {
    let source = build_package_source(args)?;
    validate_template_dots(&source)?;
    match runtime.automation.task_save(source) {
        Ok((task_code, md5, version, name)) => {
            emit(
                &runtime.bus,
                AppEvent::AutomationTasksChanged(AutomationTasksChangedEvent {
                    task_code: task_code.clone(),
                    md5: md5.clone(),
                    version: version.clone(),
                    name: name.clone(),
                }),
            );
            let package_dir = runtime.automation.task_package_dir(&task_code, &md5);
            Ok(json!({
                "saved": true,
                "taskCode": task_code,
                "md5": md5,
                "version": version,
                "name": name,
                "packageDir": package_dir,
                "bundleDir": package_dir,
                "exportable": true,
                "hint": "任务已保存到本地任务库，可在「任务自动化 → 任务库」列表查看、运行、编辑或导出 zip。离线文件（安装包、压缩包等）请使用 network_download_file 下载到 packageDir 内（保持文件名）；再次保存或升级版本会自动保留这些文件并随 zip 一起导出。YAML 中引用包内文件请使用 ${.bundle_dir}<文件名>（如 upload.src: \"${.bundle_dir}installer.msi\"），注意前导点不能省略；也可直接写相对路径 ./<文件名>。",
            }))
        }
        Err(error) => Err(format!(
            "{}（如为字段名或语法错误，请先调用 automation_task_skill 查阅准确字段）",
            error_message(error)
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::automation::AutomationManager;
    use crate::event::event_bus;

    #[test]
    fn builds_package_source_with_commands_params_and_files() {
        let source = build_package_source(json!({
            "taskCode": "install-nginx",
            "name": "安装 Nginx",
            "version": "v1.2",
            "description": "安装 nginx 并启动",
            "commands": [{
                "name": "安装并启动",
                "taskFile": "task.yaml",
                "yaml": "tasks:\n  - name: install\n    steps:\n      - run: echo ${.pkg}\n        become: true\n",
                "params": [{
                    "code": "pkg",
                    "name": "软件包",
                    "type": "string",
                    "default": "nginx",
                    "required": true,
                    "description": "apt package"
                }]
            }],
            "files": { "notes.txt": "extra file" }
        }))
        .expect("source");
        assert_eq!(source.info.task_code, "install-nginx");
        assert_eq!(source.info.author, "AI");
        assert_eq!(source.info.task_type, "custom");
        assert_eq!(source.version, "v1.2");
        assert_eq!(source.commands[0].task_file, "task.yaml");
        assert_eq!(source.commands[0].params[0].code, "pkg");
        assert_eq!(source.commands[0].params[0].default, json!("nginx"));
        assert!(source.files.contains_key("task.yaml"));
        assert_eq!(
            source.files.get("notes.txt").map(String::as_str),
            Some("extra file")
        );
        ssh_automation::TaskFile::load_from_str(&source.files["task.yaml"]).expect("valid yaml");
    }

    #[test]
    fn detects_missing_leading_dot_in_templates() {
        let hint = missing_dot_template_hint("src: ${bundle_dir}task.sh", &[])
            .expect("bare builtin should be rejected");
        assert!(hint.contains("${.bundle_dir}"));
        assert!(missing_dot_template_hint("src: ${.bundle_dir}task.sh", &[]).is_none());
        assert!(missing_dot_template_hint("run: echo ${.pkg}", &["pkg".to_owned()]).is_none());
        let param_hint = missing_dot_template_hint("run: echo ${pkg}", &["pkg".to_owned()])
            .expect("bare param should be rejected");
        assert!(param_hint.contains("${.pkg}"));
        assert!(missing_dot_template_hint("run: echo ${upper .x}", &[]).is_none());
    }

    #[test]
    fn rejects_missing_commands_or_yaml() {
        assert!(build_package_source(json!({"taskCode": "x", "name": "x"})).is_err());
        assert!(
            build_package_source(json!({
                "taskCode": "x",
                "name": "x",
                "commands": [{"name": "run", "taskFile": "task.yaml", "yaml": "  "}]
            }))
            .is_err()
        );
    }

    #[tokio::test]
    async fn validates_and_saves_snmp_dh_update_task_with_rollback() {
        let yaml = r#"vars:
  service: snmp-dh
  install_dir: /opt/snmp-dh
  backup_dir: /opt/snmp-dh/backup
  package_file: /tmp/snmp-dh-update.tar.gz

tasks:
  - name: 更新前校验与备份
    steps:
      - assert:
          that: "remoteFileExists('${package_file}')"
          fail_msg: "更新包不存在: ${package_file}"
      - run: "mkdir -p ${backup_dir} && sha256sum ${package_file} > ${backup_dir}/package.sha256"
        become: true
      - run: "rm -rf ${backup_dir}/snmp-dh.bak && cp -a ${install_dir} ${backup_dir}/snmp-dh.bak"
        become: true

  - name: 安装更新并加强校验
    steps:
      - run: "mkdir -p /tmp/snmp-dh-new && tar -xzf ${package_file} -C /tmp/snmp-dh-new"
      - run: "test -x /tmp/snmp-dh-new/bin/snmp-dh"
        register: binary_check
      - run: "install -m 0755 /tmp/snmp-dh-new/bin/snmp-dh ${install_dir}/bin/snmp-dh"
        become: true
      - run: "systemctl restart ${service}"
        become: true
      - wait_for:
          command: "systemctl is-active ${service}"
          expect_rc: 0
          timeout: 30
          interval: 2
        changed_when: "false"
      - assert:
          that: "true"
          fail_msg: "snmp-dh 更新校验失败，将触发回退"
        notify: [rollback-handler]
    on_failure:
      - run: "cp -a ${backup_dir}/snmp-dh.bak/. ${install_dir}/ && systemctl restart ${service}"
        become: true
      - wait_for:
          command: "systemctl is-active ${service}"
          expect_rc: 0
          timeout: 30
          interval: 2

handlers:
  - name: rollback-handler
    run: "echo rollback-check"
"#;
        let dir = tempfile::tempdir().expect("tempdir");
        let manager = AutomationManager::new(dir.path(), event_bus()).expect("manager");
        let source = build_package_source(json!({
            "taskCode": "update-snmp-dh-service",
            "name": "更新 snmp-dh 服务（加强校验与失败回退）",
            "version": "v1.0",
            "description": "更新 snmp-dh 服务，加强安装前后校验并支持更新失败回退",
            "commands": [{
                "name": "更新 snmp-dh 服务",
                "taskFile": "task.yaml",
                "yaml": yaml
            }]
        }))
        .expect("source");
        ssh_automation::TaskFile::load_from_str(yaml).expect("enhanced YAML validates");
        let (task_code, md5, version, name) = manager.task_save(source).expect("save");
        assert_eq!(task_code, "update-snmp-dh-service");
        assert_eq!(version, "v1.0");
        assert_eq!(name, "更新 snmp-dh 服务（加强校验与失败回退）");
        let list = manager.tasks_list("").await;
        let group = list
            .groups
            .iter()
            .find(|group| group.task_code == "update-snmp-dh-service")
            .expect("saved snmp-dh task listed");
        assert!(group.versions.iter().any(|version| version.md5 == md5));
        let zip_path = dir.path().join("update-snmp-dh.zip");
        manager
            .task_export_zip(&task_code, &md5, zip_path.to_str().expect("utf8"))
            .expect("export");
        assert!(std::fs::metadata(&zip_path).expect("zip").len() > 0);
    }

    #[tokio::test]
    async fn saves_authored_task_to_local_library_and_exports_zip() {
        let dir = tempfile::tempdir().expect("tempdir");
        let manager = AutomationManager::new(dir.path(), event_bus()).expect("manager");
        let source = build_package_source(json!({
            "taskCode": "install-nginx",
            "name": "安装并启动 Nginx",
            "description": "安装 nginx 并设置开机自启",
            "commands": [{
                "name": "安装 Nginx",
                "taskFile": "task.yaml",
                "yaml": "tasks:\n  - name: install\n    steps:\n      - run: echo installing\n        become: true\n"
            }]
        }))
        .expect("source");
        let (task_code, md5, version, name) = manager.task_save(source).expect("save");
        assert_eq!(task_code, "install-nginx");
        assert_eq!(version, "v1.0");
        assert_eq!(name, "安装并启动 Nginx");
        assert_eq!(md5.len(), 32);

        let list = manager.tasks_list("").await;
        let group = list
            .groups
            .iter()
            .find(|group| group.task_code == "install-nginx")
            .expect("saved task listed");
        let saved = group
            .versions
            .iter()
            .find(|version| version.md5 == md5)
            .expect("saved version listed");
        assert_eq!(saved.status, "local_only");
        assert_eq!(saved.name, "安装并启动 Nginx");

        let package_dir = manager.task_package_dir(&task_code, &md5);
        assert!(
            std::path::Path::new(&package_dir)
                .join("package.json")
                .exists()
        );
        std::fs::write(
            std::path::Path::new(&package_dir).join("offline.bin"),
            b"offline",
        )
        .expect("write offline file");

        let zip_path = dir.path().join("install-nginx.zip");
        manager
            .task_export_zip(&task_code, &md5, zip_path.to_str().expect("zip path utf8"))
            .expect("export zip");
        assert!(std::fs::metadata(&zip_path).expect("zip metadata").len() > 0);
        let archived = zip::ZipArchive::new(std::fs::File::open(&zip_path).expect("open zip"))
            .expect("read zip");
        let names: Vec<String> = archived
            .file_names()
            .filter_map(Result::ok)
            .map(|name| name.to_string())
            .collect();
        assert!(names.iter().any(|name| name == "offline.bin"));
        assert!(names.iter().any(|name| name == "task.yaml"));
    }
}
