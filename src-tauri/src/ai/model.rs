//! Serializable models, events and configuration for the AI subsystem.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// SecretStore key holding the OpenAI-compatible API key.
pub const SECRET_API_KEY: &str = "ai.provider.apiKey";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum AutonomyMode {
    /// Every write / sensitive tool call must be confirmed in the UI.
    #[default]
    Confirm,
    /// Test-environment mode: write calls run without asking (still audited).
    Full,
}

impl AutonomyMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Confirm => "confirm",
            Self::Full => "full",
        }
    }
}

/// Logical feature grouping used for per-capability switches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolFeature {
    Workspace,
    Scans,
    NetworkTools,
    Ssh,
    Database,
    Mqtt,
    Automation,
    Fileserver,
    Knowledge,
    LocalFiles,
}

impl ToolFeature {
    pub fn key(self) -> &'static str {
        match self {
            Self::Workspace => "workspace",
            Self::Scans => "scans",
            Self::NetworkTools => "networkTools",
            Self::Ssh => "ssh",
            Self::Database => "database",
            Self::Mqtt => "mqtt",
            Self::Automation => "automation",
            Self::Fileserver => "fileserver",
            Self::Knowledge => "knowledge",
            Self::LocalFiles => "localFiles",
        }
    }

    pub fn allows(self, caps: &AiCapabilities) -> bool {
        match self {
            Self::Workspace => caps.workspace,
            Self::Scans => caps.scans,
            Self::NetworkTools => caps.network_tools,
            Self::Ssh => caps.ssh,
            Self::Database => caps.database,
            Self::Mqtt => caps.mqtt,
            Self::Automation => caps.automation,
            Self::Fileserver => caps.fileserver,
            Self::Knowledge => true,
            Self::LocalFiles => caps.local_files,
        }
    }
}

/// Risk level of a tool call; drives the approval gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolRisk {
    /// Pure inspection, no side effects.
    Read,
    /// Network / reversible activity such as scanning or connecting.
    Active,
    /// State-changing operation that requires confirmation in confirm mode.
    Write,
    /// High-impact operation (data loss, disconnect, overwrite) requiring
    /// confirmation with an extra warning.
    Sensitive,
}

impl ToolRisk {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Active => "active",
            Self::Write => "write",
            Self::Sensitive => "sensitive",
        }
    }

    pub fn requires_approval(self) -> bool {
        matches!(self, Self::Write | Self::Sensitive)
    }

    pub fn is_sensitive(self) -> bool {
        matches!(self, Self::Sensitive)
    }
}

fn default_true() -> bool {
    true
}

fn default_ai_timeout_ms() -> u64 {
    120_000
}

fn default_max_steps() -> u32 {
    12
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiProviderConfig {
    /// "openai" (OpenAI-compatible /chat/completions, default) or "anthropic"
    /// (Anthropic Messages API, compatible with Claude Code ANTHROPIC_BASE_URL).
    #[serde(default)]
    pub protocol: String,
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub model: String,
    #[serde(default = "default_ai_timeout_ms")]
    pub timeout_ms: u64,
    #[serde(default)]
    pub max_tokens: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiProviderProfile {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub provider: AiProviderConfig,
}

pub const DEFAULT_PROFILE_ID: &str = "default";
pub const MCP_HTTP_PORT: u16 = 8330;
const MAX_PROVIDER_PROFILES: usize = 20;

fn default_mcp_http_port() -> u16 {
    MCP_HTTP_PORT
}

impl Default for AiProviderConfig {
    fn default() -> Self {
        Self {
            protocol: String::new(),
            base_url: String::new(),
            model: String::new(),
            timeout_ms: default_ai_timeout_ms(),
            max_tokens: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiCapabilities {
    #[serde(default = "default_true")]
    pub workspace: bool,
    #[serde(default = "default_true")]
    pub scans: bool,
    #[serde(default = "default_true")]
    pub network_tools: bool,
    #[serde(default = "default_true")]
    pub ssh: bool,
    #[serde(default = "default_true")]
    pub database: bool,
    #[serde(default = "default_true")]
    pub mqtt: bool,
    #[serde(default = "default_true")]
    pub automation: bool,
    #[serde(default = "default_true")]
    pub fileserver: bool,
    /// Basic local filesystem tools (read/write/edit/copy/move/delete text files).
    #[serde(default = "default_true")]
    pub local_files: bool,
}

impl Default for AiCapabilities {
    fn default() -> Self {
        Self {
            workspace: true,
            scans: true,
            network_tools: true,
            ssh: true,
            database: true,
            mqtt: true,
            automation: true,
            fileserver: true,
            local_files: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub mcp_enabled: bool,
    /// Serve MCP over Streamable HTTP on all interfaces (LAN accessible).
    #[serde(default)]
    pub mcp_http_enabled: bool,
    #[serde(default = "default_mcp_http_port")]
    pub mcp_http_port: u16,
    #[serde(default)]
    pub autonomy: AutonomyMode,
    #[serde(default)]
    pub provider: AiProviderConfig,
    /// Saved provider configurations (API key + base URL + model). The active
    /// profile is selected by `active_profile_id`; `provider` mirrors it.
    #[serde(default)]
    pub profiles: Vec<AiProviderProfile>,
    #[serde(default)]
    pub active_profile_id: String,
    #[serde(default)]
    pub capabilities: AiCapabilities,
    #[serde(default = "default_max_steps")]
    pub max_steps: u32,
    /// Load external markdown skills from `<cwd>/skills` and `<cwd>/.skills`.
    #[serde(default = "default_true")]
    pub skills_from_cwd: bool,
    /// Optional external skill directory (absolute, or relative to cwd).
    #[serde(default)]
    pub skills_dir: String,
    /// Automatically compact older conversation messages into a summary when
    /// the active transcript exceeds `auto_compact_chars`.
    #[serde(default = "default_true")]
    pub auto_compact: bool,
    /// Approximate character count that triggers automatic context compaction.
    #[serde(default = "default_auto_compact_chars")]
    pub auto_compact_chars: u32,
}

fn default_auto_compact_chars() -> u32 {
    200_000
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            mcp_enabled: false,
            mcp_http_enabled: false,
            mcp_http_port: MCP_HTTP_PORT,
            autonomy: AutonomyMode::Confirm,
            provider: AiProviderConfig::default(),
            profiles: Vec::new(),
            active_profile_id: String::new(),
            capabilities: AiCapabilities::default(),
            max_steps: default_max_steps(),
            skills_from_cwd: true,
            skills_dir: String::new(),
            auto_compact: true,
            auto_compact_chars: default_auto_compact_chars(),
        }
    }
}

impl AiConfig {
    /// Ensures `profiles` contains at least one valid profile, migrates the
    /// legacy single-provider config, and keeps `provider` in sync with the
    /// active profile.
    pub fn normalize_profiles(&mut self) {
        if self.profiles.is_empty() {
            let id = {
                let trimmed = self.active_profile_id.trim();
                if trimmed.is_empty() {
                    DEFAULT_PROFILE_ID.to_owned()
                } else {
                    trimmed.to_owned()
                }
            };
            self.profiles.push(AiProviderProfile {
                id: id.clone(),
                name: "默认配置".to_owned(),
                provider: self.provider.clone(),
            });
            self.active_profile_id = id;
        }
        self.profiles.truncate(MAX_PROVIDER_PROFILES);
        let mut used = std::collections::HashSet::new();
        for (index, profile) in self.profiles.iter_mut().enumerate() {
            let mut id = profile.id.trim().to_owned();
            if id.is_empty() {
                id = if index == 0 {
                    DEFAULT_PROFILE_ID.to_owned()
                } else {
                    format!("profile-{}", index + 1)
                };
            }
            id = id
                .chars()
                .map(|ch| {
                    if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                        ch
                    } else {
                        '-'
                    }
                })
                .take(48)
                .collect::<String>();
            if id.is_empty() {
                id = format!("profile-{}", index + 1);
            }
            let base = id.clone();
            let mut suffix = 2;
            while !used.insert(id.clone()) {
                id = format!("{base}-{suffix}");
                suffix += 1;
            }
            profile.id = id;
            if profile.name.trim().is_empty() {
                profile.name = format!("配置 {}", index + 1);
            } else {
                profile.name = profile.name.trim().chars().take(40).collect();
            }
        }
        if self.active_profile_id.trim().is_empty()
            || !self
                .profiles
                .iter()
                .any(|profile| profile.id == self.active_profile_id)
        {
            self.active_profile_id = self.profiles[0].id.clone();
        }
        if let Some(active) = self
            .profiles
            .iter()
            .find(|profile| profile.id == self.active_profile_id)
        {
            self.provider = active.provider.clone();
        }
    }

    pub fn active_profile_id(&self) -> &str {
        let trimmed = self.active_profile_id.trim();
        if trimmed.is_empty() {
            DEFAULT_PROFILE_ID
        } else {
            trimmed
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiConfigView {
    pub config: AiConfig,
    pub api_key_configured: bool,
    pub api_keys_configured: std::collections::HashMap<String, bool>,
}

// ---------------------------------------------------------------------------
// Frontend-provided, sanitized context (never contains credentials).

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSshProfileRef {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub host: String,
    #[serde(default = "default_ssh_port")]
    pub port: u16,
    #[serde(default)]
    pub username: String,
    #[serde(default = "default_auth")]
    pub auth: String,
    #[serde(default)]
    pub key_path: String,
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub has_saved_password: bool,
}

fn default_ssh_port() -> u16 {
    22
}

fn default_auth() -> String {
    "password".to_owned()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiDbProfileRef {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub engine: String,
    #[serde(default)]
    pub host: String,
    #[serde(default = "default_mysql_port")]
    pub port: u16,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub database: String,
    #[serde(default)]
    pub file_path: String,
    #[serde(default)]
    pub create: bool,
    #[serde(default)]
    pub tls: bool,
    #[serde(default)]
    pub has_saved_password: bool,
}

fn default_mysql_port() -> u16 {
    3306
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiMqttBrokerRef {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub host: String,
    #[serde(default = "default_mqtt_port")]
    pub port: u16,
    #[serde(default)]
    pub status: String,
}

fn default_mqtt_port() -> u16 {
    1883
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiAlertRef {
    #[serde(default)]
    pub timestamp: u64,
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub definition_name: String,
    #[serde(default)]
    pub address: u16,
    #[serde(default)]
    pub meaning: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub severity: String,
    #[serde(default)]
    pub value: f64,
    #[serde(default)]
    pub threshold: f64,
    #[serde(default)]
    pub triggered: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiFrameRef {
    #[serde(default)]
    pub timestamp: u64,
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub direction: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub latency_ms: Option<f64>,
}

/// Persisted profile snapshot synced from the UI stores. It lets the built-in
/// assistant and external MCP clients resolve SSH/database profiles configured
/// in the app even when no frontend context is attached to the request.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiInventory {
    #[serde(default)]
    pub ssh_profiles: Vec<AiSshProfileRef>,
    #[serde(default)]
    pub db_profiles: Vec<AiDbProfileRef>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiUiContext {
    #[serde(default)]
    pub ssh_profiles: Vec<AiSshProfileRef>,
    #[serde(default)]
    pub db_profiles: Vec<AiDbProfileRef>,
    #[serde(default)]
    pub mqtt_brokers: Vec<AiMqttBrokerRef>,
    #[serde(default)]
    pub recent_alerts: Vec<AiAlertRef>,
    #[serde(default)]
    pub recent_frames: Vec<AiFrameRef>,
    #[serde(default)]
    pub active_session_id: Option<String>,
    #[serde(default)]
    pub automation_server_url: Option<String>,
    #[serde(default)]
    pub locale: Option<String>,
}

// ---------------------------------------------------------------------------
// Chat / conversation DTOs.

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiAttachment {
    #[serde(default)]
    pub name: String,
    pub media_type: String,
    pub data_base64: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiChatRequest {
    #[serde(default)]
    pub conversation_id: Option<String>,
    pub message: String,
    #[serde(default)]
    pub attachments: Vec<AiAttachment>,
    #[serde(default)]
    pub context: AiUiContext,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiChatStart {
    pub run_id: String,
    pub conversation_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiToolCallRecord {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub arguments: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiMessageDto {
    pub id: String,
    pub conversation_id: String,
    pub role: String,
    pub content: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<AiToolCallRecord>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<AiAttachment>,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiConversationSummary {
    pub id: String,
    pub title: String,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    pub message_count: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiCompactResult {
    pub compacted: bool,
    pub compacted_messages: u32,
    pub conversation: AiConversationDetail,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiConversationDetail {
    pub id: String,
    pub title: String,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    pub messages: Vec<AiMessageDto>,
}

// ---------------------------------------------------------------------------
// Audit DTOs.

#[derive(Debug, Clone)]
pub struct AiAuditInsert {
    pub run_id: String,
    pub conversation_id: String,
    pub call_id: String,
    pub tool_name: String,
    pub feature: String,
    pub risk: String,
    pub sensitive: bool,
    pub arguments: String,
    pub result: String,
    pub status: String,
    pub approved: Option<bool>,
    pub caller: String,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiAuditRecord {
    pub id: i64,
    pub run_id: String,
    pub conversation_id: String,
    pub call_id: String,
    pub tool_name: String,
    pub feature: String,
    pub risk: String,
    pub sensitive: bool,
    pub arguments: Value,
    pub result: String,
    pub status: String,
    pub approved: Option<bool>,
    pub caller: String,
    pub elapsed_ms: u64,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiDiagnosticRecord {
    pub id: i64,
    pub run_id: String,
    pub conversation_id: String,
    pub kind: String,
    pub message: String,
    pub detail: Value,
    pub created_at_ms: i64,
}

// ---------------------------------------------------------------------------
// Diagnosis reports (knowledge base).

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiReportInput {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub problem: String,
    #[serde(default)]
    pub root_cause: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub related_alert_ids: Vec<String>,
    #[serde(default)]
    pub related_history_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiReportSummary {
    pub id: String,
    pub conversation_id: String,
    pub title: String,
    pub problem: String,
    pub root_cause: String,
    pub summary: String,
    pub related_alert_ids: Vec<String>,
    pub related_history_ids: Vec<String>,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiReportDetail {
    pub id: String,
    pub conversation_id: String,
    pub title: String,
    pub problem: String,
    pub root_cause: String,
    pub summary: String,
    pub content: String,
    pub related_alert_ids: Vec<String>,
    pub related_history_ids: Vec<String>,
    pub created_at_ms: i64,
}

// ---------------------------------------------------------------------------
// Events forwarded to the webview.

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiDeltaEvent {
    pub run_id: String,
    pub conversation_id: String,
    pub delta: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiReasoningEvent {
    pub run_id: String,
    pub conversation_id: String,
    pub delta: String,
    pub step: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiToolCallEvent {
    pub run_id: String,
    pub conversation_id: String,
    pub call_id: String,
    pub name: String,
    pub feature: String,
    pub risk: String,
    pub sensitive: bool,
    pub arguments: Value,
    pub summary: String,
    pub needs_approval: bool,
    /// "awaiting_approval" or "running"
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiToolResultEvent {
    pub run_id: String,
    pub conversation_id: String,
    pub call_id: String,
    pub name: String,
    /// "ok", "error" or "denied"
    pub status: String,
    pub output: String,
    pub elapsed_ms: u64,
    pub approved: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiDoneEvent {
    pub run_id: String,
    pub conversation_id: String,
    /// "completed", "cancelled" or "error"
    pub status: String,
    pub error: Option<String>,
}
