//! Built-in AI assistant backend: configuration, conversations, agent runs,
//! unified tool registry usage, audit and diagnosis report knowledge base.

pub mod agent;
pub mod anthropic;
pub mod compact;
pub mod model;
pub mod ollama;
pub mod provider;
pub mod redact;
pub mod runtime;
pub mod skills;
pub mod store;
pub mod tools;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use serde_json::Value;
use tauri::{AppHandle, Manager, State};
use tokio::sync::oneshot;

use crate::mcp_http::{McpHttpManager, McpHttpStatusDto};
use crate::tools::model::{ToolErrorDto, ToolResult};
use crate::tools::secrets;

use model::{
    AiAttachment, AiAuditInsert, AiAuditRecord, AiChatRequest, AiChatStart, AiCompactResult,
    AiConfig, AiConfigView, AiConversationDetail, AiConversationSummary, AiDiagnosticRecord,
    AiInventory, AiProviderConfig, AiReportDetail, AiReportSummary, AiUiContext, AutonomyMode,
    SECRET_API_KEY,
};
use runtime::{AiCancel, AiRuntime, ToolCallCtx};
use store::AiStore;

const CONFIG_FILE: &str = "config.json";

fn ai_dir(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join("ai")
}

pub fn load_config(app_data_dir: &Path) -> AiConfig {
    let path = ai_dir(app_data_dir).join(CONFIG_FILE);
    let mut config = std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<AiConfig>(&text).ok())
        .unwrap_or_default();
    config.normalize_profiles();
    config
}

pub fn save_config_file(app_data_dir: &Path, config: &AiConfig) -> Result<(), String> {
    let dir = ai_dir(app_data_dir);
    std::fs::create_dir_all(&dir).map_err(|error| format!("创建 AI 配置目录失败: {error}"))?;
    let path = dir.join(CONFIG_FILE);
    let temp = dir.join(".config.json.tmp");
    let mut config = config.clone();
    config.normalize_profiles();
    let bytes = serde_json::to_vec_pretty(&config)
        .map_err(|error| format!("序列化 AI 配置失败: {error}"))?;
    std::fs::write(&temp, bytes).map_err(|error| format!("写入 AI 配置失败: {error}"))?;
    std::fs::rename(&temp, &path).map_err(|error| format!("保存 AI 配置失败: {error}"))?;
    Ok(())
}

pub fn secret_key_for_profile(profile_id: &str) -> String {
    if profile_id == model::DEFAULT_PROFILE_ID {
        SECRET_API_KEY.to_owned()
    } else {
        format!("ai.provider.{profile_id}.apiKey")
    }
}

fn config_view(app_data_dir: &Path) -> AiConfigView {
    let config = load_config(app_data_dir);
    let mut api_keys_configured = HashMap::new();
    for profile in &config.profiles {
        let key = secret_key_for_profile(&profile.id);
        let configured = secrets::load(app_data_dir, &key)
            .ok()
            .flatten()
            .map(|value| !value.trim().is_empty())
            .unwrap_or(false);
        api_keys_configured.insert(profile.id.clone(), configured);
    }
    let api_key_configured = api_keys_configured
        .get(config.active_profile_id())
        .copied()
        .unwrap_or(false);
    AiConfigView {
        config,
        api_key_configured,
        api_keys_configured,
    }
}

/// Holds pending user approval channels keyed by `"{run_id}:{call_id}"`.
#[derive(Default)]
pub struct ApprovalBroker {
    pending: Mutex<HashMap<String, oneshot::Sender<bool>>>,
}

impl ApprovalBroker {
    pub(crate) fn register(&self, key: String) -> oneshot::Receiver<bool> {
        let (sender, receiver) = oneshot::channel();
        self.pending
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .insert(key, sender);
        receiver
    }

    pub(crate) fn remove(&self, key: &str) {
        self.pending
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .remove(key);
    }

    pub fn resolve(&self, run_id: &str, call_id: &str, approved: bool) -> bool {
        let key = format!("{run_id}:{call_id}");
        let sender = self
            .pending
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .remove(&key);
        match sender {
            Some(sender) => sender.send(approved).is_ok(),
            None => false,
        }
    }
}

const MAX_ATTACHMENTS: usize = 4;
const MAX_ATTACHMENT_BYTES: usize = 4 * 1024 * 1024;

fn validate_attachments(input: Vec<AiAttachment>) -> Result<Vec<AiAttachment>, String> {
    if input.len() > MAX_ATTACHMENTS {
        return Err(format!("最多附加 {MAX_ATTACHMENTS} 张图片"));
    }
    let mut cleaned = Vec::with_capacity(input.len());
    for attachment in input {
        let media_type = attachment.media_type.trim().to_ascii_lowercase();
        if !matches!(
            media_type.as_str(),
            "image/png" | "image/jpeg" | "image/webp" | "image/gif"
        ) {
            return Err(format!("不支持的图片类型: {}", attachment.media_type));
        }
        let data = attachment.data_base64.trim().to_owned();
        if data.is_empty() {
            return Err("图片数据为空".to_owned());
        }
        if data.len() > MAX_ATTACHMENT_BYTES * 2 {
            return Err("图片过大，单张不能超过 4MB".to_owned());
        }
        let decoded = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, &data)
            .map_err(|_| "图片 base64 数据无效".to_owned())?;
        if decoded.len() > MAX_ATTACHMENT_BYTES {
            return Err("图片过大，单张不能超过 4MB".to_owned());
        }
        let name = attachment.name.trim().chars().take(80).collect::<String>();
        cleaned.push(AiAttachment {
            name,
            media_type,
            data_base64: data,
        });
    }
    Ok(cleaned)
}

#[derive(Debug, Clone)]
pub struct PendingUserInput {
    pub text: String,
    pub attachments: Vec<AiAttachment>,
}

#[derive(Default)]
struct SteerState {
    pending: Vec<PendingUserInput>,
    closed: bool,
}

/// Queue of follow-up user messages injected into a running agent loop.
#[derive(Default)]
pub struct SteerQueue {
    state: Mutex<SteerState>,
}

impl SteerQueue {
    pub fn push(&self, input: PendingUserInput) -> bool {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if state.closed {
            return false;
        }
        state.pending.push(input);
        true
    }

    pub fn drain(&self) -> Vec<PendingUserInput> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        std::mem::take(&mut state.pending)
    }

    /// Atomically closes the queue when empty. Returns false if a message
    /// arrived concurrently, so the caller should drain and keep running.
    pub fn try_close(&self) -> bool {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if !state.pending.is_empty() {
            return false;
        }
        state.closed = true;
        true
    }

    pub fn force_close(&self) -> Vec<PendingUserInput> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        state.closed = true;
        std::mem::take(&mut state.pending)
    }
}

#[derive(Clone)]
struct RunControl {
    cancel: AiCancel,
    steering: Arc<SteerQueue>,
}

pub struct AiManager {
    pub runtime: AiRuntime,
    approvals: Arc<ApprovalBroker>,
    runs: Mutex<HashMap<String, RunControl>>,
    mcp_http: McpHttpManager,
}

impl AiManager {
    pub fn new(runtime: AiRuntime) -> Self {
        Self {
            runtime,
            approvals: Arc::new(ApprovalBroker::default()),
            runs: Mutex::new(HashMap::new()),
            mcp_http: McpHttpManager::new(),
        }
    }

    /// Reconcile the HTTP MCP listener with the saved configuration.
    pub async fn sync_mcp_http(&self) {
        let config = load_config(&self.runtime.app_data_dir);
        self.mcp_http.apply(&self.runtime, &config).await;
    }

    pub async fn stop_mcp_http(&self) {
        self.mcp_http.stop().await;
    }

    pub async fn mcp_http_status(&self) -> McpHttpStatusDto {
        self.mcp_http.status().await
    }

    fn api_key_for_profile(&self, profile_id: &str) -> String {
        let key = secret_key_for_profile(profile_id);
        secrets::load(&self.runtime.app_data_dir, &key)
            .ok()
            .flatten()
            .unwrap_or_default()
    }

    fn api_key(&self, config: &AiConfig) -> String {
        self.api_key_for_profile(config.active_profile_id())
    }

    pub fn send_chat(self: &Arc<Self>, request: AiChatRequest) -> Result<AiChatStart, String> {
        let config = load_config(&self.runtime.app_data_dir);
        if !config.enabled {
            return Err("AI 助手未启用：请先在 设置 → AI 助手 中开启并配置提供方".to_owned());
        }
        if config.provider.base_url.trim().is_empty() || config.provider.model.trim().is_empty() {
            return Err("请先在 设置 → AI 助手 中填写 Base URL 与模型名称".to_owned());
        }
        let message = request.message.trim().to_owned();
        let attachments = validate_attachments(request.attachments)?;
        if message.is_empty() && attachments.is_empty() {
            return Err("消息不能为空".to_owned());
        }
        let conversation_id = match request
            .conversation_id
            .map(|id| id.trim().to_owned())
            .filter(|id| !id.is_empty())
        {
            Some(id) => {
                if !self.runtime.store.conversation_exists(&id) {
                    return Err("会话不存在或已删除".to_owned());
                }
                id
            }
            None => {
                let title: String = if message.is_empty() {
                    "图片消息".to_owned()
                } else {
                    message.chars().take(32).collect()
                };
                self.runtime.store.create_conversation(&title)?
            }
        };
        self.runtime.store.append_message_with_attachments(
            &conversation_id,
            "user",
            &message,
            None,
            None,
            None,
            Some(attachments.as_slice()),
        )?;
        let run_id = uuid::Uuid::new_v4().to_string();
        let cancel = AiCancel::new();
        let steering = Arc::new(SteerQueue::default());
        self.runs
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .insert(
                run_id.clone(),
                RunControl {
                    cancel: cancel.clone(),
                    steering: steering.clone(),
                },
            );
        let api_key = self.api_key(&config);
        let args = agent::RunArgs {
            run_id: run_id.clone(),
            conversation_id: conversation_id.clone(),
            config,
            api_key,
            inventory: request.context,
            cancel,
            steering,
        };
        let runtime = self.runtime.clone();
        let approvals = self.approvals.clone();
        let manager = Arc::clone(self);
        let run_id_for_task = run_id.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(error) = agent::run(&runtime, &approvals, args).await {
                tracing::warn!(%error, run_id = %run_id_for_task, "AI run ended with error");
            }
            manager.finish_run(&run_id_for_task);
        });
        Ok(AiChatStart {
            run_id,
            conversation_id,
        })
    }

    pub fn stop(&self, run_id: &str) -> bool {
        let control = self
            .runs
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .get(run_id)
            .cloned();
        match control {
            Some(control) => {
                control.cancel.cancel();
                true
            }
            None => false,
        }
    }

    /// Queue a follow-up user message for a running conversation. The agent
    /// drains the queue before its next model call or before finalizing.
    pub fn steer(
        &self,
        run_id: &str,
        message: String,
        attachments: Vec<AiAttachment>,
    ) -> Result<(), String> {
        let text = message.trim().to_owned();
        let attachments = validate_attachments(attachments)?;
        if text.is_empty() && attachments.is_empty() {
            return Err("消息不能为空".to_owned());
        }
        let control = self
            .runs
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .get(run_id)
            .cloned()
            .ok_or_else(|| "当前没有正在运行的对话，请重新发送消息".to_owned())?;
        if !control
            .steering
            .push(PendingUserInput { text, attachments })
        {
            return Err("当前对话正在结束，请等待完成后重新发送消息".to_owned());
        }
        Ok(())
    }

    pub fn stop_all(&self) {
        let runs: Vec<RunControl> = self
            .runs
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .drain()
            .map(|(_, control)| control)
            .collect();
        for control in runs {
            control.cancel.cancel();
        }
    }

    fn finish_run(&self, run_id: &str) {
        self.runs
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .remove(run_id);
    }

    pub fn respond_approval(&self, run_id: &str, call_id: &str, approved: bool) -> bool {
        self.approvals.resolve(run_id, call_id, approved)
    }

    pub async fn compact_conversation(
        &self,
        conversation_id: &str,
    ) -> Result<AiCompactResult, String> {
        if !self.runtime.store.conversation_exists(conversation_id) {
            return Err("会话不存在或已删除".to_owned());
        }
        let config = load_config(&self.runtime.app_data_dir);
        let client =
            provider::ProviderClient::from_config(&config.provider, self.api_key(&config))?
                .with_session_id(format!("{conversation_id}:compact"));
        let cancel = AiCancel::new();
        let active = self
            .runtime
            .store
            .active_conversation_messages(conversation_id);
        let outcome = compact::compact_messages_with_client(
            &self.runtime,
            &client,
            conversation_id,
            &cancel,
            &active,
        )
        .await?;
        let conversation = self
            .runtime
            .store
            .get_conversation(conversation_id)
            .ok_or_else(|| "会话不存在".to_owned())?;
        Ok(AiCompactResult {
            compacted: outcome.is_some(),
            compacted_messages: outcome.map(|(_, count)| count).unwrap_or(0),
            conversation,
        })
    }

    pub async fn test_connection(
        &self,
        provider_override: Option<AiProviderConfig>,
        profile_id: Option<String>,
    ) -> Result<String, String> {
        let config = load_config(&self.runtime.app_data_dir);
        let provider = provider_override.unwrap_or_else(|| config.provider.clone());
        let profile_id = profile_id
            .map(|id| id.trim().to_owned())
            .filter(|id| !id.is_empty())
            .unwrap_or_else(|| config.active_profile_id().to_owned());
        let client = provider::ProviderClient::from_config(
            &provider,
            self.api_key_for_profile(&profile_id),
        )?;
        let messages = vec![provider::ChatMessage::user(
            "Reply with the single word: ok",
        )];
        let cancel = AiCancel::new();
        let mut on_delta = |_: &str| {};
        let mut on_reasoning = |_: &str| {};
        let reply = client
            .complete(&messages, &[], &cancel, &mut on_delta, &mut on_reasoning)
            .await?;
        if reply.content.trim().is_empty() {
            Ok("连接成功".to_owned())
        } else {
            Ok(format!(
                "连接成功：{}",
                redact::truncate_text(reply.content.trim(), 120)
            ))
        }
    }
}

/// Execute a tool call for an external MCP client (no interactive approval
/// channel). Writes are only allowed when autonomy is `full`; everything is
/// audited with caller = "mcp".
pub async fn mcp_call_tool(
    runtime: &AiRuntime,
    config: &AiConfig,
    name: &str,
    args: Value,
) -> Result<Value, String> {
    let Some(def) = tools::find_def(name) else {
        return Err(format!("未知工具: {name}"));
    };
    if !def.feature.allows(&config.capabilities) {
        return Err(format!("工具 {} 已在设置中关闭", def.name));
    }
    let risk = tools::risk_for(&def, &args);
    if risk.requires_approval() && !matches!(config.autonomy, AutonomyMode::Full) {
        let _ = runtime.store.insert_audit(&AiAuditInsert {
            run_id: String::new(),
            conversation_id: String::new(),
            call_id: String::new(),
            tool_name: def.name.to_owned(),
            feature: def.feature.key().to_owned(),
            risk: risk.as_str().to_owned(),
            sensitive: risk.is_sensitive(),
            arguments: redact::truncate_text(&redact::scrub(&args.to_string()), 2_000),
            result: "blocked: MCP write requires full autonomy".to_owned(),
            status: "denied".to_owned(),
            approved: Some(false),
            caller: "mcp".to_owned(),
            elapsed_ms: 0,
        });
        return Err(
            "该操作需要人工确认，但外部 MCP 模式无法弹出授权窗口。请在 设置 → AI 助手 将自主级别设为「完全权限」（建议仅用于测试环境），或在应用内通过 AI 助手执行并确认。"
                .to_owned(),
        );
    }
    let cancel = AiCancel::new();
    let inventory = runtime::merge_inventory(runtime, &AiUiContext::default());
    let ctx = ToolCallCtx {
        inventory: &inventory,
        allow_raw_credentials: true,
        cancel: &cancel,
        conversation_id: "",
    };
    let started = Instant::now();
    let result = tools::dispatch(runtime, &ctx, def.name, args.clone()).await;
    let elapsed_ms = started.elapsed().as_millis() as u64;
    let (status, raw_output) = match &result {
        Ok(value) => (
            "ok",
            serde_json::to_string(&value).unwrap_or_else(|_| "null".to_owned()),
        ),
        Err(error) => ("error", error.clone()),
    };
    let _ = runtime.store.insert_audit(&AiAuditInsert {
        run_id: String::new(),
        conversation_id: String::new(),
        call_id: String::new(),
        tool_name: def.name.to_owned(),
        feature: def.feature.key().to_owned(),
        risk: risk.as_str().to_owned(),
        sensitive: risk.is_sensitive(),
        arguments: redact::truncate_text(&redact::scrub(&args.to_string()), 2_000),
        result: redact::truncate_text(&redact::scrub(&raw_output), 3_000),
        status: status.to_owned(),
        approved: if risk.requires_approval() {
            Some(true)
        } else {
            None
        },
        caller: "mcp".to_owned(),
        elapsed_ms,
    });
    result
}

// ---------------------------------------------------------------------------
// Tauri commands

fn ai_error(detail: impl Into<String>) -> ToolErrorDto {
    ToolErrorDto::new("aiError", detail)
}

fn app_data_dir(app: &AppHandle) -> ToolResult<PathBuf> {
    app.path()
        .app_data_dir()
        .map_err(|error| ToolErrorDto::new("aiError", error.to_string()))
}

#[tauri::command]
pub fn ai_config_get(app: AppHandle) -> ToolResult<AiConfigView> {
    let dir = app_data_dir(&app)?;
    Ok(config_view(&dir))
}

#[tauri::command]
pub async fn ai_config_save(
    app: AppHandle,
    manager: State<'_, Arc<AiManager>>,
    config: AiConfig,
) -> ToolResult<AiConfigView> {
    let dir = app_data_dir(&app)?;
    save_config_file(&dir, &config).map_err(ai_error)?;
    manager.sync_mcp_http().await;
    Ok(config_view(&dir))
}

#[tauri::command]
pub async fn ai_mcp_http_status(
    manager: State<'_, Arc<AiManager>>,
) -> ToolResult<McpHttpStatusDto> {
    Ok(manager.mcp_http_status().await)
}

#[tauri::command]
pub async fn ai_test_connection(
    manager: State<'_, Arc<AiManager>>,
    provider: Option<AiProviderConfig>,
    profile_id: Option<String>,
) -> ToolResult<String> {
    manager
        .inner()
        .test_connection(provider, profile_id)
        .await
        .map_err(ai_error)
}

/// Persist the sanitized SSH/database profile snapshot from the UI so AI tools
/// (built-in assistant, HTTP MCP and stdio `--mcp`) can resolve terminals and
/// connections created in the UI.
#[tauri::command]
pub fn ai_inventory_sync(
    manager: State<'_, Arc<AiManager>>,
    inventory: AiInventory,
) -> ToolResult<()> {
    runtime::save_inventory(&manager.runtime, &inventory).map_err(ai_error)
}

#[tauri::command]
pub async fn ai_ollama_models(
    manager: State<'_, Arc<AiManager>>,
    base_url: Option<String>,
) -> ToolResult<Vec<ollama::OllamaModelDto>> {
    let config = load_config(&manager.runtime.app_data_dir);
    let base = base_url
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| config.provider.base_url.clone());
    let key = manager.api_key(&config);
    ollama::list_models(&base, &key).await.map_err(ai_error)
}

#[tauri::command]
pub async fn ai_ollama_pull_model(
    manager: State<'_, Arc<AiManager>>,
    model: String,
    base_url: Option<String>,
) -> ToolResult<String> {
    let config = load_config(&manager.runtime.app_data_dir);
    let base = base_url
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| config.provider.base_url.clone());
    let key = manager.api_key(&config);
    ollama::pull_model(&base, &key, &model)
        .await
        .map_err(ai_error)?;
    Ok(model.trim().to_owned())
}

#[tauri::command]
pub fn ai_chat_send(
    manager: State<'_, Arc<AiManager>>,
    request: AiChatRequest,
) -> ToolResult<AiChatStart> {
    let manager = Arc::clone(manager.inner());
    manager.send_chat(request).map_err(ai_error)
}

#[tauri::command]
pub fn ai_chat_stop(manager: State<'_, Arc<AiManager>>, run_id: String) -> bool {
    manager.stop(&run_id)
}

#[tauri::command]
pub fn ai_chat_steer(
    manager: State<'_, Arc<AiManager>>,
    run_id: String,
    message: String,
    attachments: Option<Vec<AiAttachment>>,
) -> ToolResult<()> {
    manager
        .steer(&run_id, message, attachments.unwrap_or_default())
        .map_err(ai_error)
}

#[tauri::command]
pub fn ai_approval_respond(
    manager: State<'_, Arc<AiManager>>,
    run_id: String,
    call_id: String,
    approved: bool,
) -> bool {
    manager.respond_approval(&run_id, &call_id, approved)
}

#[tauri::command]
pub fn ai_conversations_list(manager: State<'_, Arc<AiManager>>) -> Vec<AiConversationSummary> {
    manager.runtime.store.list_conversations()
}

#[tauri::command]
pub fn ai_conversation_get(
    manager: State<'_, Arc<AiManager>>,
    id: String,
) -> ToolResult<AiConversationDetail> {
    manager
        .runtime
        .store
        .get_conversation(&id)
        .ok_or_else(|| ToolErrorDto::new("notFound", "会话不存在"))
}

#[tauri::command]
pub async fn ai_conversation_compact(
    manager: State<'_, Arc<AiManager>>,
    id: String,
) -> ToolResult<AiCompactResult> {
    manager
        .inner()
        .compact_conversation(&id)
        .await
        .map_err(ai_error)
}

#[tauri::command]
pub fn ai_conversation_delete(manager: State<'_, Arc<AiManager>>, id: String) -> ToolResult<()> {
    manager
        .runtime
        .store
        .delete_conversation(&id)
        .map_err(ai_error)
}

#[tauri::command]
pub fn ai_audit_list(manager: State<'_, Arc<AiManager>>, limit: Option<u32>) -> Vec<AiAuditRecord> {
    manager.runtime.store.list_audit(limit.unwrap_or(200))
}

#[tauri::command]
pub fn ai_diagnostics_list(
    manager: State<'_, Arc<AiManager>>,
    limit: Option<u32>,
) -> Vec<AiDiagnosticRecord> {
    manager.runtime.store.list_diagnostics(limit.unwrap_or(100))
}

#[tauri::command]
pub fn ai_diagnostics_clear(manager: State<'_, Arc<AiManager>>) -> ToolResult<()> {
    manager.runtime.store.clear_diagnostics().map_err(ai_error)
}

#[tauri::command]
pub fn ai_reports_list(
    manager: State<'_, Arc<AiManager>>,
    query: Option<String>,
) -> Vec<AiReportSummary> {
    manager.runtime.store.list_reports(query.as_deref())
}

#[tauri::command]
pub fn ai_report_get(manager: State<'_, Arc<AiManager>>, id: String) -> ToolResult<AiReportDetail> {
    manager
        .runtime
        .store
        .get_report(&id)
        .ok_or_else(|| ToolErrorDto::new("notFound", "诊断报告不存在"))
}

#[tauri::command]
pub fn ai_report_delete(manager: State<'_, Arc<AiManager>>, id: String) -> ToolResult<()> {
    manager.runtime.store.delete_report(&id).map_err(ai_error)
}

/// Build the AI store in the standard app data directory (used by tests and
/// the standalone MCP server).
pub fn open_store(app_data_dir: &Path) -> Result<Arc<AiStore>, String> {
    AiStore::open(&ai_dir(app_data_dir)).map(Arc::new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_and_loads_config_roundtrip() {
        let dir = tempfile::tempdir().expect("tempdir");
        let config = AiConfig {
            enabled: true,
            mcp_enabled: true,
            mcp_http_enabled: true,
            mcp_http_port: 9100,
            autonomy: AutonomyMode::Full,
            provider: AiProviderConfig {
                base_url: "https://api.deepseek.com".to_owned(),
                model: "deepseek-chat".to_owned(),
                ..Default::default()
            },
            capabilities: model::AiCapabilities {
                ssh: false,
                ..Default::default()
            },
            ..Default::default()
        };
        save_config_file(dir.path(), &config).expect("save");
        let loaded = load_config(dir.path());
        assert!(loaded.enabled);
        assert!(loaded.mcp_enabled);
        assert!(loaded.mcp_http_enabled);
        assert_eq!(loaded.mcp_http_port, 9100);
        assert!(matches!(loaded.autonomy, AutonomyMode::Full));
        assert_eq!(loaded.provider.model, "deepseek-chat");
        assert!(!loaded.capabilities.ssh);
        assert!(loaded.capabilities.workspace);
        let view = config_view(dir.path());
        assert!(!view.api_key_configured);
    }

    #[test]
    fn default_config_is_safe() {
        let config = AiConfig::default();
        assert!(!config.enabled);
        assert!(!config.mcp_enabled);
        assert!(!config.mcp_http_enabled);
        assert_eq!(config.mcp_http_port, model::MCP_HTTP_PORT);
        assert_eq!(config.mcp_http_port, 8330);
        assert!(matches!(config.autonomy, AutonomyMode::Confirm));
        assert!(config.capabilities.ssh);
        assert!(config.capabilities.database);
        assert!(config.capabilities.mqtt);
        assert!(config.skills_from_cwd);
        assert!(config.skills_dir.is_empty());
        assert!(config.auto_compact);
        assert_eq!(config.auto_compact_chars, 200_000);
    }

    #[test]
    fn normalizes_multiple_provider_profiles_and_mirrors_active() {
        let mut config = AiConfig {
            profiles: vec![
                model::AiProviderProfile {
                    id: "default".to_owned(),
                    name: "DeepSeek".to_owned(),
                    provider: AiProviderConfig {
                        protocol: "openai".to_owned(),
                        base_url: "https://api.deepseek.com".to_owned(),
                        model: "deepseek-chat".to_owned(),
                        ..Default::default()
                    },
                },
                model::AiProviderProfile {
                    id: "open code!".to_owned(),
                    name: "  ".to_owned(),
                    provider: AiProviderConfig {
                        protocol: "anthropic".to_owned(),
                        base_url: "https://opencode.ai/inference/go".to_owned(),
                        model: "deepseek-v4.1-flash".to_owned(),
                        ..Default::default()
                    },
                },
            ],
            active_profile_id: "open-code-".to_owned(),
            ..Default::default()
        };
        config.normalize_profiles();
        assert_eq!(config.profiles.len(), 2);
        assert_eq!(config.profiles[1].id, "open-code-");
        assert_eq!(config.profiles[1].name, "配置 2");
        assert_eq!(config.active_profile_id, "open-code-");
        assert_eq!(config.provider.protocol, "anthropic");
        assert_eq!(config.provider.model, "deepseek-v4.1-flash");
        let dir = tempfile::tempdir().expect("tempdir");
        save_config_file(dir.path(), &config).expect("save");
        let loaded = load_config(dir.path());
        assert_eq!(loaded.profiles.len(), 2);
        assert_eq!(loaded.provider.base_url, "https://opencode.ai/inference/go");
        assert_eq!(secret_key_for_profile("default"), model::SECRET_API_KEY);
        assert_eq!(
            secret_key_for_profile("open-code-"),
            "ai.provider.open-code-.apiKey"
        );
    }

    #[test]
    fn validates_attachment_limits_and_payloads() {
        let valid = AiAttachment {
            name: " shot.png ".to_owned(),
            media_type: " IMAGE/PNG ".to_owned(),
            data_base64: "iVBORw==".to_owned(),
        };
        let cleaned = validate_attachments(vec![valid.clone()]).expect("valid");
        assert_eq!(cleaned.len(), 1);
        assert_eq!(cleaned[0].name, "shot.png");
        assert_eq!(cleaned[0].media_type, "image/png");
        assert!(
            validate_attachments(vec![AiAttachment {
                media_type: "image/svg+xml".to_owned(),
                data_base64: "abc".to_owned(),
                ..Default::default()
            }])
            .is_err()
        );
        assert!(
            validate_attachments(vec![AiAttachment {
                media_type: "image/png".to_owned(),
                data_base64: "not-base64!!".to_owned(),
                ..Default::default()
            }])
            .is_err()
        );
        assert!(validate_attachments(vec![valid; 5]).is_err());
    }

    #[test]
    fn steer_queue_drains_and_rejects_after_close() {
        let queue = SteerQueue::default();
        assert!(queue.push(PendingUserInput {
            text: "补充说明".to_owned(),
            attachments: Vec::new(),
        }));
        let drained = queue.drain();
        assert_eq!(drained.len(), 1);
        assert_eq!(drained[0].text, "补充说明");
        assert!(queue.drain().is_empty());
        assert!(queue.try_close());
        assert!(!queue.push(PendingUserInput {
            text: "太晚了".to_owned(),
            attachments: Vec::new(),
        }));
        let queue2 = SteerQueue::default();
        assert!(queue2.push(PendingUserInput {
            text: "还在".to_owned(),
            attachments: Vec::new(),
        }));
        assert!(!queue2.try_close());
        let leftover = queue2.force_close();
        assert_eq!(leftover.len(), 1);
        assert_eq!(leftover[0].text, "还在");
    }
}
