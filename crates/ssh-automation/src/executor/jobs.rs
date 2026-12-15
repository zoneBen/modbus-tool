//! Background/async job lifecycle, `wait_for: job` and `join`.

use std::time::{Duration, Instant};

use uuid::Uuid;

use crate::error::Result;
use crate::executor::jobcmd::{
    build_background_command, is_sudo_failure, parse_wait_for_exit_marker,
    strip_wait_for_exit_marker, wrap_wait_for_command_with_marker,
};
use crate::executor::log::Logger;
use crate::executor::sudo::{become_wrap, escape_shell_arg, sudo_wrap};
use crate::transport::RemoteHost;

#[derive(Debug, Clone, Default)]
pub struct BackgroundJob {
    pub name: String,
    pub pid: u32,
    pub log_file: String,
    pub pid_file: String,
    pub rc_file: String,
}

#[derive(Debug, Clone)]
pub struct JobWaitError {
    pub message: String,
    /// The job's real exit code when it finished unexpectedly.
    pub exit_code: Option<i32>,
    /// A configuration/transport error that retrying cannot fix.
    pub fatal: bool,
}

impl JobWaitError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            exit_code: None,
            fatal: false,
        }
    }

    pub fn with_code(message: impl Into<String>, code: i32) -> Self {
        Self {
            message: message.into(),
            exit_code: Some(code),
            fatal: false,
        }
    }

    pub fn fatal(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            exit_code: None,
            fatal: true,
        }
    }
}

pub fn safe_job_stem(name: &str) -> String {
    let mut stem: String = name
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_') {
                ch
            } else {
                '_'
            }
        })
        .collect();
    if stem.is_empty() {
        stem = "job".to_owned();
    }
    if stem.len() > 40 {
        stem.truncate(40);
    }
    stem
}

pub fn job_names(jobs: &[BackgroundJob]) -> String {
    jobs.iter()
        .map(|job| job.name.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn describe_jobs(jobs: &[BackgroundJob]) -> String {
    jobs.iter()
        .map(|job| format!("{}(pid={}, log={})", job.name, job.pid, job.log_file))
        .collect::<Vec<_>>()
        .join("; ")
}

pub fn allocate_job(name: &str, job_dir: &str) -> BackgroundJob {
    let stem = safe_job_stem(name);
    let base = format!(
        "{}/sshtool_job_{}_{}_{}",
        job_dir.trim_end_matches('/'),
        stem,
        crate::util::timestamp_file(),
        &Uuid::new_v4().simple().to_string()[..8]
    );
    BackgroundJob {
        name: name.to_owned(),
        pid: 0,
        log_file: format!("{base}.log"),
        pid_file: format!("{base}.pid"),
        rc_file: format!("{base}.rc"),
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn start_background_job(
    host: Option<&dyn RemoteHost>,
    rendered_command: &str,
    name: &str,
    become_on: bool,
    user: &str,
    password: &str,
    timeout: Option<Duration>,
    job_dir: &str,
    logger: &Logger,
    dry_run: bool,
) -> Result<(BackgroundJob, i32)> {
    let job = allocate_job(name, job_dir);
    if dry_run {
        logger.info(format!(
            "[DRY RUN] Would start background job {name:?}: {rendered_command}"
        ));
        logger.info(format!("[DRY RUN] Would write log to {}", job.log_file));
        return Ok((job, 0));
    }
    let host = host.ok_or_else(|| {
        crate::error::EngineError::new("后台作业需要 SSH 连接（dry-run 之外不能为空）")
    })?;

    let background =
        build_background_command(rendered_command, &job.log_file, &job.pid_file, &job.rc_file);
    let command = become_wrap(&background, become_on, user, password);
    logger.info(format!("Background execute: {rendered_command}"));
    logger.info(format!("Background log: {}", job.log_file));
    let output = host.run(&command, timeout).await;
    if !output.success() {
        logger.error(format!(
            "Background command launch failed: {}",
            output.error_text().unwrap_or_default()
        ));
        return Err(crate::error::EngineError::new(format!(
            "后台作业启动失败: {}",
            output.error_text().unwrap_or_default()
        )));
    }
    let trimmed = output.stdout.trim();
    let pid: u32 = trimmed
        .lines()
        .last()
        .unwrap_or_default()
        .trim()
        .parse()
        .map_err(|_| {
            crate::error::EngineError::new(format!(
                "background 启动没有返回有效 PID（stdout={trimmed:?}）"
            ))
        })?;
    if pid == 0 {
        return Err(crate::error::EngineError::new(format!(
            "background 启动没有返回有效 PID（stdout={trimmed:?}）"
        )));
    }
    logger.info(format!(
        "Background job {name:?} started: pid={pid}, log={}",
        job.log_file
    ));
    Ok((job, pid as i32))
}

fn job_finished_check(job: &BackgroundJob) -> String {
    format!(
        "if [ -f {} ]; then cat {}; elif ps -p {} >/dev/null 2>&1; then exit 1; else exit 3; fi",
        escape_shell_arg(&job.rc_file),
        escape_shell_arg(&job.rc_file),
        job.pid
    )
}

async fn read_job_log_tail(
    host: &dyn RemoteHost,
    job: &BackgroundJob,
    become_on: bool,
    user: &str,
    password: &str,
    logger: &Logger,
) -> String {
    const MAX: usize = 4096;
    if become_on && user != "root" {
        let command = sudo_wrap(
            password,
            &format!("tail -c {MAX} {}", escape_shell_arg(&job.log_file)),
        );
        let output = host.run(&command, None).await;
        if output.success() {
            return crate::util::tail_text(&output.stdout, MAX);
        }
        let lower = output.stderr.to_ascii_lowercase();
        if lower.contains("no such file") || lower.contains("cannot open") {
            return String::new();
        }
        logger.info(format!(
            "job {:?} 的日志读取失败（不影响退出码判定）: {}",
            job.name,
            output.error_text().unwrap_or_default()
        ));
        return String::new();
    }
    match host.read_file_tail(&job.log_file, MAX).await {
        Ok(content) => crate::util::tail_text(&content, MAX),
        Err(error) => {
            logger.info(format!(
                "job {:?} 的日志读取失败（不影响退出码判定）: {error}",
                job.name
            ));
            String::new()
        }
    }
}

fn timeout_detail(
    last_rc: i32,
    last_error: Option<&str>,
    last_stderr: &str,
    last_stdout: &str,
) -> String {
    let mut detail = String::new();
    if last_rc >= 0 {
        detail.push_str(&format!("；最后一次检查退出码 {last_rc}"));
        if let Some(error) = last_error {
            if !last_stderr.trim().is_empty() {
                detail.push_str(&format!("，stderr: {}", last_stderr.trim()));
            } else {
                detail.push_str(&format!("（{error}）"));
            }
        }
    } else if let Some(error) = last_error {
        detail.push_str(&format!("；最后一次检查失败（无退出码）: {error}"));
    }
    let stdout = crate::util::tail_text(last_stdout, 200);
    if !stdout.is_empty() {
        detail.push_str(&format!(
            "，stdout: {}",
            stdout.split_whitespace().collect::<Vec<_>>().join(" ")
        ));
    }
    detail
}

#[allow(clippy::too_many_arguments)]
pub async fn wait_for_job(
    host: &dyn RemoteHost,
    job: &BackgroundJob,
    state: &str,
    expect_rc: i32,
    timeout: i32,
    interval: i32,
    become_on: bool,
    user: &str,
    password: &str,
    logger: &Logger,
) -> std::result::Result<String, JobWaitError> {
    let timeout = if timeout <= 0 { 60 } else { timeout };
    let interval = if interval <= 0 { 2 } else { interval };
    let state = if state.is_empty() { "absent" } else { state };
    let check = job_finished_check(job);
    let waiting = if state == "present" {
        format!("job {:?} to be running", job.name)
    } else {
        format!("job {:?} to finish", job.name)
    };
    logger.info(format!(
        "Waiting for {waiting} (timeout={timeout}s, interval={interval}s, log={})",
        job.log_file
    ));

    let deadline = Instant::now() + Duration::from_secs(timeout as u64);
    let mut last_error: Option<String> = None;
    let mut last_stderr = String::new();
    let mut last_rc = -1;
    let mut gone_since: Option<Instant> = None;

    loop {
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        let remaining = deadline.saturating_duration_since(now);
        let wrapped = become_wrap(&check, become_on, user, password);
        let output = host.run(&wrapped, Some(remaining)).await;
        let rc = output.exit_code();

        if become_on && user != "root" && is_sudo_failure(&output.stderr) {
            return Err(JobWaitError::fatal(format!(
                "job {:?} 的状态检查无法执行（sudo 本身失败）: {}{}",
                job.name,
                output.error_text().unwrap_or_default(),
                if output.stderr.trim().is_empty() {
                    String::new()
                } else {
                    format!("；stderr: {}", output.stderr.trim())
                }
            )));
        }

        match rc {
            0 => {
                let code: i32 = match output.stdout.trim().parse() {
                    Ok(code) => code,
                    Err(_) => {
                        last_error = Some(format!(
                            "job {:?} 的退出码文件内容无法解析: {:?}",
                            job.name,
                            output.stdout.trim()
                        ));
                        last_rc = rc;
                        sleep_until_next(&mut gone_since, interval, deadline).await;
                        continue;
                    }
                };
                let tail = read_job_log_tail(host, job, become_on, user, password, logger).await;
                logger.info(format!(
                    "Job {:?} finished with exit code {code} (log: {})",
                    job.name, job.log_file
                ));
                if state == "present" {
                    return Err(JobWaitError::new(format!(
                        "job {:?} 已经结束（退出码 {code}），state: present 无法满足（log: {}）",
                        job.name, job.log_file
                    )));
                }
                if code != expect_rc {
                    return Err(JobWaitError::with_code(
                        format!(
                            "job '{}' 以退出码 {code} 结束（log: {}）",
                            job.name, job.log_file
                        ),
                        code,
                    ));
                }
                return Ok(tail);
            }
            1 => {
                if state == "present" {
                    logger.info(format!("Job {:?} is running (pid={})", job.name, job.pid));
                    return Ok(String::new());
                }
                gone_since = None;
                last_error = None;
                last_stderr.clear();
                last_rc = rc;
            }
            3 => {
                if state == "present" {
                    return Err(JobWaitError::new(format!(
                        "job {:?} 不在运行（pid={} 已消失），state: present 无法满足（log: {}）",
                        job.name, job.pid, job.log_file
                    )));
                }
                let since = *gone_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= Duration::from_secs(2) {
                    return Err(JobWaitError::new(format!(
                        "job {:?} 已不在运行，但没有写出退出码（log: {}）；主机重启、OOM 或 kill -9 都可能造成这种情况",
                        job.name, job.log_file
                    )));
                }
                last_rc = rc;
            }
            _ => {
                gone_since = None;
                last_stderr = output.stderr.clone();
                last_error = output.error_text();
                last_rc = rc;
            }
        }

        sleep_until_next(&mut gone_since, interval, deadline).await;
    }

    Err(JobWaitError::new(format!(
        "wait_for job {:?} timed out after {timeout}s ({waiting}){}",
        job.name,
        timeout_detail(last_rc, last_error.as_deref(), &last_stderr, "")
    )))
}

async fn sleep_until_next(gone_since: &mut Option<Instant>, interval: i32, deadline: Instant) {
    let mut pause = Duration::from_secs(interval.max(0) as u64);
    if gone_since
        .map(|since| since.elapsed() < Duration::from_secs(2))
        .unwrap_or(false)
    {
        pause = Duration::from_millis(100);
    }
    let remaining = deadline.saturating_duration_since(Instant::now());
    if pause > remaining {
        pause = remaining;
    }
    if !pause.is_zero() {
        tokio::time::sleep(pause).await;
    }
}

/// Poll a command until its exit code equals `expect_rc`, with the same
/// marker-based protection against sudo failures used by sshtool.
pub struct WaitForCheckOutcome {
    pub rc: i32,
    pub stdout: String,
    pub stderr: String,
    pub error: Option<String>,
}

#[allow(clippy::too_many_arguments)]
pub async fn run_wait_for_check(
    host: &dyn RemoteHost,
    check_command: &str,
    become_on: bool,
    user: &str,
    password: &str,
    timeout: Duration,
) -> std::result::Result<WaitForCheckOutcome, JobWaitError> {
    if !become_on || user == "root" {
        let output = host.run(check_command, Some(timeout)).await;
        let error = output.error_text();
        return Ok(WaitForCheckOutcome {
            rc: output.exit_code(),
            stdout: output.stdout,
            stderr: output.stderr,
            error,
        });
    }

    let marker = format!("__sshtool_rc_{}__", Uuid::new_v4().simple());
    let wrapped = sudo_wrap(
        password,
        &wrap_wait_for_command_with_marker(check_command, &marker),
    );
    let output = host.run(&wrapped, Some(timeout)).await;
    if let Some(rc) = parse_wait_for_exit_marker(&output.stdout, &marker) {
        return Ok(WaitForCheckOutcome {
            rc,
            stdout: strip_wait_for_exit_marker(&output.stdout, &marker),
            stderr: output.stderr,
            error: None,
        });
    }
    if is_sudo_failure(&output.stderr) {
        return Err(JobWaitError::fatal(format!(
            "wait_for 的 sudo 包装未执行检查命令（sudo 本身失败）: {}{}",
            output.error_text().unwrap_or_default(),
            if output.stderr.trim().is_empty() {
                String::new()
            } else {
                format!("；stderr: {}", output.stderr.trim())
            }
        )));
    }
    if output.exit_code() >= 0 {
        return Err(JobWaitError::fatal(format!(
            "wait_for 的检查命令包装执行失败（可能是命令语法错误）: {}{}",
            output.error_text().unwrap_or_default(),
            if output.stderr.trim().is_empty() {
                String::new()
            } else {
                format!("；stderr: {}", output.stderr.trim())
            }
        )));
    }
    Err(JobWaitError::new(
        output
            .error_text()
            .unwrap_or_else(|| "包装命令没有输出退出码标记".to_owned()),
    ))
}
