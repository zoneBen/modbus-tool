//! MCP Streamable HTTP transport hosted inside the desktop app.
//!
//! Listens on `0.0.0.0:<mcpHttpPort>` (default 8330) while
//! `mcpHttpEnabled` is on, exposing the same JSON-RPC methods as the stdio
//! `--mcp` server at `POST /mcp`. Tool availability, autonomy and auditing are
//! shared with the stdio server (`ai::mcp_call_tool`).

use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};

use axum::Json;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use crate::ai::model::AiConfig;
use crate::ai::runtime::AiRuntime;
use crate::mcp_stdio::{McpChannel, handle};

const MAX_BODY_BYTES: usize = 4 * 1024 * 1024;
const LISTEN_ADDRESS: IpAddr = IpAddr::V4(Ipv4Addr::UNSPECIFIED);

/// Status of the HTTP MCP listener, shown in the settings page.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpHttpStatusDto {
    pub running: bool,
    pub port: Option<u16>,
    pub urls: Vec<String>,
    pub error: Option<String>,
}

struct RunningServer {
    port: u16,
    urls: Vec<String>,
    shutdown: Option<oneshot::Sender<()>>,
    handle: Option<JoinHandle<()>>,
}

#[derive(Default)]
struct HttpState {
    running: Option<RunningServer>,
    error: Option<String>,
}

/// Owns the background HTTP listener and reconciles it with `config.json`.
pub struct McpHttpManager {
    apply_lock: tokio::sync::Mutex<()>,
    state: tokio::sync::Mutex<HttpState>,
}

impl McpHttpManager {
    pub fn new() -> Self {
        Self {
            apply_lock: tokio::sync::Mutex::new(()),
            state: tokio::sync::Mutex::new(HttpState::default()),
        }
    }

    /// Start, restart or stop the listener so it matches the configuration.
    pub async fn apply(&self, runtime: &AiRuntime, config: &AiConfig) {
        let _guard = self.apply_lock.lock().await;
        if !config.mcp_http_enabled {
            self.stop_running().await;
            let mut state = self.state.lock().await;
            state.error = None;
            return;
        }
        let port = config.mcp_http_port;
        if port == 0 {
            self.stop_running().await;
            let mut state = self.state.lock().await;
            state.error = Some("端口号必须在 1-65535 之间".to_owned());
            return;
        }
        if self.is_running_on(port).await {
            return;
        }
        self.stop_running().await;
        match start_server(runtime.clone(), port).await {
            Ok(running) => {
                let mut state = self.state.lock().await;
                state.running = Some(running);
                state.error = None;
            }
            Err(error) => {
                tracing::warn!(%error, port, "failed to start HTTP MCP server");
                let mut state = self.state.lock().await;
                state.error = Some(error);
            }
        }
    }

    pub async fn stop(&self) {
        let _guard = self.apply_lock.lock().await;
        self.stop_running().await;
    }

    pub async fn status(&self) -> McpHttpStatusDto {
        let state = self.state.lock().await;
        match state.running.as_ref() {
            Some(running) => McpHttpStatusDto {
                running: true,
                port: Some(running.port),
                urls: running.urls.clone(),
                error: state.error.clone(),
            },
            None => McpHttpStatusDto {
                running: false,
                port: None,
                urls: Vec::new(),
                error: state.error.clone(),
            },
        }
    }

    async fn is_running_on(&self, port: u16) -> bool {
        let state = self.state.lock().await;
        state
            .running
            .as_ref()
            .is_some_and(|running| running.port == port)
    }

    async fn stop_running(&self) {
        let running = {
            let mut state = self.state.lock().await;
            state.running.take()
        };
        let Some(mut running) = running else {
            return;
        };
        if let Some(sender) = running.shutdown.take() {
            let _ = sender.send(());
        }
        if let Some(handle) = running.handle.take() {
            let abort = handle.abort_handle();
            if tokio::time::timeout(std::time::Duration::from_secs(2), handle)
                .await
                .is_err()
            {
                abort.abort();
            }
        }
    }
}

impl Default for McpHttpManager {
    fn default() -> Self {
        Self::new()
    }
}

async fn start_server(runtime: AiRuntime, port: u16) -> Result<RunningServer, String> {
    let listener = tokio::net::TcpListener::bind(SocketAddr::new(LISTEN_ADDRESS, port))
        .await
        .map_err(|error| format!("无法监听 0.0.0.0:{port}: {error}"))?;
    let app = Router::new()
        .route("/mcp", post(mcp_post).get(mcp_get).delete(mcp_delete))
        .route("/health", get(health))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(runtime);
    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
    let handle = tokio::spawn(async move {
        let server = axum::serve(listener, app).with_graceful_shutdown(async move {
            let _ = shutdown_rx.await;
        });
        if let Err(error) = server.await {
            tracing::warn!(%error, "HTTP MCP server stopped with an error");
        }
    });
    let urls = build_urls(port);
    tracing::info!(port, ?urls, "HTTP MCP server listening on 0.0.0.0");
    Ok(RunningServer {
        port,
        urls,
        shutdown: Some(shutdown_tx),
        handle: Some(handle),
    })
}

/// `POST /mcp` accepts a single JSON-RPC message or a batch array (each item
/// on the same HTTP request). Notifications produce 202 Accepted with no body.
async fn mcp_post(State(runtime): State<AiRuntime>, body: Bytes) -> Response {
    let message: Value = match serde_json::from_slice(&body) {
        Ok(value) => value,
        Err(error) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": format!("parse error: {error}") }
                })),
            )
                .into_response();
        }
    };
    match message {
        Value::Array(items) => {
            if items.is_empty() {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(invalid_request_value(Value::Null)),
                )
                    .into_response();
            }
            let mut responses = Vec::with_capacity(items.len());
            for item in items {
                if !item.is_object() {
                    responses.push(invalid_request_value(Value::Null));
                    continue;
                }
                if let Some(response) = handle(&runtime, item, McpChannel::Http).await {
                    responses.push(response);
                }
            }
            if responses.is_empty() {
                StatusCode::ACCEPTED.into_response()
            } else {
                (StatusCode::OK, Json(Value::Array(responses))).into_response()
            }
        }
        Value::Object(_) => match handle(&runtime, message, McpChannel::Http).await {
            Some(response) => (StatusCode::OK, Json(response)).into_response(),
            None => StatusCode::ACCEPTED.into_response(),
        },
        _ => (
            StatusCode::BAD_REQUEST,
            Json(invalid_request_value(Value::Null)),
        )
            .into_response(),
    }
}

fn invalid_request_value(id: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": -32600, "message": "invalid request" }
    })
}

/// Stateless server: no standalone SSE stream is offered.
async fn mcp_get() -> Response {
    (
        StatusCode::METHOD_NOT_ALLOWED,
        [(header::ALLOW, "POST, DELETE")],
        Json(json!({
            "error": "SSE stream not supported; send JSON-RPC requests to POST /mcp"
        })),
    )
        .into_response()
}

/// Stateless server: there is no session to terminate.
async fn mcp_delete() -> Response {
    StatusCode::NO_CONTENT.into_response()
}

async fn health() -> Json<Value> {
    Json(json!({
        "status": "ok",
        "service": "modbus-tool",
        "transport": "http",
        "endpoint": "/mcp"
    }))
}

fn build_urls(port: u16) -> Vec<String> {
    let mut urls = vec![format!("http://127.0.0.1:{port}/mcp")];
    if let Some(address) = detected_ipv4() {
        let url = format!("http://{address}:{port}/mcp");
        if !urls.contains(&url) {
            urls.push(url);
        }
    }
    urls
}

fn detected_ipv4() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("8.8.8.8:80").ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(address) => Some(address),
        IpAddr::V6(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai;
    use crate::ai::model::{AiCapabilities, AiProviderConfig, AutonomyMode};
    use crate::ai::store::AiStore;
    use crate::automation::AutomationManager;
    use crate::event::event_bus;
    use crate::network::NetworkManager;
    use crate::scan::ScanManager;
    use crate::session::SessionManager;
    use crate::tools::{
        DatabaseManager, FileServerManager, MqttManager, SshSessionManager, ToolsManager,
    };
    use std::sync::Arc;

    fn test_runtime(dir: &std::path::Path) -> AiRuntime {
        let bus = event_bus();
        let store = AiStore::open(&dir.join("ai")).map(Arc::new).expect("store");
        let automation = Arc::new(AutomationManager::new(dir, bus.clone()).expect("automation"));
        AiRuntime {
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
            app_data_dir: dir.to_path_buf(),
            store,
        }
    }

    fn http_config(enabled: bool, port: u16, save_dir: &std::path::Path) -> AiConfig {
        let config = AiConfig {
            enabled: false,
            mcp_enabled: false,
            mcp_http_enabled: enabled,
            mcp_http_port: port,
            autonomy: AutonomyMode::Confirm,
            provider: AiProviderConfig::default(),
            capabilities: AiCapabilities::default(),
            ..Default::default()
        };
        ai::save_config_file(save_dir, &config).expect("save config");
        config
    }

    #[tokio::test]
    async fn serves_streamable_http_and_stops() {
        let dir = tempfile::tempdir().expect("tempdir");
        let runtime = test_runtime(dir.path());
        // Reserve a free port, then release it for the server.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        drop(listener);
        let config = http_config(true, port, dir.path());

        let manager = McpHttpManager::new();
        manager.apply(&runtime, &config).await;
        let status = manager.status().await;
        assert!(
            status.running,
            "server should be running: {:?}",
            status.error
        );
        assert_eq!(status.port, Some(port));

        let client = reqwest::Client::new();
        let base = format!("http://127.0.0.1:{port}");
        let health = client
            .get(format!("{base}/health"))
            .send()
            .await
            .expect("health");
        assert_eq!(health.status(), reqwest::StatusCode::OK);

        let init = client
            .post(format!("{base}/mcp"))
            .json(&json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": { "protocolVersion": "2024-11-05" }
            }))
            .send()
            .await
            .expect("initialize");
        assert_eq!(init.status(), reqwest::StatusCode::OK);
        assert!(
            init.headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| value.starts_with("application/json"))
        );
        let init_body: Value = init.json().await.expect("json");
        assert_eq!(init_body["result"]["serverInfo"]["name"], "modbus-tool");

        // Notification: no id, must be accepted without a response body.
        let notify = client
            .post(format!("{base}/mcp"))
            .json(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
            .send()
            .await
            .expect("notify");
        assert_eq!(notify.status(), reqwest::StatusCode::ACCEPTED);

        let listed = client
            .post(format!("{base}/mcp"))
            .json(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }))
            .send()
            .await
            .expect("tools/list");
        let listed_body: Value = listed.json().await.expect("json");
        let tools = listed_body["result"]["tools"].as_array().expect("tools");
        assert!(
            tools
                .iter()
                .any(|tool| tool["name"] == "workspace_snapshot")
        );

        let call = client
            .post(format!("{base}/mcp"))
            .json(&json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": { "name": "workspace_snapshot", "arguments": {} }
            }))
            .send()
            .await
            .expect("tools/call");
        let call_body: Value = call.json().await.expect("json");
        assert_eq!(call_body["result"]["isError"], false);

        let get = client.get(format!("{base}/mcp")).send().await.expect("get");
        assert_eq!(get.status(), reqwest::StatusCode::METHOD_NOT_ALLOWED);

        manager.stop().await;
        assert!(!manager.status().await.running);
    }

    #[tokio::test]
    async fn disabled_config_stops_listener() {
        let dir = tempfile::tempdir().expect("tempdir");
        let runtime = test_runtime(dir.path());
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        drop(listener);
        let manager = McpHttpManager::new();
        let enabled = http_config(true, port, dir.path());
        manager.apply(&runtime, &enabled).await;
        assert!(manager.status().await.running);
        let disabled = http_config(false, port, dir.path());
        manager.apply(&runtime, &disabled).await;
        assert!(!manager.status().await.running);
        assert!(manager.status().await.error.is_none());
        manager.stop().await;
    }
}
