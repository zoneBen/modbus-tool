use std::path::{Path, PathBuf};
use std::sync::Mutex;

use rusqlite::Connection;

use crate::tools::model::{ToolErrorDto, ToolResult};

#[derive(Clone, Debug)]
pub struct AutomationPaths {
    pub root: PathBuf,
}

impl AutomationPaths {
    pub fn new(app_data_dir: &Path) -> Self {
        Self {
            root: app_data_dir.join("automation"),
        }
    }

    pub fn ensure(&self) -> ToolResult<()> {
        std::fs::create_dir_all(self.tasks_dir())
            .map_err(|error| ToolErrorDto::new("automationStore", error.to_string()))?;
        std::fs::create_dir_all(self.history_dir())
            .map_err(|error| ToolErrorDto::new("automationStore", error.to_string()))?;
        Ok(())
    }

    pub fn tasks_dir(&self) -> PathBuf {
        self.root.join("tasks")
    }

    pub fn history_dir(&self) -> PathBuf {
        self.root.join("history")
    }

    pub fn db_path(&self) -> PathBuf {
        self.root.join("automation.db")
    }

    pub fn task_version_dir(&self, task_code: &str, md5: &str) -> PathBuf {
        self.tasks_dir().join(task_code).join(md5)
    }

    pub fn run_dir(&self, run_id: &str) -> PathBuf {
        self.history_dir().join(run_id)
    }

    pub fn run_log_dir(&self, run_id: &str) -> PathBuf {
        self.run_dir(run_id).join("log")
    }
}

pub struct AutomationDb {
    pub(crate) connection: Mutex<Connection>,
}

impl AutomationDb {
    pub fn open(path: &Path) -> ToolResult<Self> {
        let connection = Connection::open(path)
            .map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?;
        connection
            .execute_batch(
                r#"
                PRAGMA journal_mode = WAL;
                CREATE TABLE IF NOT EXISTS projects (
                    id TEXT PRIMARY KEY,
                    name TEXT NOT NULL,
                    soft TEXT NOT NULL DEFAULT '',
                    os TEXT NOT NULL DEFAULT '',
                    arch TEXT NOT NULL DEFAULT '',
                    created_at_ms INTEGER NOT NULL
                );
                CREATE TABLE IF NOT EXISTS project_hosts (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    project_id TEXT NOT NULL,
                    profile_id TEXT NOT NULL DEFAULT '',
                    name TEXT NOT NULL DEFAULT '',
                    ip TEXT NOT NULL,
                    port INTEGER NOT NULL DEFAULT 22,
                    username TEXT NOT NULL,
                    auth TEXT NOT NULL DEFAULT 'password',
                    key_path TEXT NOT NULL DEFAULT '',
                    code TEXT NOT NULL DEFAULT ''
                );
                CREATE INDEX IF NOT EXISTS idx_project_hosts_project
                    ON project_hosts(project_id);
                CREATE TABLE IF NOT EXISTS history_records (
                    history_id TEXT PRIMARY KEY,
                    project_id TEXT NOT NULL DEFAULT '',
                    project_name TEXT NOT NULL DEFAULT '',
                    task_code TEXT NOT NULL DEFAULT '',
                    task_name TEXT NOT NULL DEFAULT '',
                    md5 TEXT NOT NULL DEFAULT '',
                    command TEXT NOT NULL DEFAULT '',
                    params_json TEXT NOT NULL DEFAULT '{}',
                    output_log TEXT NOT NULL DEFAULT '',
                    selected_hosts_json TEXT NOT NULL DEFAULT '[]',
                    status TEXT NOT NULL DEFAULT 'failed',
                    started_at_ms INTEGER NOT NULL DEFAULT 0,
                    finished_at_ms INTEGER NOT NULL DEFAULT 0,
                    log_uploaded INTEGER NOT NULL DEFAULT 0,
                    result_json TEXT NOT NULL DEFAULT '{}'
                );
                CREATE INDEX IF NOT EXISTS idx_history_started
                    ON history_records(started_at_ms DESC);
                CREATE TABLE IF NOT EXISTS host_audit_records (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    history_id TEXT NOT NULL,
                    host_ip TEXT NOT NULL,
                    host_code TEXT NOT NULL DEFAULT '',
                    task_name TEXT NOT NULL DEFAULT '',
                    step_index INTEGER NOT NULL DEFAULT 0,
                    step_label TEXT NOT NULL DEFAULT '',
                    status TEXT NOT NULL DEFAULT '',
                    reason TEXT NOT NULL DEFAULT '',
                    stdout_tail TEXT NOT NULL DEFAULT '',
                    error TEXT NOT NULL DEFAULT '',
                    timestamp_ms INTEGER NOT NULL DEFAULT 0,
                    log_file TEXT NOT NULL DEFAULT ''
                );
                CREATE INDEX IF NOT EXISTS idx_host_audit_history
                    ON host_audit_records(history_id);
                CREATE INDEX IF NOT EXISTS idx_host_audit_host
                    ON host_audit_records(host_ip, timestamp_ms DESC);
                "#,
            )
            .map_err(|error| ToolErrorDto::new("automationDb", error.to_string()))?;
        Ok(Self {
            connection: Mutex::new(connection),
        })
    }

    pub(crate) fn lock(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.connection
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }
}

/// Reject task-code / file names that could escape the automation root.
pub fn safe_segment(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && !value.contains('/')
        && !value.contains('\\')
        && !value.contains(':')
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}
