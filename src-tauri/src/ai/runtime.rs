//! Shared runtime dependencies, cancellation primitive and saved-target
//! resolution for both the built-in assistant and the MCP server.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Value, json};
use tokio::sync::Notify;

use crate::automation::AutomationManager;
use crate::event::EventBus;
use crate::network::NetworkManager;
use crate::scan::ScanManager;
use crate::session::SessionManager;
use crate::tools::model::{DbConnectInput, ToolErrorDto};
use crate::tools::secrets;
use crate::tools::{
    DatabaseManager, FileServerManager, MqttManager, SshSessionManager, ToolsManager,
};

use super::model::{AiDbProfileRef, AiInventory, AiUiContext};
use super::store::AiStore;

const APP_IDENTIFIER: &str = "com.zoneben.modbus-tool";

/// Cancellation primitive shared by a running agent loop and its tool calls.
#[derive(Clone)]
pub struct AiCancel {
    flag: Arc<AtomicBool>,
    notify: Arc<Notify>,
}

impl Default for AiCancel {
    fn default() -> Self {
        Self::new()
    }
}

impl AiCancel {
    pub fn new() -> Self {
        Self {
            flag: Arc::new(AtomicBool::new(false)),
            notify: Arc::new(Notify::new()),
        }
    }

    pub fn cancel(&self) {
        self.flag.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }

    /// Resolves once [`Self::cancel`] has been called (or immediately if it
    /// already was).
    pub async fn cancelled(&self) {
        loop {
            if self.is_cancelled() {
                return;
            }
            let notified = self.notify.notified();
            if self.is_cancelled() {
                return;
            }
            notified.await;
        }
    }
}

/// Backend state shared by the registry tools.
#[derive(Clone)]
pub struct AiRuntime {
    pub sessions: Arc<SessionManager>,
    pub scans: Arc<ScanManager>,
    pub network: Arc<NetworkManager>,
    pub tools: Arc<ToolsManager>,
    pub fileserver: Arc<FileServerManager>,
    pub mqtt: Arc<MqttManager>,
    pub ssh: Arc<SshSessionManager>,
    pub database: Arc<DatabaseManager>,
    pub automation: Arc<AutomationManager>,
    pub bus: EventBus,
    pub app_data_dir: PathBuf,
    pub store: Arc<AiStore>,
}

/// Per-run context handed to each tool invocation.
#[derive(Clone, Copy)]
pub struct ToolCallCtx<'a> {
    pub inventory: &'a AiUiContext,
    pub allow_raw_credentials: bool,
    pub cancel: &'a AiCancel,
    pub conversation_id: &'a str,
}

/// Resolve the Tauri app data directory without an `AppHandle` (used by the
/// standalone `--mcp` stdio mode). Matches `app.path().app_data_dir()`.
pub fn default_app_data_dir() -> PathBuf {
    if let Ok(value) = std::env::var("MODBUS_TOOL_APP_DATA_DIR")
        && !value.trim().is_empty()
    {
        return PathBuf::from(value);
    }
    #[cfg(target_os = "windows")]
    if let Ok(appdata) = std::env::var("APPDATA")
        && !appdata.trim().is_empty()
    {
        return PathBuf::from(appdata).join(APP_IDENTIFIER);
    }
    #[cfg(target_os = "macos")]
    if let Ok(home) = std::env::var("HOME")
        && !home.trim().is_empty()
    {
        return PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join(APP_IDENTIFIER);
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Ok(xdg) = std::env::var("XDG_DATA_HOME")
            && !xdg.trim().is_empty()
        {
            return PathBuf::from(xdg).join(APP_IDENTIFIER);
        }
        if let Ok(home) = std::env::var("HOME")
            && !home.trim().is_empty()
        {
            return PathBuf::from(home)
                .join(".local")
                .join("share")
                .join(APP_IDENTIFIER);
        }
    }
    PathBuf::from(".").join(APP_IDENTIFIER)
}

pub fn load_secret(runtime: &AiRuntime, key: &str) -> Option<String> {
    secrets::load(&runtime.app_data_dir, key)
        .ok()
        .flatten()
        .filter(|value| !value.is_empty())
}

// ---------------------------------------------------------------------------
// UI profile inventory sync

const INVENTORY_FILE: &str = "ai-inventory.json";

/// Persist the SSH/database profile snapshot sent by the frontend so the
/// built-in assistant, HTTP MCP server and stdio `--mcp` process all see the
/// terminals configured in the SSH console and the database page.
pub fn save_inventory(runtime: &AiRuntime, inventory: &AiInventory) -> Result<(), String> {
    std::fs::create_dir_all(&runtime.app_data_dir)
        .map_err(|error| format!("创建数据目录失败: {error}"))?;
    let path = runtime.app_data_dir.join(INVENTORY_FILE);
    let payload = serde_json::to_vec_pretty(inventory)
        .map_err(|error| format!("序列化配置快照失败: {error}"))?;
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, payload).map_err(|error| format!("写入配置快照失败: {error}"))?;
    std::fs::rename(&temp, &path).map_err(|error| format!("保存配置快照失败: {error}"))
}

pub fn load_saved_inventory(runtime: &AiRuntime) -> AiInventory {
    std::fs::read(runtime.app_data_dir.join(INVENTORY_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<AiInventory>(&bytes).ok())
        .unwrap_or_default()
}

/// Merge the request inventory with the persisted snapshot. Profiles from the
/// request win by id; persisted entries fill in terminals added after the
/// request context was captured (or for MCP callers without any context).
pub fn merge_inventory(runtime: &AiRuntime, inventory: &AiUiContext) -> AiUiContext {
    let saved = load_saved_inventory(runtime);
    let mut merged = inventory.clone();
    for profile in saved.ssh_profiles {
        if !merged.ssh_profiles.iter().any(|item| item.id == profile.id) {
            merged.ssh_profiles.push(profile);
        }
    }
    for profile in saved.db_profiles {
        if !merged.db_profiles.iter().any(|item| item.id == profile.id) {
            merged.db_profiles.push(profile);
        }
    }
    merged
}

fn load_first_secret(runtime: &AiRuntime, keys: &[String]) -> Option<String> {
    keys.iter().find_map(|key| load_secret(runtime, key))
}

// ---------------------------------------------------------------------------
// Named target resolution

#[derive(Debug, Clone, PartialEq, Eq)]
struct SshCandidate {
    id: String,
    name: String,
    host: String,
    port: u16,
    username: String,
    auth: String,
    key_path: String,
    code: String,
    profile_id: String,
    source: String,
    project_name: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ResolvedSshTarget {
    pub name: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub auth: String,
    pub password: Option<String>,
    pub key_path: Option<String>,
    pub key_passphrase: Option<String>,
}

fn normalize(value: &str) -> String {
    value
        .chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn collect_ssh_candidates(runtime: &AiRuntime, inventory: &AiUiContext) -> Vec<SshCandidate> {
    let mut candidates: Vec<SshCandidate> = Vec::new();
    for profile in &inventory.ssh_profiles {
        candidates.push(SshCandidate {
            id: profile.id.clone(),
            name: profile.name.clone(),
            host: profile.host.trim().to_owned(),
            port: profile.port,
            username: profile.username.trim().to_owned(),
            auth: profile.auth.clone(),
            key_path: profile.key_path.trim().to_owned(),
            code: profile.code.clone(),
            profile_id: profile.id.clone(),
            source: "ssh-profile".to_owned(),
            project_name: None,
        });
    }
    if let Ok(projects) = runtime.automation.projects_list() {
        for project in projects {
            for host in project.hosts {
                let profile_id = host.profile_id.clone();
                candidates.push(SshCandidate {
                    id: format!("{}:{}", project.id, host.ip),
                    name: if host.name.trim().is_empty() {
                        host.ip.clone()
                    } else {
                        host.name.clone()
                    },
                    host: host.ip.trim().to_owned(),
                    port: host.port,
                    username: host.username.trim().to_owned(),
                    auth: host.auth.clone(),
                    key_path: host.key_path.trim().to_owned(),
                    code: host.code.clone(),
                    profile_id,
                    source: "project-host".to_owned(),
                    project_name: Some(project.name.clone()),
                });
            }
        }
    }
    // Prefer SSH profiles over project snapshots when they describe the same
    // host with the same name, and drop exact duplicates.
    candidates.sort_by_key(|candidate| match candidate.source.as_str() {
        "ssh-profile" => 0,
        _ => 1,
    });
    let mut deduped: Vec<SshCandidate> = Vec::new();
    for candidate in candidates {
        let duplicate = deduped.iter().any(|existing| {
            normalize(&existing.name) == normalize(&candidate.name)
                && existing.host.eq_ignore_ascii_case(&candidate.host)
                && existing.port == candidate.port
                && existing.username == candidate.username
        });
        if !duplicate {
            deduped.push(candidate);
        }
    }
    deduped
}

fn score_candidate(query: &str, candidate: &SshCandidate) -> u32 {
    let raw = query.trim().to_lowercase();
    if candidate.id.to_lowercase() == raw {
        return 100;
    }
    if !candidate.host.is_empty() && candidate.host.to_lowercase() == raw {
        return 95;
    }
    let normalized = normalize(query);
    if normalized.is_empty() {
        return 0;
    }
    let name = normalize(&candidate.name);
    if !name.is_empty() && name == normalized {
        return 95;
    }
    if name.chars().count() >= 2
        && normalized.chars().count() >= 2
        && (name.contains(&normalized) || normalized.contains(&name))
    {
        return 80;
    }
    if let Some(project) = &candidate.project_name {
        let project = normalize(project);
        if !project.is_empty() && project == normalized {
            return 75;
        }
        if project.chars().count() >= 2
            && normalized.chars().count() >= 2
            && (project.contains(&normalized) || normalized.contains(&project))
        {
            return 65;
        }
    }
    0
}

fn pick_candidate<'a>(
    query: &str,
    candidates: &'a [SshCandidate],
) -> Result<&'a SshCandidate, String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        let names = candidates
            .iter()
            .map(|candidate| candidate.name.as_str())
            .collect::<Vec<_>>()
            .join("、");
        return Err(format!(
            "未指定目标主机。请在参数 target 中填写已配置的主机名称，例如：{names}"
        ));
    }
    let mut scored: Vec<(u32, &SshCandidate)> = candidates
        .iter()
        .map(|candidate| (score_candidate(trimmed, candidate), candidate))
        .filter(|(score, _)| *score > 0)
        .collect();
    scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    let Some((best_score, _)) = scored.first() else {
        let names = candidates
            .iter()
            .map(|candidate| {
                if candidate.name.is_empty() {
                    candidate.host.as_str()
                } else {
                    candidate.name.as_str()
                }
            })
            .collect::<Vec<_>>()
            .join("、");
        return Err(format!(
            "未找到已配置的主机“{trimmed}”。可用的已配置主机：{}。如需使用新主机，请先在 SSH 或项目主机配置中添加并保存凭据。",
            if names.is_empty() {
                "（暂无）"
            } else {
                &names
            }
        ));
    };
    let winners: Vec<&SshCandidate> = scored
        .iter()
        .filter(|(score, _)| score == best_score)
        .map(|(_, candidate)| *candidate)
        .collect();
    if winners.len() > 1 {
        let names = winners
            .iter()
            .map(|candidate| format!("{} ({})", candidate.name, candidate.host))
            .collect::<Vec<_>>()
            .join("、");
        return Err(format!(
            "“{trimmed}”匹配到多个已配置主机：{names}。请指定更完整的主机名称。"
        ));
    }
    Ok(winners[0])
}

/// Describe configured hosts for the `ssh_targets` tool (no secrets).
pub fn describe_ssh_targets(runtime: &AiRuntime, inventory: &AiUiContext) -> Vec<Value> {
    collect_ssh_candidates(runtime, inventory)
        .into_iter()
        .map(|candidate| {
            let has_secret = if candidate.auth == "key" {
                !candidate.key_path.is_empty()
            } else {
                load_first_secret(
                    runtime,
                    &[
                        format!("ssh:{}:password", candidate.profile_id),
                        format!("automation:host:{}:password", candidate.profile_id),
                    ],
                )
                .is_some()
            };
            json!({
                "name": candidate.name,
                "host": candidate.host,
                "port": candidate.port,
                "username": candidate.username,
                "auth": candidate.auth,
                "code": candidate.code,
                "project": candidate.project_name,
                "source": candidate.source,
                "hasSavedCredential": has_secret,
            })
        })
        .collect()
}

/// Resolve a configured host name/id to concrete connection parameters,
/// loading saved credentials from the local SecretStore.
pub fn resolve_ssh_target(
    runtime: &AiRuntime,
    inventory: &AiUiContext,
    query: &str,
) -> Result<ResolvedSshTarget, String> {
    let candidates = collect_ssh_candidates(runtime, inventory);
    let candidate = pick_candidate(query, &candidates)?.clone();
    resolve_candidate(runtime, inventory, &candidate)
}

fn resolve_candidate(
    runtime: &AiRuntime,
    inventory: &AiUiContext,
    candidate: &SshCandidate,
) -> Result<ResolvedSshTarget, String> {
    let profile_id = candidate.profile_id.clone();
    let mut key_path = candidate.key_path.clone();
    if key_path.trim().is_empty()
        && let Some(profile) = inventory
            .ssh_profiles
            .iter()
            .find(|profile| profile.id == profile_id || profile.id == candidate.id)
    {
        key_path = profile.key_path.trim().to_owned();
    }
    let is_key = candidate.auth.eq_ignore_ascii_case("key");
    let password = if is_key {
        None
    } else {
        if profile_id.trim().is_empty() {
            return Err(format!(
                "主机“{}”未关联已保存的凭据，无法自动登录。请先在 SSH 配置或项目主机中保存密码。",
                candidate.name
            ));
        }
        Some(
            load_first_secret(
                runtime,
                &[
                    format!("ssh:{profile_id}:password"),
                    format!("automation:host:{profile_id}:password"),
                ],
            )
            .ok_or_else(|| {
                format!(
                    "主机“{}”未保存密码，无法自动登录。请在 SSH 设置中开启“保存密码”并重新连接一次。",
                    candidate.name
                )
            })?,
        )
    };
    let key_passphrase = if is_key {
        load_first_secret(
            runtime,
            &[
                format!("ssh:{profile_id}:passphrase"),
                format!("automation:host:{profile_id}:passphrase"),
            ],
        )
    } else {
        None
    };
    if is_key && key_path.trim().is_empty() {
        return Err(format!(
            "主机“{}”使用密钥认证，但未配置私钥路径。",
            candidate.name
        ));
    }
    Ok(ResolvedSshTarget {
        name: candidate.name.clone(),
        host: candidate.host.clone(),
        port: candidate.port,
        username: candidate.username.clone(),
        auth: candidate.auth.clone(),
        password,
        key_path: if is_key {
            Some(key_path.trim().to_owned())
        } else {
            None
        },
        key_passphrase,
    })
}

// ---------------------------------------------------------------------------
// Database targets

fn resolve_db_profile<'a>(
    query: &str,
    profiles: &'a [AiDbProfileRef],
) -> Result<&'a AiDbProfileRef, String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        let names = profiles
            .iter()
            .map(|profile| profile.name.as_str())
            .collect::<Vec<_>>()
            .join("、");
        return Err(format!(
            "未指定数据库目标。已配置的数据库连接：{}",
            if names.is_empty() {
                "（暂无）"
            } else {
                &names
            }
        ));
    }
    let raw = trimmed.to_lowercase();
    let normalized = normalize(trimmed);
    let mut scored: Vec<(u32, &AiDbProfileRef)> = profiles
        .iter()
        .filter_map(|profile| {
            let score = if profile.id.to_lowercase() == raw {
                100
            } else if normalize(&profile.name) == normalized && !normalized.is_empty() {
                95
            } else if profile.name.to_lowercase().contains(&raw) && raw.chars().count() >= 2 {
                75
            } else {
                0
            };
            (score > 0).then_some((score, profile))
        })
        .collect();
    scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    let Some((best, _)) = scored.first() else {
        let names = profiles
            .iter()
            .map(|profile| profile.name.as_str())
            .collect::<Vec<_>>()
            .join("、");
        return Err(format!(
            "未找到已配置的数据库连接“{trimmed}”。可用的数据库连接：{}",
            if names.is_empty() {
                "（暂无）"
            } else {
                &names
            }
        ));
    };
    let winners: Vec<&AiDbProfileRef> = scored
        .iter()
        .filter(|(score, _)| score == best)
        .map(|(_, profile)| *profile)
        .collect();
    if winners.len() > 1 {
        let names = winners
            .iter()
            .map(|profile| format!("{} ({})", profile.name, profile.id))
            .collect::<Vec<_>>()
            .join("、");
        return Err(format!(
            "“{trimmed}”匹配到多个数据库连接：{names}。请指定更完整的名称。"
        ));
    }
    Ok(winners[0])
}

pub fn resolve_db_target(
    runtime: &AiRuntime,
    inventory: &AiUiContext,
    query: &str,
) -> Result<(String, DbConnectInput), String> {
    let profile = resolve_db_profile(query, &inventory.db_profiles)?;
    let password = if profile.file_path.trim().is_empty() || profile.engine == "mysql" {
        load_secret(runtime, &format!("db:{}:password", profile.id))
    } else {
        None
    };
    let input = DbConnectInput {
        engine: profile.engine.clone(),
        name: Some(profile.name.clone()),
        host: profile.host.clone(),
        port: profile.port,
        username: profile.username.clone(),
        password,
        database: profile.database.clone(),
        file_path: profile.file_path.clone(),
        create: profile.create,
        tls: profile.tls,
        timeout_ms: 15_000,
    };
    Ok((profile.name.clone(), input))
}

pub fn describe_db_targets(runtime: &AiRuntime, inventory: &AiUiContext) -> Vec<Value> {
    inventory
        .db_profiles
        .iter()
        .map(|profile| {
            let has_secret = load_secret(runtime, &format!("db:{}:password", profile.id)).is_some();
            json!({
                "id": profile.id,
                "name": profile.name,
                "engine": profile.engine,
                "host": profile.host,
                "port": profile.port,
                "username": profile.username,
                "database": profile.database,
                "filePath": profile.file_path,
                "hasSavedPassword": has_secret,
            })
        })
        .collect()
}

/// Convert a tool error into a plain message for the model.
pub fn error_message(error: ToolErrorDto) -> String {
    format!("{}: {}", error.code, error.detail)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::model::AiSshProfileRef;

    fn candidate(name: &str, host: &str, project: Option<&str>) -> SshCandidate {
        SshCandidate {
            id: format!("id-{name}"),
            name: name.to_owned(),
            host: host.to_owned(),
            port: 22,
            username: "root".to_owned(),
            auth: "password".to_owned(),
            key_path: String::new(),
            code: "888888".to_owned(),
            profile_id: format!("profile-{name}"),
            source: "project-host".to_owned(),
            project_name: project.map(str::to_owned),
        }
    }

    #[test]
    fn matches_named_host_and_normalizes_spacing() {
        let candidates = vec![
            candidate("展厅主机", "192.168.1.20", Some("展厅")),
            candidate("产线网关", "192.168.1.30", Some("产线")),
        ];
        let picked = pick_candidate("展厅 主机", &candidates).expect("match");
        assert_eq!(picked.host, "192.168.1.20");
        let by_project = pick_candidate("展厅", &candidates).expect("project match");
        assert_eq!(by_project.name, "展厅主机");
        let by_ip = pick_candidate("192.168.1.30", &candidates).expect("ip match");
        assert_eq!(by_ip.name, "产线网关");
    }

    #[test]
    fn rejects_unknown_and_ambiguous_hosts() {
        let candidates = vec![
            candidate("展厅主机 A", "192.168.1.20", Some("展厅")),
            candidate("展厅主机 B", "192.168.1.21", Some("展厅")),
        ];
        let ambiguous = pick_candidate("展厅", &candidates).expect_err("ambiguous");
        assert!(ambiguous.contains("多个"));
        let unknown = pick_candidate("不存在的设备", &candidates).expect_err("unknown");
        assert!(unknown.contains("未找到"));
    }

    #[test]
    fn resolves_database_profile_by_name() {
        let profiles = vec![
            AiDbProfileRef {
                id: "db-1".to_owned(),
                name: "业务库".to_owned(),
                engine: "mysql".to_owned(),
                ..Default::default()
            },
            AiDbProfileRef {
                id: "db-2".to_owned(),
                name: "日志库".to_owned(),
                engine: "sqlite".to_owned(),
                ..Default::default()
            },
        ];
        let picked = resolve_db_profile("业务库", &profiles).expect("match");
        assert_eq!(picked.id, "db-1");
        assert!(resolve_db_profile("未知库", &profiles).is_err());
    }

    fn test_runtime(dir: &std::path::Path) -> AiRuntime {
        let bus = crate::event::event_bus();
        let store = AiStore::open(&dir.join("ai")).map(Arc::new).expect("store");
        let automation = Arc::new(
            crate::automation::AutomationManager::new(dir, bus.clone()).expect("automation"),
        );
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

    #[test]
    fn merges_saved_ui_inventory_into_context() {
        let dir = tempfile::tempdir().expect("tempdir");
        let runtime = test_runtime(dir.path());
        let saved = AiInventory {
            ssh_profiles: vec![AiSshProfileRef {
                id: "ssh-1".to_owned(),
                name: "展厅主机".to_owned(),
                host: "10.0.0.10".to_owned(),
                port: 22,
                username: "root".to_owned(),
                auth: "password".to_owned(),
                key_path: String::new(),
                code: "888888".to_owned(),
                has_saved_password: true,
            }],
            db_profiles: vec![AiDbProfileRef {
                id: "db-1".to_owned(),
                name: "业务库".to_owned(),
                engine: "mysql".to_owned(),
                ..Default::default()
            }],
        };
        save_inventory(&runtime, &saved).expect("save inventory");

        let merged = merge_inventory(&runtime, &AiUiContext::default());
        assert_eq!(merged.ssh_profiles.len(), 1);
        assert_eq!(merged.ssh_profiles[0].name, "展厅主机");
        assert_eq!(merged.db_profiles.len(), 1);
        let targets = describe_ssh_targets(&runtime, &merged);
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0]["host"], "10.0.0.10");
        let db_targets = describe_db_targets(&runtime, &merged);
        assert_eq!(db_targets[0]["name"], "业务库");

        // Request context wins by id, saved entries fill in the rest.
        let request = AiUiContext {
            ssh_profiles: vec![AiSshProfileRef {
                name: "重命名主机".to_owned(),
                ..saved.ssh_profiles[0].clone()
            }],
            ..Default::default()
        };
        let merged = merge_inventory(&runtime, &request);
        assert_eq!(merged.ssh_profiles.len(), 1);
        assert_eq!(merged.ssh_profiles[0].name, "重命名主机");
        assert_eq!(merged.db_profiles.len(), 1);
    }
}
