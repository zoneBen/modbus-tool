use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use russh::client::{self, Handle};
use russh::keys::{PrivateKeyWithHashAlg, PublicKey, load_secret_key};
use russh::{ChannelMsg, Disconnect};
use russh_sftp::client::SftpSession;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

use crate::error::{EngineError, Result};
use crate::executor::jobcmd::is_sudo_failure;
use crate::executor::sudo::escape_shell_arg;
use crate::transport::{
    CommandOutput, CommandStatus, ConnectOptions, HostAuth, HostKeyPolicy, RemoteHost, SshHost,
};

pub struct SshConnection {
    host: SshHost,
    handle: Handle<ClientHandler>,
}

struct ClientHandler {
    host: String,
    port: u16,
    policy: HostKeyPolicy,
    warning: Option<String>,
}

impl client::Handler for ClientHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        server_public_key: &PublicKey,
    ) -> std::result::Result<bool, Self::Error> {
        match &self.policy {
            HostKeyPolicy::AcceptAny => Ok(true),
            HostKeyPolicy::KnownHosts { path, strict } => {
                match verify_known_host(path, &self.host, self.port, server_public_key) {
                    KnownHostResult::Match => Ok(true),
                    KnownHostResult::Mismatch => {
                        if *strict {
                            Ok(false)
                        } else {
                            self.warning = Some(format!(
                                "⚠️ 警告: {} 的主机密钥与 known_hosts 中记录不符（宽松模式下继续连接，建议检查）",
                                self.host
                            ));
                            Ok(true)
                        }
                    }
                    KnownHostResult::Unknown => {
                        if *strict {
                            Ok(false)
                        } else {
                            self.warning = Some(format!(
                                "⚠️ 首次连接 {}，主机不在 known_hosts 中（宽松模式下继续连接）",
                                self.host
                            ));
                            Ok(true)
                        }
                    }
                }
            }
        }
    }
}

enum KnownHostResult {
    Match,
    Mismatch,
    Unknown,
}

fn verify_known_host(path: &Path, host: &str, port: u16, key: &PublicKey) -> KnownHostResult {
    let Ok(content) = std::fs::read_to_string(path) else {
        return KnownHostResult::Unknown;
    };
    let Ok(openssh) = key.to_openssh() else {
        return KnownHostResult::Unknown;
    };
    let mut parts = openssh.split_whitespace();
    let key_type = parts.next().unwrap_or_default();
    let key_blob = parts.next().unwrap_or_default();

    let bracketed = format!("[{host}]:{port}");
    let mut saw_host = false;
    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 3 {
            continue;
        }
        let (patterns, type_field, blob) = (fields[0], fields[1], fields[2]);
        if type_field != key_type {
            continue;
        }
        let host_matches = patterns.split(',').any(|pattern| {
            let pattern = pattern.strip_prefix('!').unwrap_or(pattern);
            pattern == host || pattern == bracketed || (port == 22 && pattern == host)
        });
        if !host_matches {
            continue;
        }
        saw_host = true;
        if blob == key_blob {
            return KnownHostResult::Match;
        }
    }
    if saw_host {
        KnownHostResult::Mismatch
    } else {
        KnownHostResult::Unknown
    }
}

impl SshConnection {
    pub async fn connect(host: SshHost, options: ConnectOptions) -> Result<Self> {
        let mut attempt = 0u32;
        loop {
            match Self::connect_once(host.clone(), options.clone()).await {
                Ok(connection) => return Ok(connection),
                Err(error) if attempt < options.retries => {
                    attempt += 1;
                    let backoff = std::time::Duration::from_secs(1u64 << attempt.min(5));
                    tokio::time::sleep(backoff).await;
                    let _ = error;
                }
                Err(error) => return Err(error),
            }
        }
    }

    async fn connect_once(host: SshHost, options: ConnectOptions) -> Result<Self> {
        let config = Arc::new(client::Config {
            inactivity_timeout: None,
            keepalive_interval: Some(Duration::from_secs(30)),
            keepalive_max: 3,
            nodelay: true,
            ..client::Config::default()
        });
        let handler = ClientHandler {
            host: host.ip.clone(),
            port: host.port,
            policy: options.host_key_policy.clone(),
            warning: None,
        };
        let timeout = if options.timeout.is_zero() {
            Duration::from_secs(30)
        } else {
            options.timeout
        };
        let mut handle = tokio::time::timeout(
            timeout,
            client::connect(config, (host.ip.as_str(), host.port), handler),
        )
        .await
        .map_err(|_| EngineError::new(format!("连接 {}:{} 超时", host.ip, host.port)))?
        .map_err(|error| {
            EngineError::new(format!("SSH 连接 {}:{} 失败: {error}", host.ip, host.port))
        })?;

        let authenticated = match &host.auth {
            HostAuth::Password(password) => handle
                .authenticate_password(&host.user, password)
                .await
                .map_err(|error| EngineError::new(format!("SSH 认证失败: {error}")))?
                .success(),
            HostAuth::Key { path, passphrase } => {
                let key = load_secret_key(path, passphrase.as_deref()).map_err(|error| {
                    EngineError::new(format!("读取密钥 {} 失败: {error}", path.display()))
                })?;
                let hash = handle
                    .best_supported_rsa_hash()
                    .await
                    .map_err(|error| EngineError::new(format!("SSH 认证失败: {error}")))?
                    .flatten();
                handle
                    .authenticate_publickey(
                        &host.user,
                        PrivateKeyWithHashAlg::new(Arc::new(key), hash),
                    )
                    .await
                    .map_err(|error| EngineError::new(format!("SSH 认证失败: {error}")))?
                    .success()
            }
        };
        if !authenticated {
            let _ = handle
                .disconnect(Disconnect::ByApplication, "auth failed", "en")
                .await;
            return Err(EngineError::new(format!(
                "SSH 认证失败：服务器拒绝了 {}@{} 的凭据",
                host.user, host.ip
            )));
        }

        Ok(Self { host, handle })
    }

    async fn sftp(&self) -> Result<SftpSession> {
        let channel = self
            .handle
            .channel_open_session()
            .await
            .map_err(|error| EngineError::new(format!("打开 SFTP 通道失败: {error}")))?;
        channel
            .request_subsystem(true, "sftp")
            .await
            .map_err(|error| EngineError::new(format!("请求 SFTP 子系统失败: {error}")))?;
        SftpSession::new(channel.into_stream())
            .await
            .map_err(|error| EngineError::new(format!("初始化 SFTP 失败: {error}")))
    }

    fn clean_remote(path: &str) -> String {
        path.trim().replace('\\', "/")
    }
}

#[async_trait]
impl RemoteHost for SshConnection {
    fn host(&self) -> &SshHost {
        &self.host
    }

    async fn run(&self, command: &str, timeout: Option<Duration>) -> CommandOutput {
        let channel = match self.handle.channel_open_session().await {
            Ok(channel) => channel,
            Err(error) => {
                return CommandOutput {
                    stdout: String::new(),
                    stderr: String::new(),
                    status: CommandStatus::TransportError(format!("打开 SSH 会话失败: {error}")),
                };
            }
        };
        if let Err(error) = channel.exec(true, command).await {
            return CommandOutput {
                stdout: String::new(),
                stderr: String::new(),
                status: CommandStatus::TransportError(format!("执行命令失败: {error}")),
            };
        }

        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let mut exit_status = None;
        let mut channel = channel;
        let deadline = timeout.map(|timeout| tokio::time::Instant::now() + timeout);
        loop {
            let message = match deadline {
                Some(deadline) => {
                    let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
                    if remaining.is_zero() {
                        return CommandOutput {
                            stdout: String::from_utf8_lossy(&stdout).into_owned(),
                            stderr: String::from_utf8_lossy(&stderr).into_owned(),
                            status: CommandStatus::TimedOut(timeout.unwrap_or_default()),
                        };
                    }
                    match tokio::time::timeout(remaining, channel.wait()).await {
                        Ok(message) => message,
                        Err(_) => {
                            let _ = channel.close().await;
                            return CommandOutput {
                                stdout: String::from_utf8_lossy(&stdout).into_owned(),
                                stderr: String::from_utf8_lossy(&stderr).into_owned(),
                                status: CommandStatus::TimedOut(timeout.unwrap_or_default()),
                            };
                        }
                    }
                }
                None => channel.wait().await,
            };
            let Some(message) = message else {
                break;
            };
            match message {
                ChannelMsg::Data { data } => stdout.extend_from_slice(&data),
                ChannelMsg::ExtendedData { data, ext } => {
                    if ext == 1 {
                        stderr.extend_from_slice(&data);
                    }
                }
                ChannelMsg::ExitStatus { exit_status: code } => exit_status = Some(code),
                ChannelMsg::ExitSignal { .. } => {}
                ChannelMsg::Eof | ChannelMsg::Close => {}
                _ => {}
            }
        }

        let stdout = String::from_utf8_lossy(&stdout).into_owned();
        let stderr = String::from_utf8_lossy(&stderr).into_owned();
        let status = match exit_status {
            Some(code) => CommandStatus::Exited(code as i32),
            None => {
                let detail = if is_sudo_failure(&stderr) {
                    format!("sudo 执行失败: {}", stderr.trim())
                } else {
                    "远端命令未返回退出状态".to_owned()
                };
                CommandStatus::SessionClosed(detail)
            }
        };
        CommandOutput {
            stdout,
            stderr,
            status,
        }
    }

    async fn upload_file(&self, local: &Path, remote: &str) -> Result<()> {
        let sftp = self.sftp().await?;
        let remote = Self::clean_remote(remote);
        if let Some(parent) = std::path::Path::new(&remote).parent() {
            let parent = parent.to_string_lossy().to_string();
            if !parent.is_empty() {
                mkdir_all_sftp(&sftp, &parent).await?;
            }
        }
        let mut source = tokio::fs::File::open(local).await.map_err(|error| {
            EngineError::new(format!("读取本地文件 {} 失败: {error}", local.display()))
        })?;
        let mut target = sftp
            .create(&remote)
            .await
            .map_err(|error| EngineError::new(format!("创建远端文件 {remote} 失败: {error}")))?;
        tokio::io::copy(&mut source, &mut target)
            .await
            .map_err(|error| EngineError::new(format!("上传 {remote} 失败: {error}")))?;
        target
            .close()
            .await
            .map_err(|error| EngineError::new(format!("关闭远端文件 {remote} 失败: {error}")))
    }

    async fn upload_dir(&self, local: &Path, remote: &str) -> Result<()> {
        let sftp = self.sftp().await?;
        let base = Self::clean_remote(remote);
        upload_dir_sftp(&sftp, local, &base).await
    }

    async fn download_file(&self, remote: &str, local: &Path) -> Result<()> {
        let sftp = self.sftp().await?;
        let remote = Self::clean_remote(remote);
        let mut source = sftp
            .open(&remote)
            .await
            .map_err(|error| EngineError::new(format!("打开远端文件 {remote} 失败: {error}")))?;
        if let Some(parent) = local.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        let mut target = tokio::fs::File::create(local).await.map_err(|error| {
            EngineError::new(format!("创建本地文件 {} 失败: {error}", local.display()))
        })?;
        tokio::io::copy(&mut source, &mut target)
            .await
            .map_err(|error| EngineError::new(format!("下载 {remote} 失败: {error}")))?;
        target.flush().await?;
        Ok(())
    }

    async fn download_dir(&self, remote: &str, local: &Path) -> Result<()> {
        let sftp = self.sftp().await?;
        download_dir_sftp(&sftp, &Self::clean_remote(remote), local).await
    }

    async fn read_file(&self, remote: &str, max: usize) -> Result<Vec<u8>> {
        let sftp = self.sftp().await?;
        let remote = Self::clean_remote(remote);
        let Ok(mut file) = sftp.open(&remote).await else {
            return Ok(Vec::new());
        };
        let mut buffer = Vec::new();
        let mut limited = (&mut file).take(max as u64);
        limited.read_to_end(&mut buffer).await?;
        Ok(buffer)
    }

    async fn read_file_tail(&self, remote: &str, max: usize) -> Result<String> {
        let sftp = self.sftp().await?;
        let remote = Self::clean_remote(remote);
        let Ok(mut file) = sftp.open(&remote).await else {
            return Ok(String::new());
        };
        let metadata = file
            .metadata()
            .await
            .map_err(|error| EngineError::new(format!("读取远端文件信息失败: {error}")))?;
        if metadata.len() > max as u64 {
            file.seek(std::io::SeekFrom::Start(metadata.len() - max as u64))
                .await
                .map_err(|error| EngineError::new(format!("定位远端文件失败: {error}")))?;
        }
        let mut buffer = Vec::new();
        file.read_to_end(&mut buffer).await?;
        Ok(String::from_utf8_lossy(&buffer).into_owned())
    }

    async fn write_file(&self, remote: &str, content: &[u8]) -> Result<()> {
        let sftp = self.sftp().await?;
        let remote = Self::clean_remote(remote);
        if let Some(parent) = std::path::Path::new(&remote).parent() {
            let parent = parent.to_string_lossy().to_string();
            if !parent.is_empty() {
                mkdir_all_sftp(&sftp, &parent).await?;
            }
        }
        let mut file = sftp
            .create(&remote)
            .await
            .map_err(|error| EngineError::new(format!("创建远端文件 {remote} 失败: {error}")))?;
        file.write_all(content).await?;
        file.close().await?;
        Ok(())
    }

    async fn file_exists(&self, remote: &str) -> Result<bool> {
        let sftp = self.sftp().await?;
        sftp.try_exists(Self::clean_remote(remote))
            .await
            .map_err(|error| EngineError::new(format!("检查远端路径 {remote} 失败: {error}")))
    }

    async fn is_dir(&self, remote: &str) -> Result<bool> {
        let sftp = self.sftp().await?;
        match sftp.metadata(Self::clean_remote(remote)).await {
            Ok(metadata) => Ok(metadata.is_dir()),
            Err(_) => Ok(false),
        }
    }

    async fn mkdir_all(&self, remote: &str) -> Result<()> {
        let sftp = self.sftp().await?;
        mkdir_all_sftp(&sftp, &Self::clean_remote(remote)).await
    }

    async fn rename(&self, from: &str, to: &str) -> Result<()> {
        let sftp = self.sftp().await?;
        let from = Self::clean_remote(from);
        let to = Self::clean_remote(to);
        match sftp.rename(&from, &to).await {
            Ok(()) => Ok(()),
            Err(first_error) => {
                // Plain SFTP RENAME refuses to overwrite an existing target on
                // most OpenSSH servers. `mv -f` performs the atomic replacement
                // in one syscall on the remote side.
                let command = format!(
                    "mv -f {} {}",
                    escape_shell_arg(&from),
                    escape_shell_arg(&to)
                );
                let output = self.run(&command, None).await;
                if output.success() {
                    Ok(())
                } else {
                    Err(EngineError::new(format!(
                        "重命名 {from} -> {to} 失败: {first_error}; {}",
                        output.error_text().unwrap_or_default()
                    )))
                }
            }
        }
    }

    async fn remove_file(&self, remote: &str) -> Result<()> {
        let sftp = self.sftp().await?;
        sftp.remove_file(Self::clean_remote(remote))
            .await
            .map_err(|error| EngineError::new(format!("删除 {remote} 失败: {error}")))
    }

    async fn copy_file(&self, from: &str, to: &str) -> Result<()> {
        let command = format!("cp -p {} {}", escape_shell_arg(from), escape_shell_arg(to));
        let output = self.run(&command, None).await;
        if output.success() {
            Ok(())
        } else {
            Err(EngineError::new(format!(
                "复制 {} -> {} 失败: {}",
                from,
                to,
                output.error_text().unwrap_or_default()
            )))
        }
    }

    async fn chmod(&self, remote: &str, mode: &str) -> Result<()> {
        let output = self
            .run(
                &format!("chmod {} {}", mode, escape_shell_arg(remote)),
                None,
            )
            .await;
        if output.success() {
            Ok(())
        } else {
            Err(EngineError::new(format!(
                "设置权限 {remote} 失败: {}",
                output.error_text().unwrap_or_default()
            )))
        }
    }

    async fn chown(&self, remote: &str, owner: &str, group: &str) -> Result<()> {
        let spec = if group.is_empty() {
            owner.to_owned()
        } else {
            format!("{owner}:{group}")
        };
        let output = self
            .run(
                &format!("chown {} {}", spec, escape_shell_arg(remote)),
                None,
            )
            .await;
        if output.success() {
            Ok(())
        } else {
            Err(EngineError::new(format!(
                "设置属主 {remote} 失败: {}",
                output.error_text().unwrap_or_default()
            )))
        }
    }

    async fn close(&self) {
        let _ = self
            .handle
            .disconnect(Disconnect::ByApplication, "", "en")
            .await;
    }
}

async fn mkdir_all_sftp(sftp: &SftpSession, path: &str) -> Result<()> {
    let path = path.trim();
    if path.is_empty() || path == "/" || path == "." {
        return Ok(());
    }
    let mut current = PathBuf::new();
    for part in path.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        current.push(part);
        let candidate = current.to_string_lossy().to_string();
        let candidate = if path.starts_with('/') {
            format!("/{candidate}")
        } else {
            candidate
        };
        if sftp.try_exists(&candidate).await.unwrap_or(false) {
            continue;
        }
        match sftp.create_dir(&candidate).await {
            Ok(()) => {}
            Err(_) if sftp.try_exists(&candidate).await.unwrap_or(false) => {}
            Err(error) => {
                return Err(EngineError::new(format!(
                    "创建远端目录 {candidate} 失败: {error}"
                )));
            }
        }
    }
    Ok(())
}

async fn upload_dir_sftp(sftp: &SftpSession, local: &Path, remote_base: &str) -> Result<()> {
    mkdir_all_sftp(sftp, remote_base).await?;
    let mut entries = tokio::fs::read_dir(local).await.map_err(|error| {
        EngineError::new(format!("读取本地目录 {} 失败: {error}", local.display()))
    })?;
    while let Some(entry) = entries.next_entry().await? {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let remote = format!("{}/{}", remote_base.trim_end_matches('/'), name);
        let file_type = entry.file_type().await?;
        if file_type.is_dir() {
            Box::pin(upload_dir_sftp(sftp, &path, &remote)).await?;
        } else {
            let mut source = tokio::fs::File::open(&path).await?;
            let mut target = sftp.create(&remote).await.map_err(|error| {
                EngineError::new(format!("创建远端文件 {remote} 失败: {error}"))
            })?;
            tokio::io::copy(&mut source, &mut target).await?;
            target.close().await?;
        }
    }
    Ok(())
}

async fn download_dir_sftp(sftp: &SftpSession, remote: &str, local: &Path) -> Result<()> {
    tokio::fs::create_dir_all(local).await?;
    let entries = sftp
        .read_dir(remote)
        .await
        .map_err(|error| EngineError::new(format!("读取远端目录 {remote} 失败: {error}")))?;
    for entry in entries {
        let name = entry.file_name().to_string();
        let remote_path = entry.path();
        let local_path = local.join(&name);
        if entry.file_type().is_dir() {
            Box::pin(download_dir_sftp(sftp, &remote_path, &local_path)).await?;
        } else {
            let mut source = sftp.open(&remote_path).await.map_err(|error| {
                EngineError::new(format!("打开远端文件 {remote_path} 失败: {error}"))
            })?;
            let mut target = tokio::fs::File::create(&local_path).await?;
            tokio::io::copy(&mut source, &mut target).await?;
            target.flush().await?;
        }
    }
    Ok(())
}
