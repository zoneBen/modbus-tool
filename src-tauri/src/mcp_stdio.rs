//! Minimal MCP (JSON-RPC 2.0 over stdio) server exposing the unified tool
//! registry to external AI clients.
//!
//! Launch the desktop binary with `--mcp`. Capability switches and the MCP
//! switch are read from the same AI config file as the in-app assistant; write
//! tools require full autonomy because stdio MCP has no approval dialog.

use std::sync::Arc;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use crate::ai;
use crate::ai::redact::truncate_text;
use crate::ai::runtime::{AiRuntime, default_app_data_dir};
use crate::ai::store::AiStore;
use crate::automation::AutomationManager;
use crate::event::event_bus;
use crate::network::NetworkManager;
use crate::scan::ScanManager;
use crate::session::SessionManager;
use crate::tools::{
    DatabaseManager, FileServerManager, MqttManager, SshSessionManager, ToolsManager,
};

/// Transport a JSON-RPC request arrived on. Each transport has its own switch
/// in `config.json`; the protocol handling itself is shared.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum McpChannel {
    Stdio,
    Http,
}

impl McpChannel {
    fn enabled(self, config: &ai::model::AiConfig) -> bool {
        match self {
            Self::Stdio => config.mcp_enabled,
            Self::Http => config.mcp_http_enabled,
        }
    }

    fn disabled_message(self) -> &'static str {
        match self {
            Self::Stdio => {
                "MCP 工具入口未启用：请在应用 设置 → AI 助手 中开启「启用 MCP 工具入口」。"
            }
            Self::Http => {
                "HTTP MCP 服务未启用：请在应用 设置 → AI 助手 中开启「启用 HTTP / 局域网 MCP 服务」。"
            }
        }
    }
}

pub fn run() -> Result<(), String> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("failed to start MCP runtime: {error}"))?;
    runtime.block_on(serve())
}

fn build_runtime() -> Result<AiRuntime, String> {
    let app_data_dir = default_app_data_dir();
    std::fs::create_dir_all(&app_data_dir).map_err(|error| format!("创建数据目录失败: {error}"))?;
    let bus = event_bus();
    let store = AiStore::open(&app_data_dir.join("ai")).map(Arc::new)?;
    let automation =
        Arc::new(AutomationManager::new(&app_data_dir, bus.clone()).map_err(|error| error.detail)?);
    Ok(AiRuntime {
        sessions: Arc::new(SessionManager::new(bus.clone())),
        scans: Arc::new(ScanManager::new(bus.clone())),
        network: Arc::new(NetworkManager::new(bus.clone())),
        tools: Arc::new(ToolsManager::new(bus.clone())),
        fileserver: Arc::new(FileServerManager::new()),
        mqtt: Arc::new(MqttManager::new(bus.clone())),
        ssh: Arc::new(SshSessionManager::new(bus.clone())),
        database: Arc::new(DatabaseManager::new()),
        automation,
        bus,
        app_data_dir,
        store,
    })
}

async fn serve() -> Result<(), String> {
    let runtime = build_runtime()?;
    let mut reader = BufReader::new(tokio::io::stdin());
    let mut stdout = tokio::io::stdout();
    let mut line = String::new();

    loop {
        line.clear();
        let read = reader
            .read_line(&mut line)
            .await
            .map_err(|error| format!("failed to read stdin: {error}"))?;
        if read == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let response = match serde_json::from_str::<Value>(trimmed) {
            Ok(request) => handle(&runtime, request, McpChannel::Stdio).await,
            Err(error) => Some(json!({
                "jsonrpc": "2.0",
                "id": Value::Null,
                "error": { "code": -32700, "message": format!("parse error: {error}") }
            })),
        };
        if let Some(response) = response {
            let text = serde_json::to_string(&response)
                .map_err(|error| format!("failed to serialize response: {error}"))?;
            stdout
                .write_all(text.as_bytes())
                .await
                .map_err(|error| format!("failed to write stdout: {error}"))?;
            stdout
                .write_all(b"\n")
                .await
                .map_err(|error| format!("failed to write stdout: {error}"))?;
            stdout
                .flush()
                .await
                .map_err(|error| format!("failed to flush stdout: {error}"))?;
        }
    }

    runtime.network.stop_all().await;
    runtime.sessions.shutdown_all().await;
    runtime.scans.shutdown_all();
    runtime.tools.shutdown();
    runtime.mqtt.stop_all().await;
    runtime.ssh.stop_all().await;
    runtime.database.disconnect_all().await;
    runtime.fileserver.shutdown().await;
    runtime.automation.stop_all();
    Ok(())
}

pub(crate) async fn handle(
    runtime: &AiRuntime,
    request: Value,
    channel: McpChannel,
) -> Option<Value> {
    let id = request.get("id").cloned();
    let method = request
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let params = request.get("params").cloned().unwrap_or(Value::Null);

    // JSON-RPC notifications have no id and must not receive a response.
    let id = id?;

    let config = ai::load_config(&runtime.app_data_dir);
    let enabled = channel.enabled(&config);
    let result = match method {
        "initialize" => Ok(json!({
            "protocolVersion": params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or("2024-11-05"),
            "capabilities": { "tools": { "listChanged": false } },
            "serverInfo": {
                "name": "modbus-tool",
                "version": env!("CARGO_PKG_VERSION")
            },
            "instructions": "Modbus Tool 内置工具（会话/扫描/网络诊断/SSH/数据库/MQTT/自动化/文件服务/诊断报告）。工具开关与自主级别在应用「设置 → AI 助手」中配置；写操作仅在「完全权限」下可经 MCP 执行，所有调用都会写入 AI 审计记录。"
        })),
        "ping" => Ok(json!({})),
        "tools/list" => {
            let tools = if enabled {
                ai::tools::mcp_tools(&config)
            } else {
                Vec::new()
            };
            Ok(json!({ "tools": tools }))
        }
        "tools/call" => {
            if !enabled {
                Ok(error_content(channel.disabled_message()))
            } else {
                let name = params
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let arguments = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                match ai::mcp_call_tool(runtime, &config, name, arguments).await {
                    Ok(value) => {
                        let text = serde_json::to_string_pretty(&value)
                            .unwrap_or_else(|_| "null".to_owned());
                        Ok(json!({
                            "content": [{ "type": "text", "text": truncate_text(&text, 60_000) }],
                            "isError": false
                        }))
                    }
                    Err(error) => Ok(error_content(&error)),
                }
            }
        }
        other => Err((-32601, format!("method not found: {other}"))),
    };

    Some(match result {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err((code, message)) => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": code, "message": message }
        }),
    })
}

fn error_content(message: &str) -> Value {
    json!({
        "content": [{ "type": "text", "text": message }],
        "isError": true
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::model::{AiConfig, AutonomyMode};

    #[test]
    fn registry_covers_documented_ssh_tool_names() {
        let config = AiConfig::default();
        let names: Vec<String> = ai::tools::mcp_tools(&config)
            .into_iter()
            .filter_map(|tool| tool.get("name").and_then(Value::as_str).map(str::to_owned))
            .collect();
        for expected in [
            "ssh_list",
            "ssh_connect",
            "ssh_disconnect",
            "ssh_send",
            "ssh_read",
            "ssh_execute",
            "ssh_sftp_list",
            "ssh_upload",
            "ssh_download",
            "ssh_mkdir",
            "ssh_remove",
            "ssh_rename",
            "ssh_targets",
            "workspace_snapshot",
            "scan_slave_ids",
            "network_ping",
            "db_query",
            "mqtt_publish",
            "automation_run",
            "reports_search",
        ] {
            assert!(
                names.contains(&expected.to_owned()),
                "missing tool {expected}"
            );
        }
    }

    #[test]
    fn mcp_write_policy_requires_full_autonomy_flag() {
        // The policy check lives in mcp_call_tool; assert default is confirm.
        assert!(matches!(
            AiConfig::default().autonomy,
            AutonomyMode::Confirm
        ));
    }
}
