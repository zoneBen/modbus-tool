//! Task orchestration: hosts, variables, tasks, conditions and task gates.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::Semaphore;
use uuid::Uuid;

use crate::error::{EngineError, Result};
use crate::executor::facts;
use crate::executor::jobs::{BackgroundJob, JobWaitError};
use crate::executor::log::{Logger, RunObserver};
use crate::executor::sudo::escape_shell_arg;
use crate::expr::{self, ExprHost};
use crate::model::{Handler, Step, Task, TaskFile};
use crate::report::{HostReport, RunSummary, TaskReport, status};
use crate::transport::ssh::SshConnection;
use crate::transport::{ConnectOptions, RemoteHost, SshHost};
use crate::util;
use crate::value::Value;

#[async_trait]
pub trait HostProvider: Send + Sync {
    async fn connect(
        &self,
        host: &SshHost,
        options: &ConnectOptions,
    ) -> Result<Arc<dyn RemoteHost>>;
}

pub struct RusshProvider;

#[async_trait]
impl HostProvider for RusshProvider {
    async fn connect(
        &self,
        host: &SshHost,
        options: &ConnectOptions,
    ) -> Result<Arc<dyn RemoteHost>> {
        Ok(Arc::new(
            SshConnection::connect(host.clone(), options.clone()).await?,
        ))
    }
}

#[derive(Debug, Clone)]
pub struct RunOptions {
    pub dry_run: bool,
    pub verbose: bool,
    pub strict_vars: bool,
    pub auto_become: bool,
    pub diff: bool,
    pub upload_path: Option<PathBuf>,
    pub download_path: Option<PathBuf>,
    pub tags: Vec<String>,
    pub start_at: Option<usize>,
    pub concurrency: usize,
    pub serial: usize,
    pub serial_pause: Duration,
    pub connect: ConnectOptions,
    pub overrides: BTreeMap<String, String>,
    pub delims: Option<String>,
    pub log_dir: Option<PathBuf>,
    pub job_dir: String,
    pub script_name: String,
}

impl Default for RunOptions {
    fn default() -> Self {
        Self {
            dry_run: false,
            verbose: false,
            strict_vars: false,
            auto_become: true,
            diff: false,
            upload_path: None,
            download_path: None,
            tags: Vec::new(),
            start_at: None,
            concurrency: 10,
            serial: 0,
            serial_pause: Duration::ZERO,
            connect: ConnectOptions {
                timeout: Duration::from_secs(30),
                retries: 0,
                host_key_policy: Default::default(),
            },
            overrides: BTreeMap::new(),
            delims: None,
            log_dir: None,
            job_dir: "/tmp".to_owned(),
            script_name: String::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct RunRequest {
    pub task_file: TaskFile,
    pub hosts: Vec<SshHost>,
    pub options: RunOptions,
}

pub struct Runner {
    provider: Arc<dyn HostProvider>,
    observer: Arc<dyn RunObserver>,
    cancel: Arc<AtomicBool>,
}

impl Runner {
    pub fn new(
        provider: Arc<dyn HostProvider>,
        observer: Arc<dyn RunObserver>,
        cancel: Arc<AtomicBool>,
    ) -> Self {
        Self {
            provider,
            observer,
            cancel,
        }
    }

    pub async fn run(&self, request: RunRequest) -> Result<RunSummary> {
        if request.hosts.is_empty() {
            return Err(EngineError::new("没有选择任何执行主机"));
        }
        let delim_value = request
            .options
            .delims
            .clone()
            .unwrap_or_else(|| request.task_file.delims.clone());
        let (left, right) = crate::model::parse_delims(&delim_value)?;

        let gates = build_task_gates(&request.task_file.tasks);
        let mut reports: Vec<Option<HostReport>> = vec![None; request.hosts.len()];
        let serial = if request.options.serial == 0 {
            request.hosts.len()
        } else {
            request.options.serial.min(request.hosts.len())
        };

        for chunk_start in (0..request.hosts.len()).step_by(serial) {
            if self.cancel.load(Ordering::Relaxed) {
                break;
            }
            let chunk_end = (chunk_start + serial).min(request.hosts.len());
            let concurrency = request.options.concurrency.max(1);
            let semaphore = Arc::new(Semaphore::new(concurrency));
            let mut set = tokio::task::JoinSet::new();
            for index in chunk_start..chunk_end {
                let host = request.hosts[index].clone();
                let task_file = request.task_file.clone();
                let options = request.options.clone();
                let gates = gates.clone();
                let provider = self.provider.clone();
                let observer = self.observer.clone();
                let cancel = self.cancel.clone();
                let left = left.to_owned();
                let right = right.to_owned();
                let semaphore = semaphore.clone();
                set.spawn(async move {
                    let _permit = semaphore.acquire_owned().await.ok();
                    let report = run_host(
                        host, task_file, options, gates, provider, observer, cancel, left, right,
                    )
                    .await;
                    (index, report)
                });
            }
            while let Some(joined) = set.join_next().await {
                match joined {
                    Ok((index, report)) => reports[index] = Some(report),
                    Err(error) => {
                        // A panicking host task must not take down the run.
                        let index = reports
                            .iter()
                            .position(|report| report.is_none())
                            .unwrap_or(0);
                        reports[index] = Some(HostReport {
                            status: status::FAILED.to_owned(),
                            error: Some(format!("执行任务内部错误: {error}")),
                            ..HostReport::default()
                        });
                    }
                }
            }
            if chunk_end < request.hosts.len()
                && !request.options.serial_pause.is_zero()
                && !self.cancel.load(Ordering::Relaxed)
            {
                tokio::time::sleep(request.options.serial_pause).await;
            }
        }

        let mut summary = RunSummary::new();
        for (index, report) in reports.into_iter().enumerate() {
            summary.hosts.push(report.unwrap_or_else(|| HostReport {
                ip: request.hosts[index].ip.clone(),
                code: request.hosts[index].code.clone(),
                status: status::FAILED.to_owned(),
                error: if self.cancel.load(Ordering::Relaxed) {
                    Some("任务已停止".to_owned())
                } else {
                    Some("任务未执行".to_owned())
                },
                ..HostReport::default()
            }));
        }
        summary.finish_counts();
        Ok(summary)
    }
}

fn build_task_gates(tasks: &[Task]) -> Vec<Option<Arc<Semaphore>>> {
    tasks
        .iter()
        .map(|task| {
            if task.serial > 0 {
                Some(Arc::new(Semaphore::new(task.serial as usize)))
            } else {
                None
            }
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
async fn run_host(
    host: SshHost,
    task_file: TaskFile,
    options: RunOptions,
    gates: Vec<Option<Arc<Semaphore>>>,
    provider: Arc<dyn HostProvider>,
    observer: Arc<dyn RunObserver>,
    cancel: Arc<AtomicBool>,
    left: String,
    right: String,
) -> HostReport {
    let label = util::host_label(&host.ip, &host.code);
    let stem = util::log_file_stem(&host.ip, &host.code);
    let mut secrets = Vec::new();
    match &host.auth {
        crate::transport::HostAuth::Password(password) => secrets.push(password.clone()),
        crate::transport::HostAuth::Key { passphrase, .. } => {
            if let Some(passphrase) = passphrase {
                secrets.push(passphrase.clone());
            }
        }
    }
    let logger = Logger::new(
        format!("[{label}]"),
        options.log_dir.as_deref(),
        &stem,
        secrets,
        observer.clone(),
        options.verbose,
    )
    .unwrap_or_else(|_| Logger::quiet(format!("[{label}]"), options.verbose));
    let log_file = logger
        .log_file()
        .map(|path| path.to_string_lossy().to_string());

    if options.dry_run {
        logger.info(format!(
            "[DRY RUN] 离线试运行：不连接 {}:{}，也不采集主机指标",
            host.ip, host.port
        ));
        logger.info(format!(
            "[DRY RUN] 以下变量为模拟值，可用运行参数覆盖：{}",
            facts::dry_run_vars()
                .keys()
                .cloned()
                .collect::<Vec<_>>()
                .join(" ")
        ));
    } else {
        logger.info(format!("正在连接 {}@{}:{}", host.user, host.ip, host.port));
    }

    if cancel.load(Ordering::Relaxed) {
        logger.error("❌ 任务已停止（连接前）");
        return HostReport {
            ip: host.ip.clone(),
            code: host.code.clone(),
            status: status::FAILED.to_owned(),
            log_file,
            error: Some("任务已停止".to_owned()),
            ..HostReport::default()
        };
    }

    let mut connection: Option<Arc<dyn RemoteHost>> = None;
    let mut vars = BTreeMap::new();
    vars.insert("dry_run".into(), Value::Bool(options.dry_run));
    vars.insert(
        "weekday".into(),
        Value::String(weekday_name(time::OffsetDateTime::now_utc().weekday())),
    );

    if options.dry_run {
        vars.extend(facts::dry_run_vars());
    } else {
        match provider.connect(&host, &options.connect).await {
            Ok(host_connection) => {
                vars.extend(facts::collect_host_vars(host_connection.as_ref()).await);
                connection = Some(host_connection);
            }
            Err(error) => {
                logger.error(format!("❌ 连接失败 {}: {error}", host.ip));
                return HostReport {
                    ip: host.ip.clone(),
                    code: host.code.clone(),
                    status: status::FAILED.to_owned(),
                    log_file,
                    error: Some(error.to_string()),
                    ..HostReport::default()
                };
            }
        }
    }

    let password = match &host.auth {
        crate::transport::HostAuth::Password(password) => password.clone(),
        crate::transport::HostAuth::Key { .. } => String::new(),
    };
    vars.insert("ssh_ip".into(), Value::String(host.ip.clone()));
    vars.insert("ssh_port".into(), Value::Int(host.port as i64));
    vars.insert("ssh_user".into(), Value::String(host.user.clone()));
    vars.insert("ssh_password".into(), Value::String(password.clone()));
    vars.insert("script".into(), Value::String(options.script_name.clone()));
    vars.insert("host_code".into(), Value::String(host.code.clone()));
    vars.insert("verbose".into(), Value::Bool(options.verbose));
    util::apply_var_overrides(&mut vars, &task_file.vars, &options.overrides);
    let vars = build_expr_context(vars);

    let engine = Engine {
        host: connection.as_deref(),
        logger: &logger,
        vars,
        strict_vars: options.strict_vars,
        left_delim: left,
        right_delim: right,
        auto_become: options.auto_become,
        tags: options.tags.clone(),
        diff: options.diff,
        upload_path: options.upload_path.clone(),
        download_path: options.download_path.clone(),
        job_dir: options.job_dir.clone(),
        user: host.user.clone(),
        password,
        ip: host.ip.clone(),
        handlers: task_file.handlers.clone(),
        handler_state: HandlerState::new(task_file.handlers.clone()),
        jobs: BTreeMap::new(),
        async_jobs: Vec::new(),
        async_seq: 0,
        gates,
        cancel,
        dry_run: options.dry_run,
    };

    let (tasks, error) = engine.run(&task_file.tasks, options.start_at).await;
    if let Some(connection) = connection {
        connection.close().await;
    }

    let changed = tasks.iter().map(|task| task.changed).sum();
    if let Some(error) = &error {
        logger.error(format!("❌ 任务在 {} 失败: {error}", host.ip));
        HostReport {
            ip: host.ip.clone(),
            code: host.code.clone(),
            status: status::FAILED.to_owned(),
            changed,
            log_file,
            error: Some(error.to_string()),
            tasks,
        }
    } else {
        logger.info(format!("✅ 任务在 {} 成功完成", host.ip));
        HostReport {
            ip: host.ip.clone(),
            code: host.code.clone(),
            status: status::OK.to_owned(),
            changed,
            log_file,
            error: None,
            tasks,
        }
    }
}

fn weekday_name(weekday: time::Weekday) -> String {
    match weekday {
        time::Weekday::Monday => "Monday",
        time::Weekday::Tuesday => "Tuesday",
        time::Weekday::Wednesday => "Wednesday",
        time::Weekday::Thursday => "Thursday",
        time::Weekday::Friday => "Friday",
        time::Weekday::Saturday => "Saturday",
        time::Weekday::Sunday => "Sunday",
    }
    .to_owned()
}

pub(crate) fn build_expr_context(mut vars: BTreeMap<String, Value>) -> BTreeMap<String, Value> {
    let now = time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc());
    vars.entry("env".to_owned())
        .or_insert_with(|| Value::String("dev".into()));
    vars.entry("weekday".to_owned())
        .or_insert_with(|| Value::String(weekday_name(now.weekday())));
    vars.entry("dry_run".to_owned())
        .or_insert(Value::Bool(false));
    vars.insert("year".into(), Value::String(format!("{:04}", now.year())));
    vars.insert(
        "month".into(),
        Value::String(format!("{:02}", now.month() as u8)),
    );
    vars.insert("day".into(), Value::String(format!("{:02}", now.day())));
    vars.insert("hour".into(), Value::String(format!("{:02}", now.hour())));
    vars.insert(
        "minute".into(),
        Value::String(format!("{:02}", now.minute())),
    );
    vars.insert(
        "second".into(),
        Value::String(format!("{:02}", now.second())),
    );
    vars.insert("UUID".into(), Value::String(Uuid::new_v4().to_string()));
    for (key, value) in std::env::vars() {
        vars.insert(key, Value::String(value));
    }
    vars
}

pub(crate) struct HandlerState {
    pub(crate) handlers: Vec<Handler>,
    pub(crate) name_index: BTreeMap<String, usize>,
    pub(crate) pending: BTreeSet<String>,
    pub(crate) completed: BTreeSet<String>,
}

impl HandlerState {
    pub(crate) fn new(handlers: Vec<Handler>) -> Self {
        let mut name_index = BTreeMap::new();
        for (index, handler) in handlers.iter().enumerate() {
            name_index.insert(handler.name.clone(), index);
        }
        Self {
            handlers,
            name_index,
            pending: BTreeSet::new(),
            completed: BTreeSet::new(),
        }
    }

    pub(crate) fn notify(&mut self, name: &str) {
        if self.completed.contains(name) {
            return;
        }
        self.pending.insert(name.to_owned());
    }

    pub(crate) fn notify_many(&mut self, names: &[String]) {
        for name in names {
            self.notify(name);
        }
    }

    pub(crate) fn pending_list(&self) -> Vec<String> {
        self.handlers
            .iter()
            .filter(|handler| self.pending.contains(&handler.name))
            .map(|handler| handler.name.clone())
            .collect()
    }
}

#[derive(Debug, Clone)]
pub(crate) struct StepFailure {
    pub(crate) message: String,
    pub(crate) exit_code: Option<i32>,
    pub(crate) stdout: String,
}

impl StepFailure {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            exit_code: None,
            stdout: String::new(),
        }
    }

    pub(crate) fn from_job(error: JobWaitError) -> Self {
        Self {
            message: error.message,
            exit_code: error.exit_code,
            stdout: String::new(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct ActionOutcome {
    pub(crate) stdout: String,
    pub(crate) executed: bool,
    pub(crate) explicit_changed: Option<bool>,
    pub(crate) failure: Option<StepFailure>,
    /// The real remote/job exit code when the action failed. `None` with a
    /// failure means "no exit code" (-1 in the template variable).
    pub(crate) exit_code: Option<i32>,
}

impl ActionOutcome {
    pub(crate) fn failure(message: impl Into<String>) -> Self {
        Self {
            failure: Some(StepFailure::new(message)),
            executed: true,
            ..Self::default()
        }
    }
}

pub(crate) struct Engine<'a> {
    pub(crate) host: Option<&'a dyn RemoteHost>,
    pub(crate) logger: &'a Logger,
    pub(crate) vars: BTreeMap<String, Value>,
    pub(crate) strict_vars: bool,
    pub(crate) left_delim: String,
    pub(crate) right_delim: String,
    pub(crate) auto_become: bool,
    pub(crate) tags: Vec<String>,
    pub(crate) diff: bool,
    pub(crate) upload_path: Option<PathBuf>,
    pub(crate) download_path: Option<PathBuf>,
    pub(crate) job_dir: String,
    pub(crate) user: String,
    pub(crate) password: String,
    pub(crate) ip: String,
    pub(crate) handlers: Vec<Handler>,
    pub(crate) handler_state: HandlerState,
    pub(crate) jobs: BTreeMap<String, BackgroundJob>,
    pub(crate) async_jobs: Vec<BackgroundJob>,
    pub(crate) async_seq: usize,
    pub(crate) gates: Vec<Option<Arc<Semaphore>>>,
    pub(crate) cancel: Arc<AtomicBool>,
    pub(crate) dry_run: bool,
}

impl<'a> Engine<'a> {
    pub(crate) fn host(&self) -> Result<&'a dyn RemoteHost> {
        self.host
            .ok_or_else(|| EngineError::new("离线试运行没有 SSH 连接"))
    }

    pub(crate) fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    pub(crate) fn check_cancelled(&self) -> Result<()> {
        if self.cancelled() {
            Err(EngineError::new("任务已停止"))
        } else {
            Ok(())
        }
    }

    pub(crate) async fn eval_bool(&mut self, source: &str) -> Result<bool> {
        let host = SyncExprHost {
            host: self.host,
            logger: self.logger,
            dry_run: self.dry_run,
            runtime: tokio::runtime::Handle::try_current().ok(),
        };
        expr::eval_bool(source, &mut self.vars, self.strict_vars, &host)
    }

    pub(crate) async fn eval_any(&mut self, source: &str) -> Result<Value> {
        let host = SyncExprHost {
            host: self.host,
            logger: self.logger,
            dry_run: self.dry_run,
            runtime: tokio::runtime::Handle::try_current().ok(),
        };
        expr::eval_any(source, &mut self.vars, self.strict_vars, &host)
    }

    pub(crate) async fn run(
        mut self,
        tasks: &[Task],
        start_at: Option<usize>,
    ) -> (Vec<TaskReport>, Option<EngineError>) {
        let mut reports = Vec::new();
        let start_index = start_at.unwrap_or(0);
        if start_index > 0 && start_index < tasks.len() {
            self.logger.info(format!(
                "--start-at-task: 跳过前 {} 个任务，从 '{}' 开始 --",
                start_index, tasks[start_index].name
            ));
        }

        for (index, task) in tasks.iter().enumerate() {
            if let Err(error) = self.check_cancelled() {
                return (reports, Some(error));
            }
            if index < start_index {
                self.logger.info(format!(
                    "  -- task '{}' SKIPPED: --start-at-task {} --",
                    task.name,
                    tasks
                        .get(start_index)
                        .map(|task| task.name.as_str())
                        .unwrap_or_default()
                ));
                reports.push(TaskReport {
                    name: task.name.clone(),
                    status: status::SKIPPED.to_owned(),
                    reason: format!(
                        "--start-at-task {}",
                        tasks
                            .get(start_index)
                            .map(|task| task.name.as_str())
                            .unwrap_or_default()
                    ),
                    ..TaskReport::default()
                });
                continue;
            }
            if !task_matches_tags(&task.tags, &self.tags) {
                self.logger.info(format!(
                    "  -- task '{}' SKIPPED: tags {:?} do not match filter {:?} --",
                    task.name, task.tags, self.tags
                ));
                reports.push(TaskReport {
                    name: task.name.clone(),
                    status: status::SKIPPED.to_owned(),
                    reason: format!("tags {:?} do not match filter {:?}", task.tags, self.tags),
                    ..TaskReport::default()
                });
                continue;
            }

            // `_permit` must stay alive until the task is done.
            let _permit = match self.gates.get(index).and_then(|gate| gate.clone()) {
                Some(gate) => gate.acquire_owned().await.ok(),
                None => None,
            };

            self.logger
                .info(format!("{} 正在执行 {} ", self.ip, task.name));
            let (report, error) = self.run_task(task, index).await;
            reports.push(report);
            if let Some(error) = error {
                return (reports, Some(error));
            }
        }

        if !self.handlers.is_empty() {
            let pending = self.handler_state.pending_list();
            if !pending.is_empty() {
                if self.dry_run {
                    self.logger.info(format!(
                        "[DRY RUN] 待执行 handler（按声明顺序）: {pending:?}"
                    ));
                    self.logger.info(
                        "[DRY RUN] 注：dry-run 无法判断步骤是否真的变更，以上按「会触发」处理",
                    );
                } else {
                    self.logger.info(format!(
                        "=== Running handlers ({} pending) ===",
                        pending.len()
                    ));
                    if let Err(error) = self.flush_handlers(self.auto_become).await {
                        return (
                            reports,
                            Some(EngineError::new(format!("handler 执行失败: {error}"))),
                        );
                    }
                }
            }
        }

        self.logger.info(format!(
            "All tasks finished: {} task(s) processed",
            tasks.len()
        ));
        (reports, None)
    }

    async fn run_task(&mut self, task: &Task, index: usize) -> (TaskReport, Option<EngineError>) {
        let mut step_ok = 0usize;
        let mut step_changed = 0usize;
        let mut step_skip = 0usize;
        let mut step_fail = 0usize;
        let mut step_ignore = 0usize;
        let mut any_changed_when = false;
        let mut skip_reasons: Vec<String> = Vec::new();
        let mut task_any_changed = false;
        let mut step_results = Vec::new();

        let task_become = task.r#become || self.auto_become;
        let mut task_error: Option<EngineError> = None;

        let selected_steps: &[Step] = if !task.condition.is_empty() {
            match self.eval_bool(&task.condition).await {
                Ok(true) => task.then.as_slice(),
                Ok(false) => {
                    let detail = expr::snapshot(&self.vars, &expr::names(&task.condition));
                    let detail = if detail.is_empty() {
                        String::new()
                    } else {
                        format!(" ({detail})")
                    };
                    let branch = if task.r#else.is_empty() {
                        "no else branch, nothing to do"
                    } else {
                        "running 'else'"
                    };
                    self.logger.info(format!(
                        "  -- task '{}' SKIPPED: condition '{}' is false{}: {} --",
                        task.name, task.condition, detail, branch
                    ));
                    task.r#else.as_slice()
                }
                Err(error) => {
                    task_error = Some(EngineError::new(format!(
                        "condition '{}' 求值失败: {error}",
                        task.condition
                    )));
                    &[]
                }
            }
        } else {
            task.steps.as_slice()
        };

        if task_error.is_none()
            && !task.run.is_empty()
            && let Err(error) = self
                .execute_run_text(&task.run, task.raw, task_become, 0)
                .await
        {
            task_error = Some(EngineError::new(error.message));
        }

        if task_error.is_none() {
            for (step_index, step) in selected_steps.iter().enumerate() {
                if let Err(error) = self.check_cancelled() {
                    task_error = Some(error);
                    break;
                }
                let label = step_label(step);
                self.logger.info(format!("▶ Step: {label}"));

                match self
                    .run_step_with_modifiers(
                        step,
                        step_index,
                        &label,
                        task_become,
                        &mut step_ok,
                        &mut step_changed,
                        &mut step_skip,
                        &mut step_fail,
                        &mut step_ignore,
                        &mut any_changed_when,
                        &mut skip_reasons,
                        &mut task_any_changed,
                        &mut step_results,
                    )
                    .await
                {
                    Ok(()) => {}
                    Err(error) => {
                        task_error = Some(error);
                        break;
                    }
                }
            }
        }

        if task_error.is_none() && !self.async_jobs.is_empty() {
            task_error = Some(EngineError::new(format!(
                "task '{}' 有 {} 个 async 作业尚未 join：{}；请加 join: true（或改成 background + job + wait_for: job）",
                task.name,
                self.async_jobs.len(),
                crate::executor::jobs::describe_jobs(&self.async_jobs)
            )));
        }
        if task_error.is_some() && !self.async_jobs.is_empty() {
            self.logger.error(format!(
                "task '{}' 失败，仍有 {} 个 async 作业在运行：{}",
                task.name,
                self.async_jobs.len(),
                crate::executor::jobs::describe_jobs(&self.async_jobs)
            ));
        }

        let total = step_ok + step_skip + step_fail + step_ignore;
        if total > 0 {
            if any_changed_when {
                self.logger.info(format!(
                    "  -- task '{}': {} ok ({} changed), {} skipped, {} ignored, {} failed --",
                    task.name, step_ok, step_changed, step_skip, step_ignore, step_fail
                ));
            } else {
                self.logger.info(format!(
                    "  -- task '{}': {} ok, {} skipped, {} ignored, {} failed --",
                    task.name, step_ok, step_skip, step_ignore, step_fail
                ));
            }
            for reason in &skip_reasons {
                self.logger.info(format!("     skipped: {reason}"));
            }
        }

        let report = TaskReport {
            name: task.name.clone(),
            status: if task_error.is_some() {
                status::FAILED.to_owned()
            } else {
                status::OK.to_owned()
            },
            reason: String::new(),
            ok: step_ok,
            changed: step_changed,
            skipped: step_skip,
            ignored: step_ignore,
            failed: step_fail,
            error: task_error.as_ref().map(|error| error.to_string()),
            steps: step_results,
        };

        if task_error.is_none() && task_any_changed && !task.notify.is_empty() {
            self.handler_state.notify_many(&task.notify);
            self.logger
                .debug(format!("  task-level notify: {:?}", task.notify));
        }

        if let Some(error) = &task_error
            && !task.on_failure.is_empty()
        {
            self.logger
                .error(format!("Task failed, running on_failure steps: {error}"));
            for failure_step in &task.on_failure {
                let label = step_label(failure_step);
                self.logger.info(format!("▶ OnFailure Step: {label}"));
                let become_on = failure_step.r#become || task.r#become || self.auto_become;
                let outcome = self.execute_action(failure_step, become_on).await;
                if let Some(failure) = outcome.failure {
                    self.logger
                        .error(format!("on_failure step failed: {}", failure.message));
                }
            }
        }

        let _ = index;
        (report, task_error)
    }

    #[allow(clippy::too_many_arguments)]
    async fn run_if_step(
        &mut self,
        step: &Step,
        step_index: usize,
        parent_label: &str,
        task_become: bool,
        step_ok: &mut usize,
        step_changed: &mut usize,
        step_skip: &mut usize,
        step_fail: &mut usize,
        step_ignore: &mut usize,
        any_changed_when: &mut bool,
        skip_reasons: &mut Vec<String>,
        task_any_changed: &mut bool,
        step_results: &mut Vec<crate::report::StepReport>,
    ) -> Result<()> {
        let condition = step.r#if.clone();
        let matched = self.eval_bool(&condition).await.map_err(|error| {
            EngineError::new(format!("if 条件 '{condition}' 求值失败: {error}"))
        })?;
        let branch = if matched { &step.then } else { &step.r#else };
        self.logger.info(format!(
            "if '{condition}' -> {}",
            if matched { "then" } else { "else" }
        ));
        for nested in branch {
            self.check_cancelled()?;
            let nested_label = format!(
                "{parent_label} → {}",
                crate::executor::engine::step_label(nested)
            );
            self.logger.info(format!("▶ Step: {nested_label}"));
            Box::pin(self.run_step_with_modifiers(
                nested,
                step_index,
                &nested_label,
                task_become,
                step_ok,
                step_changed,
                step_skip,
                step_fail,
                step_ignore,
                any_changed_when,
                skip_reasons,
                task_any_changed,
                step_results,
            ))
            .await?;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn run_step_with_modifiers(
        &mut self,
        step: &Step,
        step_index: usize,
        step_label: &str,
        task_become: bool,
        step_ok: &mut usize,
        step_changed: &mut usize,
        step_skip: &mut usize,
        step_fail: &mut usize,
        step_ignore: &mut usize,
        any_changed_when: &mut bool,
        skip_reasons: &mut Vec<String>,
        task_any_changed: &mut bool,
        step_results: &mut Vec<crate::report::StepReport>,
    ) -> Result<()> {
        if !step.r#if.is_empty() {
            return Box::pin(self.run_if_step(
                step,
                step_index,
                step_label,
                task_become,
                step_ok,
                step_changed,
                step_skip,
                step_fail,
                step_ignore,
                any_changed_when,
                skip_reasons,
                task_any_changed,
                step_results,
            ))
            .await;
        }
        let step_become = step.r#become || task_become;
        let mut items: Vec<Value> = Vec::new();
        let mut loop_var = String::new();
        let has_loop = step.r#loop.is_some();

        if let Some(loop_spec) = &step.r#loop {
            loop_var = if step.loop_var.is_empty() {
                "item".to_owned()
            } else {
                step.loop_var.clone()
            };
            items = match loop_spec {
                Value::List(items) => items.clone(),
                Value::String(source) => {
                    let value = self.eval_any(source).await.map_err(|error| {
                        EngineError::new(format!("loop 表达式求值失败: {error}"))
                    })?;
                    match value {
                        Value::List(items) => items,
                        Value::Null => Vec::new(),
                        other => {
                            return Err(EngineError::new(format!(
                                "loop 表达式求值结果是 {}，不是列表",
                                other.type_name()
                            )));
                        }
                    }
                }
                other => {
                    return Err(EngineError::new(format!(
                        "loop 必须是列表或表达式字符串，得到 {}",
                        other.type_name()
                    )));
                }
            };
            if items.is_empty() {
                if self.dry_run {
                    self.logger
                        .info("[DRY RUN] loop 列表为空（离线时 register 来源为空），本步骤不展开");
                } else {
                    self.logger.info("Skipping step: loop 列表为空");
                }
                *step_skip += 1;
                let reason = format!("{step_label}: loop 列表为空");
                skip_reasons.push(reason.clone());
                record_step(
                    step_results,
                    step_index,
                    step_label,
                    status::SKIPPED,
                    "",
                    &reason,
                    None,
                );
                return Ok(());
            }
            self.logger.info(format!(
                "  loop: {} 项，循环变量 {:?}",
                items.len(),
                loop_var
            ));
        } else {
            items.push(Value::Null);
        }

        let mut all_stdout = Vec::new();
        let item_count = items.len();

        for (item_index, item) in items.iter().enumerate() {
            self.check_cancelled()?;
            if has_loop {
                self.vars.insert(loop_var.clone(), item.clone());
                self.vars
                    .insert("item_index".into(), Value::Int(item_index as i64 + 1));
                self.vars
                    .insert("item_count".into(), Value::Int(item_count as i64));
            }
            let item_label = if has_loop {
                self.logger.info(format!(
                    "  ▶ item {}/{}: {}",
                    item_index + 1,
                    item_count,
                    item.to_template_string()
                ));
                if let Value::String(text) = item
                    && text.contains('\n')
                {
                    self.logger.info(format!(
                            "  警告: {loop_var} 项含换行，直接插进命令可能导致命令注入；推荐用 {}shellquote .{loop_var}{}",
                            self.left_delim, self.right_delim
                        ));
                }
                format!("{step_label} [item {}/{}]", item_index + 1, item_count)
            } else {
                step_label.to_owned()
            };

            if !step.creates.is_empty() {
                let path = self.render(&step.creates).map_err(EngineError::new)?;
                if self.dry_run {
                    self.logger.info(format!(
                        "[DRY RUN] 无法离线判断 {path} 是否存在；按「未命中守卫」处理，仍展示该步骤"
                    ));
                } else if self.remote_file_exists(&path).await? {
                    self.logger
                        .info(format!("Skipping step: {path} already exists"));
                    *step_skip += 1;
                    let reason = format!("{step_label}: {path} already exists");
                    skip_reasons.push(reason.clone());
                    record_step(
                        step_results,
                        step_index,
                        &item_label,
                        status::SKIPPED,
                        "",
                        &reason,
                        None,
                    );
                    continue;
                }
            }
            if !step.removes.is_empty() {
                let path = self.render(&step.removes).map_err(EngineError::new)?;
                if self.dry_run {
                    self.logger.info(format!(
                        "[DRY RUN] 无法离线判断 {path} 是否已不存在；按「未命中守卫」处理，仍展示该步骤"
                    ));
                } else if !self.remote_file_exists(&path).await? {
                    self.logger
                        .info(format!("Skipping step: {path} already removed"));
                    *step_skip += 1;
                    let reason = format!("{step_label}: {path} already removed");
                    skip_reasons.push(reason.clone());
                    record_step(
                        step_results,
                        step_index,
                        &item_label,
                        status::SKIPPED,
                        "",
                        &reason,
                        None,
                    );
                    continue;
                }
            }

            let mut max_attempts = 1usize;
            if step.retries > 0 {
                max_attempts = step.retries as usize + 1;
            }
            let mut retry_delay = Duration::from_secs(step.retry_delay.max(0) as u64);
            if retry_delay.is_zero() && (step.retries > 0 || !step.until.is_empty()) {
                retry_delay = Duration::from_secs(5);
            }
            let mut until_max = 1usize;
            if !step.until.is_empty() {
                until_max = max_attempts.max(10);
                if step.retries > 0 {
                    until_max = max_attempts;
                }
            }
            if self.dry_run {
                if until_max > 1 {
                    self.logger.info(format!(
                        "[DRY RUN] 跳过重试/until 轮询（本应尝试 {until_max} 次）"
                    ));
                }
                until_max = 1;
                max_attempts = 1;
            }

            let mut outcome = ActionOutcome::default();
            let mut until_satisfied = false;
            let mut ignored = false;
            let mut stop = false;

            for until_iter in 0..until_max {
                if until_iter > 0 {
                    self.logger.info(format!(
                        "Until iteration {} after {retry_delay:?}",
                        until_iter + 1
                    ));
                    tokio::time::sleep(retry_delay).await;
                    self.check_cancelled()?;
                }

                let mut last_outcome = ActionOutcome::default();
                for attempt in 0..max_attempts {
                    if attempt > 0 {
                        self.logger.info(format!(
                            "Retry {}/{} after {:?}",
                            attempt, step.retries, retry_delay
                        ));
                        tokio::time::sleep(retry_delay).await;
                        self.check_cancelled()?;
                    }
                    last_outcome = self.execute_action(step, step_become).await;
                    if last_outcome.failure.is_none() {
                        break;
                    }
                }
                outcome = last_outcome;

                if let Some(failure) = &outcome.failure
                    && step.failed_when.is_empty()
                {
                    if step.ignore_errors {
                        self.logger
                            .error(format!("Step failed (ignored): {}", failure.message));
                        ignored = true;
                        stop = true;
                        break;
                    }
                    *step_fail += 1;
                    record_step(
                        step_results,
                        step_index,
                        &item_label,
                        status::FAILED,
                        &outcome.stdout,
                        "",
                        Some(&failure.message),
                    );
                    return Err(EngineError::new(failure.message.clone()));
                }

                let stdout = outcome.stdout.trim().to_owned();
                self.vars
                    .insert("result".into(), Value::String(stdout.clone()));
                let failure_code = outcome
                    .failure
                    .as_ref()
                    .and_then(|failure| failure.exit_code);
                let exit_code = match (&outcome.failure, outcome.exit_code.or(failure_code)) {
                    (None, _) => 0,
                    (Some(_), Some(code)) => code,
                    (Some(_), None) => -1,
                };
                self.vars
                    .insert("exit_code".into(), Value::Int(exit_code as i64));
                if !step.register.is_empty() && !has_loop {
                    self.vars
                        .insert(step.register.clone(), Value::String(stdout.clone()));
                    if util::line_count(&stdout) > 1 {
                        self.logger.info(format!(
                            "register '{}' 捕获到 {} 行输出；直接插进命令会把命令拆成多行。取值请用 {}first .{}{} / {}one_line .{}{}",
                            step.register,
                            util::line_count(&stdout),
                            self.left_delim,
                            step.register,
                            self.right_delim,
                            self.left_delim,
                            step.register,
                            self.right_delim
                        ));
                    }
                }
                if has_loop && !stdout.is_empty() {
                    all_stdout.push(stdout);
                }

                if !step.until.is_empty() {
                    let satisfied = self.eval_bool(&step.until).await.map_err(|error| {
                        EngineError::new(format!("until 条件 '{}' 求值失败: {error}", step.until))
                    })?;
                    if satisfied {
                        until_satisfied = true;
                        break;
                    }
                } else {
                    until_satisfied = true;
                    break;
                }
            }

            if !outcome.executed {
                *step_skip += 1;
                let reason = format!("{step_label}: 试运行下未执行（离线无法确认远端状态）");
                skip_reasons.push(reason.clone());
                record_step(
                    step_results,
                    step_index,
                    &item_label,
                    status::SKIPPED,
                    "",
                    &reason,
                    None,
                );
                continue;
            }

            if stop {
                *step_ignore += 1;
                record_step(
                    step_results,
                    step_index,
                    &item_label,
                    status::IGNORED,
                    &outcome.stdout,
                    "",
                    None,
                );
                continue;
            }

            let mut until_exhausted = !step.until.is_empty() && !until_satisfied;
            if until_exhausted && self.dry_run {
                self.logger.info(format!(
                    "[DRY RUN] until 条件 '{}' 未满足（dry-run 下不执行，不作判定）",
                    step.until
                ));
                until_exhausted = false;
            }

            let mut failure = outcome.failure.clone();
            if until_exhausted && failure.is_none() {
                failure = Some(StepFailure::new(format!(
                    "until condition '{}' not satisfied after {} attempts ({:?})",
                    step.until, until_max, retry_delay
                )));
            }

            if !step.failed_when.is_empty() {
                let verdict = self.eval_bool(&step.failed_when).await.map_err(|error| {
                    EngineError::new(format!(
                        "failed_when '{}' 求值失败: {error}",
                        step.failed_when
                    ))
                })?;
                match (verdict, failure.is_some()) {
                    (true, false) => {
                        failure = Some(StepFailure::new(format!(
                            "failed_when '{}' 判定为失败",
                            step.failed_when
                        )));
                    }
                    (false, true) => {
                        self.logger.info(format!(
                            "failed_when '{}' 判定为成功，忽略：{}",
                            step.failed_when,
                            failure
                                .as_ref()
                                .map(|f| f.message.as_str())
                                .unwrap_or_default()
                        ));
                        failure = None;
                    }
                    _ => {}
                }
            }

            if let Some(failure) = &failure {
                if step.ignore_errors {
                    self.logger
                        .error(format!("Step failed (ignored): {}", failure.message));
                    ignored = true;
                } else {
                    *step_fail += 1;
                    record_step(
                        step_results,
                        step_index,
                        &item_label,
                        status::FAILED,
                        &outcome.stdout,
                        "",
                        Some(&failure.message),
                    );
                    return Err(EngineError::new(failure.message.clone()));
                }
            }

            let mut item_did_change = true;
            if let Some(explicit) = outcome.explicit_changed {
                item_did_change = explicit;
                *any_changed_when = true;
            }
            if !step.changed_when.is_empty() {
                *any_changed_when = true;
                let verdict = self.eval_bool(&step.changed_when).await.map_err(|error| {
                    EngineError::new(format!(
                        "changed_when '{}' 求值失败: {error}",
                        step.changed_when
                    ))
                })?;
                item_did_change = verdict;
            }

            if item_did_change {
                *task_any_changed = true;
                if !step.notify.is_empty() {
                    self.handler_state.notify_many(&step.notify);
                    self.logger
                        .debug(format!("  notified handlers: {:?}", step.notify));
                }
            }

            if ignored {
                *step_ignore += 1;
                record_step(
                    step_results,
                    step_index,
                    &item_label,
                    status::IGNORED,
                    &outcome.stdout,
                    "",
                    None,
                );
            } else {
                *step_ok += 1;
                if item_did_change {
                    *step_changed += 1;
                    record_step(
                        step_results,
                        step_index,
                        &item_label,
                        status::CHANGED,
                        &outcome.stdout,
                        "",
                        None,
                    );
                } else {
                    record_step(
                        step_results,
                        step_index,
                        &item_label,
                        status::OK,
                        &outcome.stdout,
                        "",
                        None,
                    );
                }
            }
        }

        if has_loop {
            if !step.register.is_empty() {
                let joined = all_stdout.join("\n");
                self.vars
                    .insert(step.register.clone(), Value::String(joined.clone()));
                if util::line_count(&joined) > 1 {
                    self.logger.info(format!(
                        "register '{}' 捕获到 {} 行输出（loop 汇聚）；直接插进命令会把命令拆成多行。取值请用 {}first .{}{}，还原列表用 {}lines .{}{}",
                        step.register,
                        util::line_count(&joined),
                        self.left_delim,
                        step.register,
                        self.right_delim,
                        self.left_delim,
                        step.register,
                        self.right_delim
                    ));
                }
            }
            self.vars.remove(&loop_var);
            self.vars.remove("item_index");
            self.vars.remove("item_count");
        }

        Ok(())
    }

    pub(crate) fn render(&self, input: &str) -> std::result::Result<String, String> {
        crate::template::render_template(
            input,
            &self.vars,
            self.strict_vars,
            &self.left_delim,
            &self.right_delim,
        )
        .map_err(|error| error.to_string())
    }

    pub(crate) async fn remote_file_exists(&self, path: &str) -> Result<bool> {
        let host = self.host()?;
        let command = format!("test -e {}", escape_shell_arg(path));
        let output = host.run(&command, None).await;
        Ok(output.success())
    }

    pub(crate) async fn execute_run_text(
        &mut self,
        command_text: &str,
        raw: bool,
        become_on: bool,
        timeout: i32,
    ) -> std::result::Result<String, StepFailure> {
        let rendered = if raw {
            self.logger.debug("raw 步骤：跳过模板渲染");
            command_text.to_owned()
        } else {
            self.render(command_text)
                .map_err(|error| StepFailure::new(format!("模板解析失败: {error}")))?
        };
        warn_risky_kill(&rendered, self.logger);
        if self.dry_run {
            self.logger.info(format!("[DRY RUN] Would run: {rendered}"));
            return Ok(String::new());
        }
        let command =
            crate::executor::sudo::become_wrap(&rendered, become_on, &self.user, &self.password);
        self.logger.info(format!("Executing: {command}"));
        let host = self
            .host()
            .map_err(|error| StepFailure::new(error.to_string()))?;
        let timeout = if timeout > 0 {
            Some(Duration::from_secs(timeout as u64))
        } else {
            None
        };
        let output = host.run(&command, timeout).await;
        if !output.success() {
            let error = output.error_text().unwrap_or_default();
            self.logger.error(format!(
                "Command failed: {command}\nStderr: {}",
                output.stderr
            ));
            return Err(StepFailure {
                message: error,
                exit_code: Some(output.exit_code()),
                stdout: output.stdout,
            });
        }
        self.logger.info(format!("Output: {}", output.stdout));
        Ok(output.stdout)
    }
}

pub(crate) struct SyncExprHost<'a> {
    pub(crate) host: Option<&'a dyn RemoteHost>,
    pub(crate) logger: &'a Logger,
    pub(crate) dry_run: bool,
    pub(crate) runtime: Option<tokio::runtime::Handle>,
}

impl ExprHost for SyncExprHost<'_> {
    fn remote_file_exists(&self, path: &str) -> bool {
        if self.dry_run {
            self.logger
                .info(format!("[DRY RUN] 无法离线判断远程文件是否存在：{path}"));
            return false;
        }
        let Some(host) = self.host else {
            return false;
        };
        let command = format!("test -e {}", escape_shell_arg(path));
        let Some(runtime) = &self.runtime else {
            return false;
        };
        let output = tokio::task::block_in_place(|| runtime.block_on(host.run(&command, None)));
        if output.success() {
            self.logger.info(format!("检查远程文件: {path}"));
            true
        } else {
            self.logger.debug(format!(
                "检查远程文件失败: {}",
                output.error_text().unwrap_or_default()
            ));
            false
        }
    }

    fn run_remote(&self, command: &str) -> String {
        if self.dry_run {
            self.logger.info(format!("[DRY RUN] runRemote: {command}"));
            return String::new();
        }
        let Some(host) = self.host else {
            return String::new();
        };
        let Some(runtime) = &self.runtime else {
            return String::new();
        };
        self.logger.info(format!("正在执行: {command}"));
        let output = tokio::task::block_in_place(|| runtime.block_on(host.run(command, None)));
        if output.success() {
            let trimmed = output.stdout.trim().to_owned();
            self.logger.info(format!("执行结果: {trimmed}"));
            trimmed
        } else {
            self.logger.debug(format!(
                "runRemote failed: {}",
                output.error_text().unwrap_or_default()
            ));
            String::new()
        }
    }
}

fn task_matches_tags(task_tags: &[String], filter: &[String]) -> bool {
    if filter.is_empty() {
        return true;
    }
    if task_tags.iter().any(|tag| tag == "always") {
        return true;
    }
    task_tags
        .iter()
        .any(|tag| filter.iter().any(|filter| filter == tag))
}

fn record_step(
    results: &mut Vec<crate::report::StepReport>,
    index: usize,
    label: &str,
    status: &str,
    stdout: &str,
    reason: &str,
    error: Option<&str>,
) {
    const MAX_RESULTS: usize = 200;
    if results.len() >= MAX_RESULTS && status != status::FAILED {
        return;
    }
    results.push(crate::report::StepReport {
        index,
        label: label.to_owned(),
        status: status.to_owned(),
        reason: reason.to_owned(),
        stdout_tail: util::tail_text(stdout, 4096),
        error: error.map(str::to_owned),
        started_at_ms: 0,
        finished_at_ms: crate::util::now_ms(),
    });
}

pub(crate) fn step_label(step: &Step) -> String {
    if !step.name.is_empty() {
        return step.name.clone();
    }
    let label = if !step.r#if.is_empty() {
        format!("if: {}", step.r#if)
    } else if !step.run.is_empty() {
        let first = step.run.lines().next().unwrap_or_default().trim();
        format!("run: {first}")
    } else if let Some(upload) = &step.upload {
        format!("upload: {} -> {}", upload.src, upload.dst)
    } else if let Some(download) = &step.download {
        format!("download: {} -> {}", download.src, download.dst)
    } else if let Some(wait) = &step.wait_for {
        if wait.is_job() {
            format!("wait_for job: {}", wait.job)
        } else if wait.is_process() {
            format!("wait_for process: {}", wait.process)
        } else if wait.is_command() {
            format!("wait_for command: {}", wait.command)
        } else {
            format!("wait_for file: {}", wait.file)
        }
    } else if let Some(kill) = &step.kill_process {
        format!("kill_process: {}", kill.pattern)
    } else if let Some(template) = &step.template {
        format!("template: {}", template.dst)
    } else if let Some(line) = &step.lineinfile {
        format!("lineinfile: {}", line.path)
    } else if let Some(facts) = &step.set_fact {
        format!("set_fact ({} var(s))", facts.len())
    } else if let Some(assert) = &step.assert {
        format!("assert: {}", assert.that)
    } else if step.flush_handlers {
        "flush_handlers".to_owned()
    } else if step.join {
        "join".to_owned()
    } else {
        "<step>".to_owned()
    };
    truncate_label(&label, 80)
}

fn truncate_label(label: &str, max: usize) -> String {
    if label.chars().count() <= max {
        return label.to_owned();
    }
    let mut out: String = label.chars().take(max).collect();
    out.push('…');
    out
}

fn warn_risky_kill(command: &str, logger: &Logger) {
    let has_pkill_force = command
        .split([';', '&', '|', '\n'])
        .any(|part| part.contains("pkill") && part.contains("-f"));
    let has_killall = command.contains("killall");
    if has_pkill_force || has_killall {
        logger.info(
            "⚠️  警告: 命令里出现 pkill -f / killall。非 root 用户执行时命令会被包进 `sudo sh -c '<整条命令>'`，包装进程的命令行里同样含有这个模式，可能连自己一起杀掉（常见退出码 143）。建议改用 `kill_process: {pattern: ...}`，或给 pkill 的模式加 ^ 锚定。",
        );
    }
}
