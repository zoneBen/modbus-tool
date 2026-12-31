//! SSH / SFTP tools. Named targets reuse saved credentials from the local
//! encrypted SecretStore; credentials never enter the model context.

use serde_json::{Value, json};

use crate::tools::model::{SshConnectInput, SshDownloadInput, SshInput, SshTransferInput};
use crate::tools::ssh;
use crate::tools::ssh_session::strip_ansi;

use super::super::model::{ToolFeature, ToolRisk};
use super::super::redact::truncate_text;
use super::super::runtime::{
    AiRuntime, ToolCallCtx, describe_ssh_targets, error_message, resolve_ssh_target,
};
use super::{ToolDef, optional_string, parse_args, string_arg, to_value};

const MAX_READ_CHARS: usize = 12_000;

pub fn definitions() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "ssh_targets",
            description: "List configured SSH hosts and project hosts (name, host, port, username, auth, saved credential availability). Use this to resolve names like '展厅主机' before ssh_execute.",
            feature: ToolFeature::Ssh,
            risk: ToolRisk::Read,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "filter": { "type": "string", "description": "Optional case-insensitive substring filter" }
                    }
                })
            },
        },
        ToolDef {
            name: "ssh_list",
            description: "List live SSH terminal sessions and configured SSH terminals from the SSH console (returns sessions and targets; use target names with ssh_execute / ssh_connect).",
            feature: ToolFeature::Ssh,
            risk: ToolRisk::Read,
            schema: || json!({ "type": "object", "properties": {} }),
        },
        ToolDef {
            name: "ssh_execute",
            description: "Run a one-shot command on a configured host. Pass target = configured host name/id/IP (see ssh_targets); saved credentials are loaded locally, never ask the user for passwords. For commands that need root (apt-get install, systemctl restart, writing system paths), set sudo=true: the command is elevated via non-interactive `sudo -S` using the saved login password (do not prefix the command with sudo, and never ask the user for a sudo password). Raw host/username/password fields are only for external MCP clients.",
            feature: ToolFeature::Ssh,
            risk: ToolRisk::Sensitive,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "target": { "type": "string", "description": "Configured target name or id, e.g. 展厅主机" },
                        "host": { "type": "string", "description": "External MCP only" },
                        "port": { "type": "integer", "description": "External MCP only" },
                        "username": { "type": "string", "description": "External MCP only" },
                        "auth": { "type": "string", "enum": ["password", "key"], "description": "External MCP only" },
                        "password": { "type": "string", "description": "External MCP only; never use in chat" },
                        "keyPath": { "type": "string", "description": "External MCP only" },
                        "keyPassphrase": { "type": "string", "description": "External MCP only" },
                        "command": { "type": "string" },
                        "sudo": {
                            "type": "boolean",
                            "default": false,
                            "description": "Run with root privileges via non-interactive sudo using the saved login password. Also auto-detected when the command starts with sudo. Ignored when the target user is root."
                        },
                        "timeoutMs": {
                            "type": "integer",
                            "default": 15000,
                            "minimum": 2000,
                            "maximum": 600000,
                            "description": "Command timeout in milliseconds; increase for installs/compiles (e.g. 300000)"
                        }
                    },
                    "required": ["command"]
                })
            },
        },
        ToolDef {
            name: "ssh_connect",
            description: "Open an interactive SSH shell session on a configured target using its saved credentials. Returns a sessionId for ssh_send/ssh_read. Interactive shells do not auto-elevate; use ssh_execute with sudo=true for privileged one-shot commands. Raw credential fields are only for external MCP clients.",
            feature: ToolFeature::Ssh,
            risk: ToolRisk::Active,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "target": { "type": "string" },
                        "name": { "type": "string" },
                        "host": { "type": "string", "description": "External MCP only" },
                        "port": { "type": "integer", "description": "External MCP only" },
                        "username": { "type": "string", "description": "External MCP only" },
                        "auth": { "type": "string", "enum": ["password", "key"], "description": "External MCP only" },
                        "password": { "type": "string", "description": "External MCP only; never use in chat" },
                        "keyPath": { "type": "string", "description": "External MCP only" },
                        "keyPassphrase": { "type": "string", "description": "External MCP only" },
                        "cols": { "type": "integer", "default": 120 },
                        "rows": { "type": "integer", "default": 32 },
                        "timeoutMs": { "type": "integer", "default": 15000 },
                        "followCwd": { "type": "boolean", "default": false }
                    }
                })
            },
        },
        ToolDef {
            name: "ssh_disconnect",
            description: "Close an interactive SSH session.",
            feature: ToolFeature::Ssh,
            risk: ToolRisk::Sensitive,
            schema: || {
                json!({
                    "type": "object",
                    "properties": { "sessionId": { "type": "string" } },
                    "required": ["sessionId"]
                })
            },
        },
        ToolDef {
            name: "ssh_send",
            description: "Send terminal input (text or control characters such as \\u0003) to an interactive SSH session.",
            feature: ToolFeature::Ssh,
            risk: ToolRisk::Write,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "sessionId": { "type": "string" },
                        "data": { "type": "string" }
                    },
                    "required": ["sessionId", "data"]
                })
            },
        },
        ToolDef {
            name: "ssh_read",
            description: "Read new terminal output since a cursor (ANSI stripped). Omit cursor to read the retained buffer.",
            feature: ToolFeature::Ssh,
            risk: ToolRisk::Read,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "sessionId": { "type": "string" },
                        "cursor": { "type": "integer", "minimum": 0 }
                    },
                    "required": ["sessionId"]
                })
            },
        },
        ToolDef {
            name: "ssh_sftp_list",
            description: "List a remote directory over SFTP.",
            feature: ToolFeature::Ssh,
            risk: ToolRisk::Read,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "sessionId": { "type": "string" },
                        "path": { "type": "string" }
                    },
                    "required": ["sessionId"]
                })
            },
        },
        ToolDef {
            name: "ssh_upload",
            description: "Upload a local file to a remote directory over SFTP.",
            feature: ToolFeature::Ssh,
            risk: ToolRisk::Sensitive,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "sessionId": { "type": "string" },
                        "localPath": { "type": "string" },
                        "remoteDir": { "type": "string" }
                    },
                    "required": ["sessionId", "localPath", "remoteDir"]
                })
            },
        },
        ToolDef {
            name: "ssh_download",
            description: "Download a remote file over SFTP to a local path.",
            feature: ToolFeature::Ssh,
            risk: ToolRisk::Sensitive,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "sessionId": { "type": "string" },
                        "remotePath": { "type": "string" },
                        "localPath": { "type": "string" }
                    },
                    "required": ["sessionId", "remotePath", "localPath"]
                })
            },
        },
        ToolDef {
            name: "ssh_mkdir",
            description: "Create a remote directory over SFTP.",
            feature: ToolFeature::Ssh,
            risk: ToolRisk::Write,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "sessionId": { "type": "string" },
                        "path": { "type": "string" }
                    },
                    "required": ["sessionId", "path"]
                })
            },
        },
        ToolDef {
            name: "ssh_remove",
            description: "Remove a remote file or directory over SFTP.",
            feature: ToolFeature::Ssh,
            risk: ToolRisk::Sensitive,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "sessionId": { "type": "string" },
                        "path": { "type": "string" },
                        "isDir": { "type": "boolean", "default": false }
                    },
                    "required": ["sessionId", "path"]
                })
            },
        },
        ToolDef {
            name: "ssh_rename",
            description: "Rename a remote path over SFTP.",
            feature: ToolFeature::Ssh,
            risk: ToolRisk::Write,
            schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "sessionId": { "type": "string" },
                        "from": { "type": "string" },
                        "to": { "type": "string" }
                    },
                    "required": ["sessionId", "from", "to"]
                })
            },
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
        "ssh_targets" => ssh_targets_tool(runtime, ctx, &args),
        "ssh_list" => match to_value(&runtime.ssh.list()) {
            Ok(sessions) => Ok(json!({
                "sessions": sessions,
                "targets": describe_ssh_targets(runtime, ctx.inventory),
            })),
            Err(error) => Err(error),
        },
        "ssh_execute" => ssh_execute_tool(runtime, ctx, args).await,
        "ssh_connect" => ssh_connect_tool(runtime, ctx, args).await,
        "ssh_disconnect" => {
            let session_id = match string_arg(&args, "sessionId") {
                Ok(value) => value,
                Err(error) => return Some(Err(error)),
            };
            let disconnected = runtime.ssh.disconnect(&session_id).await;
            Ok(json!({ "sessionId": session_id, "disconnected": disconnected }))
        }
        "ssh_send" => {
            let session_id = match string_arg(&args, "sessionId") {
                Ok(value) => value,
                Err(error) => return Some(Err(error)),
            };
            let data = match args.get("data").and_then(Value::as_str) {
                Some(value) => value.to_owned(),
                None => return Some(Err("缺少参数 data".to_owned())),
            };
            match runtime.ssh.write_input(&session_id, &data).await {
                Ok(()) => Ok(json!({ "sessionId": session_id, "sent": data.len() })),
                Err(error) => Err(error_message(error)),
            }
        }
        "ssh_read" => {
            let session_id = match string_arg(&args, "sessionId") {
                Ok(value) => value,
                Err(error) => return Some(Err(error)),
            };
            let cursor = args.get("cursor").and_then(Value::as_u64);
            match runtime.ssh.read_output(&session_id, cursor) {
                Ok(mut result) => {
                    result.data = truncate_text(&strip_ansi(&result.data), MAX_READ_CHARS);
                    to_value(&result)
                }
                Err(error) => Err(error_message(error)),
            }
        }
        "ssh_sftp_list" => {
            let session_id = match string_arg(&args, "sessionId") {
                Ok(value) => value,
                Err(error) => return Some(Err(error)),
            };
            let path = optional_string(&args, "path");
            match runtime.ssh.sftp_list(&session_id, path).await {
                Ok(result) => to_value(&result),
                Err(error) => Err(error_message(error)),
            }
        }
        "ssh_upload" => {
            let input: SshTransferInput = match parse_args(args) {
                Ok(input) => input,
                Err(error) => return Some(Err(error)),
            };
            match runtime.ssh.upload(input).await {
                Ok(()) => Ok(json!({ "uploaded": true })),
                Err(error) => Err(error_message(error)),
            }
        }
        "ssh_download" => {
            let input: SshDownloadInput = match parse_args(args) {
                Ok(input) => input,
                Err(error) => return Some(Err(error)),
            };
            match runtime.ssh.download(input).await {
                Ok(()) => Ok(json!({ "downloaded": true })),
                Err(error) => Err(error_message(error)),
            }
        }
        "ssh_mkdir" => {
            let session_id = match string_arg(&args, "sessionId") {
                Ok(value) => value,
                Err(error) => return Some(Err(error)),
            };
            let path = match string_arg(&args, "path") {
                Ok(value) => value,
                Err(error) => return Some(Err(error)),
            };
            match runtime.ssh.sftp_mkdir(&session_id, &path).await {
                Ok(()) => Ok(json!({ "created": path })),
                Err(error) => Err(error_message(error)),
            }
        }
        "ssh_remove" => {
            let session_id = match string_arg(&args, "sessionId") {
                Ok(value) => value,
                Err(error) => return Some(Err(error)),
            };
            let path = match string_arg(&args, "path") {
                Ok(value) => value,
                Err(error) => return Some(Err(error)),
            };
            let is_dir = args.get("isDir").and_then(Value::as_bool).unwrap_or(false);
            match runtime.ssh.sftp_remove(&session_id, &path, is_dir).await {
                Ok(()) => Ok(json!({ "removed": path })),
                Err(error) => Err(error_message(error)),
            }
        }
        "ssh_rename" => {
            let session_id = match string_arg(&args, "sessionId") {
                Ok(value) => value,
                Err(error) => return Some(Err(error)),
            };
            let from = match string_arg(&args, "from") {
                Ok(value) => value,
                Err(error) => return Some(Err(error)),
            };
            let to = match string_arg(&args, "to") {
                Ok(value) => value,
                Err(error) => return Some(Err(error)),
            };
            match runtime.ssh.sftp_rename(&session_id, &from, &to).await {
                Ok(()) => Ok(json!({ "renamed": from, "to": to })),
                Err(error) => Err(error_message(error)),
            }
        }
        _ => return None,
    };
    Some(result)
}

fn ssh_targets_tool(
    runtime: &AiRuntime,
    ctx: &ToolCallCtx<'_>,
    args: &Value,
) -> Result<Value, String> {
    let filter = args
        .get("filter")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_lowercase);
    let targets: Vec<Value> = describe_ssh_targets(runtime, ctx.inventory)
        .into_iter()
        .filter(|target| match &filter {
            Some(filter) => {
                let haystack = format!(
                    "{} {} {} {}",
                    target["name"].as_str().unwrap_or_default(),
                    target["host"].as_str().unwrap_or_default(),
                    target["project"].as_str().unwrap_or_default(),
                    target["username"].as_str().unwrap_or_default()
                )
                .to_lowercase();
                haystack.contains(filter)
            }
            None => true,
        })
        .collect();
    Ok(json!({ "targets": targets }))
}

fn command_requests_sudo(command: &str) -> bool {
    let trimmed = command.trim_start();
    if trimmed == "sudo" || trimmed.starts_with("sudo ") || trimmed.starts_with("sudo\t") {
        return true;
    }
    for part in trimmed.split_whitespace() {
        if part.contains('=') && !part.starts_with('-') {
            continue;
        }
        return part == "sudo";
    }
    false
}

fn raw_error() -> String {
    "内置助手中请使用 target 指定已配置主机（先调用 ssh_targets 查看可用主机）。凭据由本地安全存储加载，不要向用户索要密码或私钥口令。".to_owned()
}

async fn ssh_execute_tool(
    runtime: &AiRuntime,
    ctx: &ToolCallCtx<'_>,
    args: Value,
) -> Result<Value, String> {
    let command = string_arg(&args, "command")?;
    let explicit_sudo = args
        .get("sudo")
        .and_then(Value::as_bool)
        .or_else(|| args.get("become").and_then(Value::as_bool))
        .unwrap_or(false);
    // Be forgiving when a model still prefixes the command with `sudo`: route
    // it through the same non-interactive sudo elevation instead of letting it
    // block on a password prompt.
    let sudo = explicit_sudo || command_requests_sudo(&command);
    let timeout_ms = args
        .get("timeoutMs")
        .and_then(Value::as_u64)
        .unwrap_or(15_000)
        .clamp(2_000, 600_000);
    let input = if let Some(target) = optional_string(&args, "target") {
        let resolved = resolve_ssh_target(runtime, ctx.inventory, &target)?;
        SshInput {
            host: resolved.host,
            port: resolved.port,
            username: resolved.username,
            auth: resolved.auth,
            password: resolved.password,
            key_path: resolved.key_path,
            key_passphrase: resolved.key_passphrase,
            command,
            timeout_ms,
            sudo,
        }
    } else if ctx.allow_raw_credentials {
        let mut input: SshInput = parse_args(args)?;
        input.timeout_ms = timeout_ms;
        input.sudo = input.sudo || sudo;
        input
    } else {
        return Err(raw_error());
    };
    match ssh::execute(input).await {
        Ok(mut result) => {
            result.stdout = truncate_text(&result.stdout, 8_000);
            result.stderr = truncate_text(&result.stderr, 4_000);
            to_value(&result)
        }
        Err(error) => Err(error_message(error)),
    }
}

async fn ssh_connect_tool(
    runtime: &AiRuntime,
    ctx: &ToolCallCtx<'_>,
    args: Value,
) -> Result<Value, String> {
    let timeout_ms = args
        .get("timeoutMs")
        .and_then(Value::as_u64)
        .unwrap_or(15_000)
        .clamp(2_000, 60_000);
    let cols = args
        .get("cols")
        .and_then(Value::as_u64)
        .unwrap_or(120)
        .clamp(20, 500) as u32;
    let rows = args
        .get("rows")
        .and_then(Value::as_u64)
        .unwrap_or(32)
        .clamp(4, 300) as u32;
    let follow_cwd = args
        .get("followCwd")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let input = if let Some(target) = optional_string(&args, "target") {
        let resolved = resolve_ssh_target(runtime, ctx.inventory, &target)?;
        SshConnectInput {
            name: optional_string(&args, "name").or(Some(resolved.name)),
            host: resolved.host,
            port: resolved.port,
            username: resolved.username,
            auth: resolved.auth,
            password: resolved.password,
            key_path: resolved.key_path,
            key_passphrase: resolved.key_passphrase,
            cols,
            rows,
            timeout_ms,
            follow_cwd,
        }
    } else if ctx.allow_raw_credentials {
        let mut input: SshConnectInput = parse_args(args)?;
        input.timeout_ms = timeout_ms;
        input.cols = cols;
        input.rows = rows;
        input.follow_cwd = follow_cwd;
        input
    } else {
        return Err(raw_error());
    };
    match runtime.ssh.connect(input).await {
        Ok(state) => to_value(&state),
        Err(error) => Err(error_message(error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_commands_that_already_request_sudo() {
        assert!(command_requests_sudo("sudo apt-get install -y nginx"));
        assert!(command_requests_sudo(
            "  DEBIAN_FRONTEND=noninteractive sudo apt-get update"
        ));
        assert!(command_requests_sudo(
            "LC_ALL=C FOO=1 sudo systemctl restart nginx"
        ));
        assert!(!command_requests_sudo("sudoers is a file"));
        assert!(!command_requests_sudo("systemctl restart nginx"));
        assert!(!command_requests_sudo("echo sudo"));
    }
}
