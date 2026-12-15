//! Per-host task logger with redaction, full-file output and truncated UI
//! output.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::error::Result;
use crate::executor::sudo::escape_shell_arg;

pub const DEFAULT_TRUNCATE_LEN: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Debug,
    Error,
}

impl LogLevel {
    pub fn label(self) -> &'static str {
        match self {
            LogLevel::Info => "INFO",
            LogLevel::Debug => "DEBUG",
            LogLevel::Error => "ERROR",
        }
    }
}

/// Receives log lines and status changes as they happen.
///
/// Implementations must be non-blocking; the Tauri bridge forwards through a
/// broadcast channel.
pub trait RunObserver: Send + Sync {
    fn log(&self, host: &str, level: LogLevel, text: &str);
    fn host_state(&self, _host: &str, _state: &str, _detail: Option<&str>) {}
}

pub struct NoopObserver;

impl RunObserver for NoopObserver {
    fn log(&self, _host: &str, _level: LogLevel, _text: &str) {}
}

/// Redact every occurrence of the provided secrets.
pub fn redact_text(message: &str, secrets: &[String]) -> String {
    let mut output = message.to_owned();
    for secret in secrets {
        if !secret.is_empty() {
            output = output.replace(secret, "***");
        }
    }
    output
}

pub struct Logger {
    host_label: String,
    file_prefix: String,
    secrets: Vec<String>,
    full: Mutex<Option<File>>,
    lines: Mutex<Vec<String>>,
    observer: Arc<dyn RunObserver>,
    verbose: bool,
    log_file: Mutex<PathBuf>,
}

impl Logger {
    pub fn new(
        host_label: impl Into<String>,
        log_dir: Option<&Path>,
        file_stem: &str,
        secrets: Vec<String>,
        observer: Arc<dyn RunObserver>,
        verbose: bool,
    ) -> Result<Self> {
        let host_label = host_label.into();
        let mut log_file = PathBuf::new();
        let mut full = None;
        if let Some(dir) = log_dir {
            fs::create_dir_all(dir)?;
            let stamp = crate::util::timestamp_file();
            let suffix = uuid::Uuid::new_v4().simple().to_string();
            let short = &suffix[..8.min(suffix.len())];
            let path = dir.join(format!("{file_stem}_{stamp}_{short}.log"));
            let file = OpenOptions::new().create(true).append(true).open(&path)?;
            log_file = path;
            full = Some(file);
        }
        Ok(Self {
            host_label,
            file_prefix: String::new(),
            secrets,
            full: Mutex::new(full),
            lines: Mutex::new(Vec::new()),
            observer,
            verbose,
            log_file: Mutex::new(log_file),
        })
    }

    pub fn quiet(host_label: impl Into<String>, verbose: bool) -> Self {
        Self {
            host_label: host_label.into(),
            file_prefix: String::new(),
            secrets: Vec::new(),
            full: Mutex::new(None),
            lines: Mutex::new(Vec::new()),
            observer: Arc::new(NoopObserver),
            verbose,
            log_file: Mutex::new(PathBuf::new()),
        }
    }

    pub fn with_prefix(mut self, prefix: impl Into<String>) -> Self {
        self.file_prefix = prefix.into();
        self
    }

    pub fn host_label(&self) -> &str {
        &self.host_label
    }

    pub fn log_file(&self) -> Option<PathBuf> {
        let path = self
            .log_file
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .clone();
        if path.as_os_str().is_empty() {
            None
        } else {
            Some(path)
        }
    }

    pub fn redact(&mut self, secret: impl Into<String>) {
        let secret = secret.into();
        if !secret.is_empty() {
            self.secrets.push(secret);
        }
    }

    pub fn info(&self, message: impl AsRef<str>) {
        self.emit(LogLevel::Info, message.as_ref(), true);
    }

    pub fn debug(&self, message: impl AsRef<str>) {
        if self.verbose {
            self.emit(LogLevel::Debug, message.as_ref(), true);
        }
    }

    pub fn error(&self, message: impl AsRef<str>) {
        self.emit(LogLevel::Error, message.as_ref(), false);
    }

    pub fn lines(&self) -> String {
        self.lines
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .join("\n")
    }

    pub fn state(&self, state: &str, detail: Option<&str>) {
        self.observer.host_state(&self.host_label, state, detail);
    }

    fn emit(&self, level: LogLevel, message: &str, truncate: bool) {
        let message = redact_text(message, &self.secrets);
        let prefix = format!(
            "{}{}[{}] ",
            self.host_label,
            self.file_prefix,
            level.label()
        );
        let full_line = format!("{prefix}{message}");

        if let Some(file) = self
            .full
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .as_mut()
        {
            let _ = writeln!(file, "{full_line}");
        }
        self.lines
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .push(full_line.clone());

        let console = if truncate && !self.verbose && message.len() > DEFAULT_TRUNCATE_LEN {
            let total = message.len();
            format!(
                "{}{}",
                truncate_at_char_boundary(&message, DEFAULT_TRUNCATE_LEN),
                self.truncation_note(total)
            )
        } else {
            message.to_owned()
        };
        self.observer.log(&self.host_label, level, &console);
    }

    fn truncation_note(&self, total: usize) -> String {
        let hint = match self.log_file() {
            Some(path) => format!("完整输出见 {}", path.display()),
            None => "--verbose 查看完整输出".to_owned(),
        };
        format!("... ({total} bytes total; {hint})")
    }
}

fn truncate_at_char_boundary(text: &str, limit: usize) -> &str {
    if text.len() <= limit {
        return text;
    }
    let mut cut = limit;
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }
    &text[..cut]
}

/// Read the first line of a remote password file (mirrors `readPasswordFile`).
pub fn read_password_file(path: &Path) -> Result<String> {
    let data = fs::read_to_string(path)?;
    let first = data
        .split(['\r', '\n'])
        .next()
        .unwrap_or_default()
        .trim()
        .to_owned();
    if first.is_empty() {
        return Err(crate::error::EngineError::new(format!(
            "密码文件 {} 为空",
            path.display()
        )));
    }
    Ok(first)
}

/// Build a `test -e` command whose stdout always says yes/no.
pub fn build_remote_exists_command(path: &str) -> String {
    format!("test -e {} && echo yes || echo no", escape_shell_arg(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_secrets() {
        assert_eq!(
            redact_text("password=p@ss host", &["p@ss".to_owned()]),
            "password=*** host"
        );
    }

    #[test]
    fn truncates_at_utf8_boundary() {
        let text = "中文".repeat(400);
        let cut = truncate_at_char_boundary(&text, 501);
        assert!(cut.len() <= 501);
        assert!(cut.is_char_boundary(cut.len()));
    }

    #[test]
    fn logger_keeps_full_text() {
        let logger = Logger::quiet("[host]", false);
        logger.info("a".repeat(600));
        assert_eq!(logger.lines().lines().count(), 1);
        assert!(logger.lines().contains(&"a".repeat(600)));
    }
}
