//! SSH/SFTP transport abstraction.
//!
//! The engine talks to hosts through [`RemoteHost`]. The production
//! implementation uses russh/russh-sftp; unit tests can provide in-memory
//! fakes.

use std::path::{Path, PathBuf};
use std::time::Duration;

use async_trait::async_trait;

use crate::error::Result;

pub mod ssh;

#[derive(Debug, Clone)]
pub struct SshHost {
    pub ip: String,
    pub port: u16,
    pub user: String,
    pub code: String,
    pub auth: HostAuth,
}

#[derive(Debug, Clone)]
pub enum HostAuth {
    Password(String),
    Key {
        path: PathBuf,
        passphrase: Option<String>,
    },
}

#[derive(Debug, Clone, Default)]
pub enum HostKeyPolicy {
    #[default]
    AcceptAny,
    KnownHosts {
        path: PathBuf,
        strict: bool,
    },
}

#[derive(Debug, Clone, Default)]
pub struct ConnectOptions {
    pub timeout: Duration,
    pub retries: u32,
    pub host_key_policy: HostKeyPolicy,
}

#[derive(Debug, Clone)]
pub enum CommandStatus {
    Exited(i32),
    TimedOut(Duration),
    TransportError(String),
    SessionClosed(String),
}

#[derive(Debug, Clone)]
pub struct CommandOutput {
    pub stdout: String,
    pub stderr: String,
    pub status: CommandStatus,
}

impl CommandOutput {
    pub fn success(&self) -> bool {
        matches!(self.status, CommandStatus::Exited(0))
    }

    pub fn exit_code(&self) -> i32 {
        match self.status {
            CommandStatus::Exited(code) => code,
            CommandStatus::TimedOut(_)
            | CommandStatus::TransportError(_)
            | CommandStatus::SessionClosed(_) => -1,
        }
    }

    pub fn error_text(&self) -> Option<String> {
        match &self.status {
            CommandStatus::Exited(0) => None,
            CommandStatus::Exited(code) => Some(format!("命令退出码 {code}")),
            CommandStatus::TimedOut(duration) => Some(format!(
                "步骤执行超时：命令超过 {}s 仍未结束（远端进程可能仍在运行）",
                duration.as_secs()
            )),
            CommandStatus::TransportError(detail) => Some(detail.clone()),
            CommandStatus::SessionClosed(detail) => Some(format!(
                "SSH 会话在命令返回退出状态前关闭（主机可能重启/断网，或远端进程被系统杀死；这不是命令本身的退出码）: {detail}"
            )),
        }
    }
}

#[async_trait]
pub trait RemoteHost: Send + Sync {
    fn host(&self) -> &SshHost;

    async fn run(&self, command: &str, timeout: Option<Duration>) -> CommandOutput;

    async fn upload_file(&self, local: &Path, remote: &str) -> Result<()>;
    async fn upload_dir(&self, local: &Path, remote: &str) -> Result<()>;
    async fn download_file(&self, remote: &str, local: &Path) -> Result<()>;
    async fn download_dir(&self, remote: &str, local: &Path) -> Result<()>;
    async fn read_file(&self, remote: &str, max: usize) -> Result<Vec<u8>>;
    async fn read_file_tail(&self, remote: &str, max: usize) -> Result<String>;
    async fn write_file(&self, remote: &str, content: &[u8]) -> Result<()>;
    async fn file_exists(&self, remote: &str) -> Result<bool>;
    async fn is_dir(&self, remote: &str) -> Result<bool>;
    async fn mkdir_all(&self, remote: &str) -> Result<()>;
    async fn rename(&self, from: &str, to: &str) -> Result<()>;
    async fn remove_file(&self, remote: &str) -> Result<()>;
    async fn copy_file(&self, from: &str, to: &str) -> Result<()>;
    async fn chmod(&self, remote: &str, mode: &str) -> Result<()>;
    async fn chown(&self, remote: &str, owner: &str, group: &str) -> Result<()>;
    async fn close(&self);
}
