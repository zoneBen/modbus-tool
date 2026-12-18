use std::sync::Arc;
use std::time::{Duration, Instant};

use russh::client;
use russh::keys::{PrivateKeyWithHashAlg, PublicKey, load_secret_key};
use russh::{ChannelMsg, Disconnect};

use super::model::{SshInput, SshResultDto, ToolErrorDto, ToolResult};

const MAX_OUTPUT: usize = 2 * 1024 * 1024;

struct AcceptAnyHostKey;

impl client::Handler for AcceptAnyHostKey {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        _server_public_key: &PublicKey,
    ) -> Result<bool, Self::Error> {
        // This is a diagnostic console: the user explicitly targets the host and
        // receives the captured output only. Host key pinning is left to the OS
        // SSH client for interactive sessions.
        Ok(true)
    }
}

pub async fn execute(input: SshInput) -> ToolResult<SshResultDto> {
    let host = input.host.trim().to_owned();
    if host.is_empty() {
        return Err(ToolErrorDto::new("invalidHost", "Host is required"));
    }
    if input.username.trim().is_empty() {
        return Err(ToolErrorDto::new("invalidUser", "Username is required"));
    }
    let timeout_ms = input.timeout_ms.clamp(2_000, 600_000);
    let started = Instant::now();
    let future = run(input, host, started);
    match tokio::time::timeout(Duration::from_millis(timeout_ms), future).await {
        Ok(result) => result,
        Err(_) => Err(ToolErrorDto::new(
            "sshTimeout",
            format!("SSH operation exceeded {timeout_ms} ms"),
        )),
    }
}

async fn run(input: SshInput, host: String, started: Instant) -> ToolResult<SshResultDto> {
    let config = Arc::new(client::Config {
        inactivity_timeout: Some(Duration::from_secs(20)),
        ..client::Config::default()
    });
    let mut session = client::connect(config, (host.as_str(), input.port), AcceptAnyHostKey)
        .await
        .map_err(|error| ToolErrorDto::new("sshConnect", error.to_string()))?;

    let authenticated = match input.auth.as_str() {
        "key" => {
            let path = input
                .key_path
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| ToolErrorDto::new("invalidKey", "Private key path is required"))?;
            let key = load_secret_key(path, input.key_passphrase.as_deref())
                .map_err(|error| ToolErrorDto::new("sshKey", error.to_string()))?;
            let hash = session
                .best_supported_rsa_hash()
                .await
                .map_err(|error| ToolErrorDto::new("sshAuth", error.to_string()))?
                .flatten();
            session
                .authenticate_publickey(
                    input.username.trim(),
                    PrivateKeyWithHashAlg::new(Arc::new(key), hash),
                )
                .await
                .map_err(|error| ToolErrorDto::new("sshAuth", error.to_string()))?
                .success()
        }
        _ => {
            let password = input.password.as_deref().unwrap_or_default();
            session
                .authenticate_password(input.username.trim(), password)
                .await
                .map_err(|error| ToolErrorDto::new("sshAuth", error.to_string()))?
                .success()
        }
    };

    if !authenticated {
        let _ = session
            .disconnect(Disconnect::ByApplication, "auth failed", "en")
            .await;
        return Err(ToolErrorDto::new(
            "sshAuthFailed",
            "The server rejected the credentials",
        ));
    }

    let command = input.command.trim();
    let command = if command.is_empty() {
        "echo connected"
    } else {
        command
    };
    let sudo_active = input.sudo && input.username.trim() != "root";
    let sudo_password = input.password.clone().unwrap_or_default();
    let exec_command = if sudo_active {
        sudo_command(command)
    } else {
        command.to_owned()
    };

    let mut channel = session
        .channel_open_session()
        .await
        .map_err(|error| ToolErrorDto::new("sshChannel", error.to_string()))?;
    channel
        .exec(true, exec_command)
        .await
        .map_err(|error| ToolErrorDto::new("sshExec", error.to_string()))?;
    if sudo_active {
        if !sudo_password.is_empty() {
            let mut payload = sudo_password.into_bytes();
            payload.push(b'\n');
            channel
                .data(&payload[..])
                .await
                .map_err(|error| ToolErrorDto::new("sshSudo", error.to_string()))?;
        }
        channel
            .eof()
            .await
            .map_err(|error| ToolErrorDto::new("sshSudo", error.to_string()))?;
    }

    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let mut exit_status = None;
    while let Some(message) = channel.wait().await {
        match message {
            ChannelMsg::Data { data } => {
                if stdout.len() < MAX_OUTPUT {
                    let remaining = MAX_OUTPUT - stdout.len();
                    stdout.extend_from_slice(&data[..data.len().min(remaining)]);
                }
            }
            ChannelMsg::ExtendedData { data, ext } => {
                if ext == 1 && stderr.len() < MAX_OUTPUT {
                    let remaining = MAX_OUTPUT - stderr.len();
                    stderr.extend_from_slice(&data[..data.len().min(remaining)]);
                }
            }
            ChannelMsg::ExitStatus { exit_status: code } => exit_status = Some(code),
            ChannelMsg::ExitSignal { .. } => {}
            ChannelMsg::Eof | ChannelMsg::Close => {}
            _ => {}
        }
    }

    let _ = session
        .disconnect(Disconnect::ByApplication, "", "en")
        .await;

    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    let stderr_text = String::from_utf8_lossy(&stderr);
    if sudo_active
        && exit_status != Some(0)
        && let Some(detail) = sudo_failure_detail(&stderr_text)
    {
        return Err(ToolErrorDto::new("sshSudoFailed", detail));
    }
    Ok(SshResultDto {
        host,
        port: input.port,
        username: input.username.trim().to_owned(),
        authenticated,
        exit_status,
        truncated: stdout.len() >= MAX_OUTPUT || stderr.len() >= MAX_OUTPUT,
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: stderr_text.into_owned(),
        elapsed_ms: (elapsed_ms * 10.0).round() / 10.0,
    })
}

/// Command handed to the remote shell when sudo elevation is requested. The
/// password is sent separately over the SSH channel stdin (never embedded in
/// the remote command line), so it does not appear in `ps` or process logs.
fn sudo_command(command: &str) -> String {
    format!(
        "LC_ALL=C sudo -S -p '' sh -c '{}'",
        ssh_automation::executor::sudo::escape_single_quote(command)
    )
}

fn sudo_failure_detail(stderr: &str) -> Option<String> {
    let lower = stderr.to_lowercase();
    let excerpt = {
        let trimmed = stderr.trim();
        if trimmed.chars().count() > 300 {
            let short: String = trimmed.chars().take(300).collect();
            format!("{short}…")
        } else {
            trimmed.to_owned()
        }
    };
    if lower.contains("sorry, try again")
        || lower.contains("incorrect password")
        || lower.contains("3 incorrect password")
        || lower.contains("no password was provided")
    {
        return Some(format!(
            "sudo 自动提权失败：已保存的登录密码为空，或与远端 sudo 密码不匹配。请在主机配置中保存正确的登录密码，或为远端用户配置免密 sudo（NOPASSWD）。stderr: {excerpt}"
        ));
    }
    if lower.contains("not in the sudoers file") || lower.contains("不在 sudoers 文件中") {
        return Some(format!(
            "sudo 自动提权失败：远端用户不在 sudoers 文件中，无法获得 root 权限。stderr: {excerpt}"
        ));
    }
    if lower.contains("a terminal is required")
        || lower.contains("no tty present")
        || lower.contains("a password is required")
        || lower.contains("askpass")
    {
        return Some(format!(
            "sudo 自动提权失败：远端 sudo 仍要求交互式输入密码（可能未使用密码认证或未保存登录密码）。请确认主机已保存登录密码，或配置免密 sudo（NOPASSWD）。stderr: {excerpt}"
        ));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn wraps_command_with_sudo_and_safe_quoting() {
        assert_eq!(
            sudo_command("echo 'x' && id"),
            "LC_ALL=C sudo -S -p '' sh -c 'echo '\\''x'\\'' && id'"
        );
    }

    #[test]
    fn detects_sudo_failures_without_flagging_normal_errors() {
        assert!(sudo_failure_detail("Sorry, try again.").is_some());
        assert!(sudo_failure_detail("sudo: a terminal is required to read the password").is_some());
        assert!(sudo_failure_detail("user is not in the sudoers file").is_some());
        assert!(sudo_failure_detail("E: Unable to locate package nginx").is_none());
    }

    #[test]
    fn deserializes_sudo_and_become_alias() {
        let input: SshInput = serde_json::from_value(json!({
            "host": "10.0.0.1",
            "username": "ops",
            "command": "id",
            "sudo": true
        }))
        .expect("sudo arg");
        assert!(input.sudo);
        let alias: SshInput = serde_json::from_value(json!({
            "host": "10.0.0.1",
            "username": "ops",
            "command": "id",
            "become": true
        }))
        .expect("become alias");
        assert!(alias.sudo);
        let plain: SshInput = serde_json::from_value(json!({
            "host": "10.0.0.1",
            "username": "ops",
            "command": "id"
        }))
        .expect("plain");
        assert!(!plain.sudo);
    }
}
