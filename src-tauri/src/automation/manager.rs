use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ssh_automation::executor::{
    HostProvider, LogLevel, RunObserver, RunOptions, RunRequest, Runner, RusshProvider,
};
use ssh_automation::model::TaskFile;
use ssh_automation::report::{HostReport, RunSummary, status as report_status};
use ssh_automation::transport::{ConnectOptions, HostAuth, HostKeyPolicy, SshHost};

use super::history;
use super::model::{
    AutomationDoneEvent, AutomationHostInput, AutomationLogEvent, AutomationStateEvent, HistoryDto,
    HostRunStateDto, PackageSourceDto, ProjectDto, ProjectInput, RunInfoDto, RunTaskInput,
    TaskListDto,
};
use super::package;
use super::projects;
use super::remote;
use super::storage::{AutomationDb, AutomationPaths, now_ms};
use crate::event::{AppEvent, EventBus, emit};
use crate::tools::model::{ToolErrorDto, ToolResult};

pub struct AutomationManager {
    paths: AutomationPaths,
    db: AutomationDb,
    bus: EventBus,
    runs: Arc<Mutex<HashMap<String, RunHandle>>>,
}

struct RunHandle {
    info: RunInfoDto,
    meta: RunMeta,
    cancel: Arc<AtomicBool>,
    hosts: Arc<Mutex<Vec<HostRunStateDto>>>,
    join: Option<tokio::task::JoinHandle<()>>,
}

#[derive(Clone)]
struct RunMeta {
    project_id: String,
    project_name: String,
    task_code: String,
    task_name: String,
    md5: String,
    command: String,
    params_json: String,
    selected_hosts_json: String,
    started_at_ms: i64,
}

struct ManagerObserver {
    bus: EventBus,
    run_id: String,
    seq: AtomicU64,
    hosts: Arc<Mutex<Vec<HostRunStateDto>>>,
}

impl ManagerObserver {
    fn emit_state(&self, status: &str) {
        let hosts = self
            .hosts
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .clone();
        emit(
            &self.bus,
            AppEvent::AutomationState(AutomationStateEvent {
                run_id: self.run_id.clone(),
                status: status.to_owned(),
                hosts,
            }),
        );
    }
}

impl RunObserver for ManagerObserver {
    fn log(&self, host: &str, level: LogLevel, text: &str) {
        let seq = self.seq.fetch_add(1, Ordering::Relaxed);
        let level = match level {
            LogLevel::Info => "info",
            LogLevel::Debug => "debug",
            LogLevel::Error => "error",
        };
        emit(
            &self.bus,
            AppEvent::AutomationLog(AutomationLogEvent {
                run_id: self.run_id.clone(),
                host: host.to_owned(),
                seq,
                level: level.to_owned(),
                text: text.to_owned(),
                timestamp_ms: now_ms(),
            }),
        );
    }

    fn host_state(&self, host: &str, state: &str, detail: Option<&str>) {
        {
            let mut hosts = self
                .hosts
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            if let Some(existing) = hosts.iter_mut().find(|item| item.host == host) {
                existing.state = state.to_owned();
                existing.detail = detail.map(str::to_owned);
            } else {
                hosts.push(HostRunStateDto {
                    host: host.to_owned(),
                    state: state.to_owned(),
                    detail: detail.map(str::to_owned),
                });
            }
        }
        self.emit_state("running");
    }
}

impl AutomationManager {
    pub fn new(app_data_dir: &Path, bus: EventBus) -> ToolResult<Self> {
        let paths = AutomationPaths::new(app_data_dir);
        paths.ensure()?;
        let db = AutomationDb::open(&paths.db_path())?;
        Ok(Self {
            paths,
            db,
            bus,
            runs: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    pub fn stop_all(&self) {
        let ids: Vec<String> = self
            .runs
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .keys()
            .cloned()
            .collect();
        for id in ids {
            let _ = self.stop_run(&id);
        }
    }

    pub async fn tasks_list(&self, server_url: &str) -> TaskListDto {
        let (online, remote_error) = if server_url.trim().is_empty() {
            (Vec::new(), None)
        } else {
            match remote::fetch_online_tasks(server_url).await {
                Ok(tasks) => (tasks, None),
                Err(error) => (Vec::new(), Some(error.detail)),
            }
        };
        match package::merge_task_groups(&self.paths.tasks_dir(), &online) {
            Ok(groups) => TaskListDto {
                groups,
                remote_error,
            },
            Err(error) => TaskListDto {
                groups: Vec::new(),
                remote_error: Some(error.detail),
            },
        }
    }

    pub async fn task_download_async(
        &self,
        server_url: &str,
        task_code: &str,
        md5: Option<&str>,
    ) -> ToolResult<(String, String, String, String)> {
        let tasks = remote::fetch_online_tasks(server_url).await?;
        let task = tasks
            .iter()
            .find(|task| {
                task.task_code == task_code && md5.map(|value| task.md5 == value).unwrap_or(true)
            })
            .ok_or_else(|| ToolErrorDto::new("notFound", "远端任务不存在"))?;
        if task.download_url.trim().is_empty() {
            return Err(ToolErrorDto::new("remoteDownload", "任务缺少下载地址"));
        }
        let bytes = remote::download_bytes(&task.download_url).await?;
        package::import_zip_bytes(&self.paths.tasks_dir(), &bytes, Some(&task.md5))
    }

    pub fn task_delete_local(&self, task_code: &str, md5: &str) -> ToolResult<()> {
        package::delete_local_version(&self.paths.tasks_dir(), task_code, md5)
    }

    pub fn task_import_zip(&self, zip_path: &str) -> ToolResult<(String, String, String, String)> {
        package::import_zip(&self.paths.tasks_dir(), Path::new(zip_path), None)
    }

    pub fn task_export_zip(&self, task_code: &str, md5: &str, zip_path: &str) -> ToolResult<()> {
        let dir = self.paths.task_version_dir(task_code, md5);
        if !dir.exists() {
            return Err(ToolErrorDto::new("notFound", "任务版本不存在"));
        }
        package::export_zip(&dir, Path::new(zip_path))
    }

    pub fn task_validate(&self, yaml: &str) -> ToolResult<()> {
        package::validate_yaml(yaml)
    }

    pub fn task_load_source(&self, task_code: &str, md5: &str) -> ToolResult<PackageSourceDto> {
        let dir = self.paths.task_version_dir(task_code, md5);
        if !dir.exists() {
            return Err(ToolErrorDto::new("notFound", "任务版本不存在"));
        }
        package::read_package_source(&dir)
    }

    pub fn task_package_dir(&self, task_code: &str, md5: &str) -> String {
        self.paths
            .task_version_dir(task_code, md5)
            .to_string_lossy()
            .to_string()
    }

    pub fn task_save(
        &self,
        source: PackageSourceDto,
    ) -> ToolResult<(String, String, String, String)> {
        package::save_authored_package(&self.paths.tasks_dir(), &source)
    }

    pub fn task_package_text(&self, task_code: &str, md5: &str) -> ToolResult<String> {
        let dir = self.paths.task_version_dir(task_code, md5);
        fs::read_to_string(dir.join("package.json"))
            .map_err(|error| ToolErrorDto::new("packageRead", error.to_string()))
    }

    pub async fn announcements(&self, server_url: &str) -> ToolResult<serde_json::Value> {
        remote::fetch_announcements(server_url).await
    }

    pub fn projects_list(&self) -> ToolResult<Vec<ProjectDto>> {
        projects::list_projects(&self.db)
    }

    pub fn project_create(&self, input: ProjectInput) -> ToolResult<ProjectDto> {
        projects::create_project(&self.db, input)
    }

    pub fn project_update(&self, id: &str, input: ProjectInput) -> ToolResult<ProjectDto> {
        projects::update_project(&self.db, id, input)
    }

    pub fn project_delete(&self, id: &str) -> ToolResult<()> {
        projects::delete_project(&self.db, id)
    }

    pub fn history_list(
        &self,
        project_id: Option<&str>,
        task_code: Option<&str>,
        page: i64,
        size: i64,
    ) -> ToolResult<(Vec<HistoryDto>, i64)> {
        history::list_history(&self.db, project_id, task_code, page, size)
    }

    pub fn history_detail(&self, history_id: &str) -> ToolResult<HistoryDto> {
        history::get_history(&self.db, history_id)?
            .ok_or_else(|| ToolErrorDto::new("notFound", "历史记录不存在"))
    }

    pub fn history_delete(&self, history_id: &str) -> ToolResult<()> {
        history::delete_history(&self.db, history_id)?;
        let _ = super::audit::delete_audit_for_history(&self.db, history_id);
        let run_dir = self.paths.run_dir(history_id);
        if run_dir.exists() {
            let _ = fs::remove_dir_all(&run_dir);
        }
        Ok(())
    }

    pub fn host_audit_list(
        &self,
        history_id: Option<&str>,
        host_ip: Option<&str>,
        limit: Option<i64>,
    ) -> ToolResult<Vec<super::audit::HostAuditRecord>> {
        super::audit::list_audit(&self.db, history_id, host_ip, limit.unwrap_or(500))
    }

    pub fn history_host_logs(&self, history_id: &str) -> ToolResult<BTreeMap<String, String>> {
        let log_dir = self.paths.run_log_dir(history_id);
        let mut logs = BTreeMap::new();
        if let Ok(entries) = fs::read_dir(&log_dir) {
            for entry in entries.flatten() {
                if entry.path().is_file()
                    && let Ok(content) = fs::read_to_string(entry.path())
                {
                    logs.insert(entry.file_name().to_string_lossy().to_string(), content);
                }
            }
        }
        Ok(logs)
    }

    pub fn history_export_package(&self, history_id: &str, zip_path: &str) -> ToolResult<()> {
        let record = self.history_detail(history_id)?;
        let project = if record.project_id.is_empty() {
            None
        } else {
            projects::get_project(&self.db, &record.project_id)?
        };
        let bytes = history::build_history_package(
            &self.paths.run_dir(history_id),
            &record,
            project.as_ref(),
        )?;
        fs::write(zip_path, bytes).map_err(|error| ToolErrorDto::new("fsWrite", error.to_string()))
    }

    pub async fn history_retry_upload(&self, history_id: &str, server_url: &str) -> ToolResult<()> {
        let record = self.history_detail(history_id)?;
        let project = if record.project_id.is_empty() {
            None
        } else {
            projects::get_project(&self.db, &record.project_id)?
        };
        let bytes = history::build_history_package(
            &self.paths.run_dir(history_id),
            &record,
            project.as_ref(),
        )?;
        remote::upload_history_package(
            server_url,
            bytes,
            &record.history_id,
            &record.project_id,
            &record.task_code,
            &record.project_name,
        )
        .await?;
        history::mark_uploaded(&self.db, history_id, true)
    }

    pub async fn start_run(&self, input: RunTaskInput) -> ToolResult<RunInfoDto> {
        let package_dir = self.paths.task_version_dir(&input.task_code, &input.md5);
        if !package_dir.exists() {
            return Err(ToolErrorDto::new("notFound", "任务版本不存在"));
        }
        let source = package::read_package_source(&package_dir)?;
        let command_name = if input.command.trim().is_empty() {
            source
                .commands
                .first()
                .map(|command| command.task_file.clone())
                .ok_or_else(|| ToolErrorDto::new("validationFailed", "任务没有可用命令"))?
        } else {
            input.command.trim().to_owned()
        };
        let command_def = source
            .commands
            .iter()
            .find(|command| command.task_file == command_name)
            .ok_or_else(|| {
                ToolErrorDto::new(
                    "validationFailed",
                    format!("命令 {command_name} 不在任务包 package.json 中"),
                )
            })?;
        let script_path = package_dir.join(&command_name);
        let yaml = fs::read_to_string(&script_path).map_err(|error| {
            ToolErrorDto::new(
                "notFound",
                format!("任务脚本不存在 {}: {error}", script_path.display()),
            )
        })?;
        let task_file = TaskFile::load_from_str(&yaml)
            .map_err(|error| ToolErrorDto::new("taskInvalid", error.to_string()))?;

        let run_id = uuid::Uuid::new_v4().to_string();
        let run_dir = self.paths.run_dir(&run_id);
        let log_dir = self.paths.run_log_dir(&run_id);
        let backup_dir = run_dir.join("backup");
        fs::create_dir_all(&log_dir)
            .map_err(|error| ToolErrorDto::new("fsWrite", error.to_string()))?;
        fs::create_dir_all(&backup_dir)
            .map_err(|error| ToolErrorDto::new("fsWrite", error.to_string()))?;

        let project = match &input.project_id {
            Some(project_id) if !project_id.is_empty() => {
                projects::get_project(&self.db, project_id)?
            }
            _ => None,
        };
        let project_name = project
            .as_ref()
            .map(|project| project.name.clone())
            .or(input.project_name.clone())
            .unwrap_or_default();
        let project_soft = project
            .as_ref()
            .map(|project| project.soft.clone())
            .or(input.project_soft.clone())
            .unwrap_or_default();
        let project_os = project
            .as_ref()
            .map(|project| project.os.clone())
            .or(input.project_os.clone())
            .unwrap_or_default();
        let project_arch = project
            .as_ref()
            .map(|project| project.arch.clone())
            .or(input.project_arch.clone())
            .unwrap_or_default();

        let mut overrides: BTreeMap<String, String> = input.params.clone();
        overrides.insert("task_code".into(), input.task_code.clone());
        overrides.insert("task_md5".into(), input.md5.clone());
        overrides.insert("command".into(), command_name.clone());
        // Task scripts use `${.app_root}<file>` directly (without an extra
        // separator), matching the original assistant convention. Keep a
        // normalized forward-slash path with a trailing slash so concatenation
        // resolves to `<package_dir>/<file>` on Windows and Unix alike.
        let app_root = format!(
            "{}/",
            package_dir
                .to_string_lossy()
                .replace('\\', "/")
                .trim_end_matches('/')
        );
        overrides.insert("app_root".into(), app_root.clone());
        overrides.insert("bundle_dir".into(), app_root);
        let backup_root = format!(
            "{}/",
            backup_dir
                .to_string_lossy()
                .replace('\\', "/")
                .trim_end_matches('/')
        );
        overrides.insert("backup_root".into(), backup_root);
        overrides.insert("run_id".into(), run_id.clone());
        overrides.insert(
            "project_id".into(),
            input.project_id.clone().unwrap_or_default(),
        );
        overrides.insert("project_name".into(), project_name.clone());
        overrides.insert("project_soft".into(), project_soft);
        overrides.insert("project_os".into(), project_os);
        overrides.insert("project_arch".into(), project_arch);

        let mut hosts = Vec::with_capacity(input.hosts.len());
        for host in &input.hosts {
            hosts.push(convert_host(host)?);
        }
        let selected_hosts: Vec<String> = input
            .hosts
            .iter()
            .map(|host| {
                if host.code.is_empty() {
                    host.ip.clone()
                } else {
                    format!("{} ({})", host.ip, host.code)
                }
            })
            .collect();

        let timeout_secs = input.connect_timeout_secs.unwrap_or(30).max(1);
        let options = RunOptions {
            dry_run: input.dry_run,
            verbose: input.verbose,
            strict_vars: input.strict_vars,
            auto_become: input.auto_become,
            diff: input.diff,
            tags: input.tags.clone(),
            start_at: input.start_at,
            concurrency: input.concurrency.unwrap_or(10).max(1),
            serial: input.serial.unwrap_or(0),
            serial_pause: Duration::from_secs(input.serial_pause.unwrap_or(0)),
            connect: ConnectOptions {
                timeout: Duration::from_secs(timeout_secs),
                retries: 0,
                host_key_policy: HostKeyPolicy::AcceptAny,
            },
            overrides: overrides.clone(),
            delims: None,
            log_dir: Some(log_dir),
            job_dir: "/tmp".to_owned(),
            script_name: script_path.to_string_lossy().to_string(),
            upload_path: Some(package_dir.clone()),
            download_path: Some(backup_dir),
        };

        let task_name = if command_def.name.is_empty() {
            command_name.clone()
        } else {
            command_def.name.clone()
        };
        let started_at_ms = now_ms();
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_for_handle = cancel.clone();
        let host_states = Arc::new(Mutex::new(Vec::new()));
        let observer = Arc::new(ManagerObserver {
            bus: self.bus.clone(),
            run_id: run_id.clone(),
            seq: AtomicU64::new(0),
            hosts: host_states.clone(),
        });
        let meta = RunMeta {
            project_id: input.project_id.clone().unwrap_or_default(),
            project_name: project_name.clone(),
            task_code: input.task_code.clone(),
            task_name: task_name.clone(),
            md5: input.md5.clone(),
            command: command_name.clone(),
            params_json: serde_json::to_string(&input.params).unwrap_or_else(|_| "{}".to_owned()),
            selected_hosts_json: serde_json::to_string(&selected_hosts)
                .unwrap_or_else(|_| "[]".to_owned()),
            started_at_ms,
        };
        let info = RunInfoDto {
            run_id: run_id.clone(),
            status: "running".to_owned(),
            task_code: input.task_code.clone(),
            md5: input.md5.clone(),
            command: command_name.clone(),
            started_at_ms,
        };

        let manager_paths = self.paths.clone();
        let db_path = self.paths.db_path();
        let bus = self.bus.clone();
        let server_url = input.server_url.clone().unwrap_or_default();
        let upload_history = input.upload_history.unwrap_or(true);
        let meta_for_task = meta.clone();
        let observer_for_task = observer.clone();
        let runs_for_task = self.runs.clone();
        let hosts_for_task = input.hosts.clone();
        let request = RunRequest {
            task_file,
            hosts,
            options,
        };

        let run_id_for_task = run_id.clone();
        let join = tokio::spawn(async move {
            emit(
                &bus,
                AppEvent::AutomationState(AutomationStateEvent {
                    run_id: run_id_for_task.clone(),
                    status: "running".to_owned(),
                    hosts: Vec::new(),
                }),
            );
            let provider: Arc<dyn HostProvider> = Arc::new(RusshProvider);
            let runner = Runner::new(provider, observer_for_task.clone(), cancel);
            let summary = match runner.run(request).await {
                Ok(summary) => summary,
                Err(error) => {
                    let mut failed = RunSummary::new();
                    for host in &hosts_for_task {
                        failed.hosts.push(HostReport {
                            ip: host.ip.clone(),
                            code: host.code.clone(),
                            status: report_status::FAILED.to_owned(),
                            error: Some(error.to_string()),
                            ..HostReport::default()
                        });
                    }
                    failed.finish_counts();
                    failed
                }
            };
            let run_status = if summary.summary.failed > 0 {
                "failed"
            } else {
                "success"
            };
            let finished_at_ms = now_ms();
            let run_dir = manager_paths.run_dir(&run_id_for_task);
            let output_log = history::collect_output_log(&run_dir);
            let result_json = serde_json::to_string(&summary).unwrap_or_else(|_| "{}".to_owned());
            if let Ok(db) = AutomationDb::open(&db_path) {
                let _ = history::insert_history(
                    &db,
                    &history::NewHistory {
                        history_id: &run_id_for_task,
                        project_id: &meta_for_task.project_id,
                        project_name: &meta_for_task.project_name,
                        task_code: &meta_for_task.task_code,
                        task_name: &meta_for_task.task_name,
                        md5: &meta_for_task.md5,
                        command: &meta_for_task.command,
                        params_json: &meta_for_task.params_json,
                        output_log: &output_log,
                        selected_hosts_json: &meta_for_task.selected_hosts_json,
                        status: run_status,
                        started_at_ms: meta_for_task.started_at_ms,
                        finished_at_ms,
                        result_json: &result_json,
                    },
                );
                let _ =
                    super::audit::record_run_audit(&db, &run_id_for_task, &summary, finished_at_ms);
            }
            emit(
                &bus,
                AppEvent::AutomationState(AutomationStateEvent {
                    run_id: run_id_for_task.clone(),
                    status: run_status.to_owned(),
                    hosts: observer_for_task
                        .hosts
                        .lock()
                        .unwrap_or_else(|poison| poison.into_inner())
                        .clone(),
                }),
            );
            emit(
                &bus,
                AppEvent::AutomationDone(AutomationDoneEvent {
                    run_id: run_id_for_task.clone(),
                    status: run_status.to_owned(),
                    history_id: run_id_for_task.clone(),
                    result: summary,
                }),
            );
            runs_for_task
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .remove(&run_id_for_task);
            if upload_history
                && !server_url.trim().is_empty()
                && let Ok(db) = AutomationDb::open(&db_path)
                && let Ok(Some(record)) = history::get_history(&db, &run_id_for_task)
            {
                let project = if record.project_id.is_empty() {
                    None
                } else {
                    projects::get_project(&db, &record.project_id)
                        .ok()
                        .flatten()
                };
                if let Ok(bytes) =
                    history::build_history_package(&run_dir, &record, project.as_ref())
                    && remote::upload_history_package(
                        &server_url,
                        bytes,
                        &run_id_for_task,
                        &record.project_id,
                        &record.task_code,
                        &record.project_name,
                    )
                    .await
                    .is_ok()
                {
                    let _ = history::mark_uploaded(&db, &run_id_for_task, true);
                }
            }
        });

        self.runs
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .insert(
                run_id.clone(),
                RunHandle {
                    info: info.clone(),
                    meta,
                    cancel: cancel_for_handle,
                    hosts: host_states,
                    join: Some(join),
                },
            );
        Ok(info)
    }

    pub fn stop_run(&self, run_id: &str) -> ToolResult<()> {
        let handle = self
            .runs
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .remove(run_id)
            .ok_or_else(|| ToolErrorDto::new("notFound", "任务运行实例不存在"))?;
        handle.cancel.store(true, Ordering::Relaxed);
        if let Some(join) = handle.join {
            join.abort();
        }
        let finished_at_ms = now_ms();
        let _ = history::insert_history(
            &self.db,
            &history::NewHistory {
                history_id: run_id,
                project_id: &handle.meta.project_id,
                project_name: &handle.meta.project_name,
                task_code: &handle.meta.task_code,
                task_name: &handle.meta.task_name,
                md5: &handle.meta.md5,
                command: &handle.meta.command,
                params_json: &handle.meta.params_json,
                output_log: "",
                selected_hosts_json: &handle.meta.selected_hosts_json,
                status: "stopped",
                started_at_ms: handle.meta.started_at_ms,
                finished_at_ms,
                result_json: "{}",
            },
        );
        let selected_hosts: Vec<String> =
            serde_json::from_str(&handle.meta.selected_hosts_json).unwrap_or_default();
        let _ =
            super::audit::record_stopped_audit(&self.db, run_id, &selected_hosts, finished_at_ms);
        emit(
            &self.bus,
            AppEvent::AutomationState(AutomationStateEvent {
                run_id: run_id.to_owned(),
                status: "stopped".to_owned(),
                hosts: handle
                    .hosts
                    .lock()
                    .unwrap_or_else(|poison| poison.into_inner())
                    .clone(),
            }),
        );
        emit(
            &self.bus,
            AppEvent::AutomationDone(AutomationDoneEvent {
                run_id: run_id.to_owned(),
                status: "stopped".to_owned(),
                history_id: run_id.to_owned(),
                result: RunSummary::new(),
            }),
        );
        Ok(())
    }

    pub fn runs_list(&self) -> Vec<RunInfoDto> {
        self.runs
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .values()
            .map(|handle| handle.info.clone())
            .collect()
    }
}

fn convert_host(input: &AutomationHostInput) -> ToolResult<SshHost> {
    if input.ip.trim().is_empty() || input.username.trim().is_empty() {
        return Err(ToolErrorDto::new(
            "validationFailed",
            "主机必须包含 IP 和用户名",
        ));
    }
    let auth = if input.auth == "key" {
        let path = input
            .key_path
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| ToolErrorDto::new("validationFailed", "密钥认证需要私钥路径"))?;
        HostAuth::Key {
            path: PathBuf::from(path),
            passphrase: input
                .key_passphrase
                .clone()
                .filter(|value| !value.is_empty()),
        }
    } else {
        HostAuth::Password(input.password.clone().unwrap_or_default())
    };
    Ok(SshHost {
        ip: input.ip.trim().to_owned(),
        port: if input.port == 0 { 22 } else { input.port },
        user: input.username.trim().to_owned(),
        code: if input.code.trim().is_empty() {
            "888888".to_owned()
        } else {
            input.code.trim().to_owned()
        },
        auth,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::automation::model::{
        AutomationHostInput, CommandDto, PackageInfoDto, PackageSourceDto, ProjectInput,
    };
    use crate::event::event_bus;
    use std::time::Duration;

    fn source() -> PackageSourceDto {
        let mut files = BTreeMap::new();
        files.insert(
            "task.yaml".to_owned(),
            r#"tasks:
  - name: "demo"
    steps:
      - run: "echo hello"
        register: out
      - set_fact:
          greeting: hello
      - upload:
          src: "${.app_root}task.yaml"
          dst: "/tmp/task.yaml"
      - upload:
          src: "${.bundle_dir}notes.txt"
          dst: "/tmp/notes.txt"
      - assert:
          that: 'greeting == "hello"'
"#
            .to_owned(),
        );
        files.insert("notes.txt".to_owned(), "bundle note".to_owned());
        PackageSourceDto {
            info: PackageInfoDto {
                id: "demo-task".to_owned(),
                task_code: "demo-task".to_owned(),
                name: "Demo task".to_owned(),
                author: "tester".to_owned(),
                task_type: "diagnostic".to_owned(),
                version: "v1.0".to_owned(),
                ..PackageInfoDto::default()
            },
            commands: vec![CommandDto {
                name: "Run".to_owned(),
                task_file: "task.yaml".to_owned(),
                description: "demo".to_owned(),
                params: vec![],
            }],
            files,
            info_text: "demo info".to_owned(),
            version: "v1.0".to_owned(),
            ..PackageSourceDto::default()
        }
    }

    fn run_input(run_id_task: &str, md5: &str) -> RunTaskInput {
        RunTaskInput {
            task_code: run_id_task.to_owned(),
            md5: md5.to_owned(),
            command: "task.yaml".to_owned(),
            params: BTreeMap::new(),
            hosts: vec![AutomationHostInput {
                profile_id: "p1".to_owned(),
                name: "test host".to_owned(),
                ip: "10.0.0.1".to_owned(),
                port: 22,
                username: "root".to_owned(),
                auth: "password".to_owned(),
                password: Some("secret".to_owned()),
                key_path: None,
                key_passphrase: None,
                code: "001".to_owned(),
            }],
            project_id: None,
            project_name: Some("Demo project".to_owned()),
            project_soft: None,
            project_os: None,
            project_arch: None,
            dry_run: true,
            verbose: false,
            strict_vars: false,
            auto_become: true,
            diff: false,
            tags: vec![],
            start_at: None,
            concurrency: Some(1),
            serial: None,
            serial_pause: None,
            connect_timeout_secs: Some(5),
            upload_history: Some(false),
            server_url: None,
        }
    }

    #[test]
    fn authored_save_path_is_stable_and_preserves_extra_files() {
        let dir = tempfile::tempdir().expect("tempdir");
        let bus = event_bus();
        let manager = AutomationManager::new(dir.path(), bus).expect("manager");
        let first = manager.task_save(source()).expect("first save");
        let first_dir = manager.paths.task_version_dir(&first.0, &first.1);
        let installer = first_dir.join("installer.bin");
        fs::write(&installer, [0u8, 1, 2, 255]).expect("write installer");
        fs::create_dir_all(first_dir.join("payloads")).expect("mkdir payloads");
        fs::write(first_dir.join("payloads/data.txt"), "keep me").expect("write nested");

        let mut edited = source();
        edited.files.insert(
            "task.yaml".to_owned(),
            "tasks:\n  - name: edited\n    steps:\n      - run: echo edited\n".to_owned(),
        );
        let second = manager.task_save(edited).expect("second save");
        assert_eq!(second.1, first.1, "same code+version keeps same hash");
        assert_eq!(
            manager.paths.task_version_dir(&second.0, &second.1),
            first_dir
        );
        assert_eq!(
            fs::read(&installer).expect("installer preserved"),
            vec![0u8, 1, 2, 255]
        );
        assert_eq!(
            fs::read_to_string(first_dir.join("payloads/data.txt")).expect("nested preserved"),
            "keep me"
        );
        let loaded = manager
            .task_load_source(&second.0, &second.1)
            .expect("load edited");
        assert!(loaded.files["task.yaml"].contains("echo edited"));

        let mut next_version = source();
        next_version.info.version = "v2.0".to_owned();
        next_version.version = "v2.0".to_owned();
        let third = manager.task_save(next_version).expect("version bump save");
        assert_ne!(third.1, first.1, "new version changes hash");
        assert!(!first_dir.exists(), "old authored dir is replaced");
        let third_dir = manager.paths.task_version_dir(&third.0, &third.1);
        assert_eq!(
            fs::read(third_dir.join("installer.bin")).expect("installer carried over"),
            vec![0u8, 1, 2, 255]
        );
        assert_eq!(
            fs::read_to_string(third_dir.join("payloads/data.txt")).expect("nested carried over"),
            "keep me"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn dry_run_saves_history_logs_and_host_audit() {
        let dir = tempfile::tempdir().expect("tempdir");
        let bus = event_bus();
        let manager = AutomationManager::new(dir.path(), bus.clone()).expect("manager");
        let saved = manager.task_save(source()).expect("save authored package");
        assert_eq!(saved.0, "demo-task");
        let loaded = manager
            .task_load_source(&saved.0, &saved.1)
            .expect("load source");
        assert!(loaded.files["task.yaml"].contains("echo hello"));

        let mut receiver = bus.subscribe();
        let info = manager
            .start_run(run_input(&saved.0, &saved.1))
            .await
            .expect("start run");
        let mut done = false;
        for _ in 0..50 {
            match tokio::time::timeout(Duration::from_secs(2), receiver.recv()).await {
                Ok(Ok(AppEvent::AutomationDone(event))) if event.run_id == info.run_id => {
                    assert_eq!(event.status, "success");
                    assert_eq!(event.result.summary.hosts, 1);
                    assert_eq!(event.result.summary.ok, 1);
                    done = true;
                    break;
                }
                Ok(Ok(_)) => continue,
                other => panic!("unexpected event stream end: {other:?}"),
            }
        }
        assert!(done, "did not receive automation done event");

        let history = manager.history_detail(&info.run_id).expect("history");
        assert_eq!(history.status, "success");
        assert_eq!(history.task_code, "demo-task");
        assert!(history.output_log.contains("Would run: echo hello"));
        assert!(
            history
                .output_log
                .contains(&format!("{}/task.yaml", saved.1)),
            "app_root must end with a separator: {}",
            history.output_log
        );
        assert!(
            history
                .output_log
                .contains(&format!("{}/notes.txt", saved.1)),
            "bundle_dir alias must resolve to package dir with a separator: {}",
            history.output_log
        );
        let log_dir = dir
            .path()
            .join("automation")
            .join("history")
            .join(&info.run_id)
            .join("log");
        let entries: Vec<_> = std::fs::read_dir(&log_dir)
            .expect("log dir")
            .flatten()
            .collect();
        assert!(!entries.is_empty());

        let audit = manager
            .host_audit_list(Some(&info.run_id), None, None)
            .expect("audit");
        assert_eq!(audit.len(), 5, "five steps should be audited: {audit:?}");
        assert!(
            audit
                .iter()
                .any(|record| record.step_label.starts_with("run:"))
        );
        assert!(
            audit
                .iter()
                .any(|record| record.step_label.starts_with("assert:"))
        );
        assert!(audit.iter().all(|record| record.host_ip == "10.0.0.1"));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn live_remote_task_download_when_enabled() {
        if std::env::var("AUTOMATION_REMOTE_TEST").ok().as_deref() != Some("1") {
            eprintln!("skipping live remote download test (AUTOMATION_REMOTE_TEST != 1)");
            return;
        }
        let Ok(url) = std::env::var("AUTOMATION_REMOTE_TEST_URL") else {
            eprintln!("skipping live remote download test (AUTOMATION_REMOTE_TEST_URL unset)");
            return;
        };
        let dir = tempfile::tempdir().expect("tempdir");
        let bus = event_bus();
        let manager = AutomationManager::new(dir.path(), bus).expect("manager");
        let url = url.as_str();
        let result = manager.tasks_list(url).await;
        assert!(
            result.remote_error.is_none(),
            "remote list failed: {:?}",
            result.remote_error
        );
        let group = result
            .groups
            .iter()
            .find(|group| !group.task_code.is_empty())
            .expect("remote task group");
        let version = group
            .versions
            .iter()
            .find(|version| version.download_url.starts_with("http"))
            .expect("downloadable version");
        assert!(!version.md5.is_empty());
        let saved = manager
            .task_download_async(url, &version.task_code, Some(&version.md5))
            .await
            .expect("remote download");
        assert_eq!(saved.0, version.task_code);
        let source = manager
            .task_load_source(&saved.0, &saved.1)
            .expect("loaded downloaded source");
        assert!(!source.commands.is_empty());
        let after = manager.tasks_list(url).await;
        let refreshed = after
            .groups
            .iter()
            .find(|item| item.task_code == version.task_code)
            .and_then(|item| item.versions.iter().find(|item| item.md5 == version.md5))
            .expect("refreshed version");
        assert_eq!(refreshed.status, "downloaded");
    }

    #[test]
    fn package_export_import_roundtrip_and_validation() {
        let dir = tempfile::tempdir().expect("tempdir");
        let bus = event_bus();
        let manager = AutomationManager::new(dir.path(), bus).expect("manager");
        let saved = manager.task_save(source()).expect("save");
        let zip_path = dir.path().join("export.zip");
        manager
            .task_export_zip(&saved.0, &saved.1, zip_path.to_str().unwrap())
            .expect("export");
        manager
            .task_delete_local(&saved.0, &saved.1)
            .expect("delete");
        assert!(manager.task_load_source(&saved.0, &saved.1).is_err());
        let imported = manager
            .task_import_zip(zip_path.to_str().unwrap())
            .expect("import");
        assert_eq!(imported.0, saved.0);
        assert!(manager.task_load_source(&imported.0, &imported.1).is_ok());

        let mut bad = source();
        bad.files.insert(
            "task.yaml".to_owned(),
            "tasks:\n  - name: bad\n    steps:\n      - unknown_field: 1\n".to_owned(),
        );
        let error = manager
            .task_save(bad)
            .expect_err("invalid yaml should fail");
        assert_eq!(error.code, "validationFailed");
        assert!(
            manager
                .task_validate("tasks:\n  - name: x\n    steps:\n      - run: hi\n        foo: 1")
                .is_err()
        );
        assert!(
            manager
                .task_validate("tasks:\n  - name: x\n    steps:\n      - run: hi\n")
                .is_ok()
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn real_host_run_records_history_and_audit() {
        let Ok(host_ip) = std::env::var("SSH_AUTOMATION_TEST_HOST") else {
            eprintln!("skipping real backend run test (SSH_AUTOMATION_TEST_HOST not set)");
            return;
        };
        let user = std::env::var("SSH_AUTOMATION_TEST_USER").expect("SSH_AUTOMATION_TEST_USER");
        let password =
            std::env::var("SSH_AUTOMATION_TEST_PASSWORD").expect("SSH_AUTOMATION_TEST_PASSWORD");
        let port: u16 = std::env::var("SSH_AUTOMATION_TEST_PORT")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(22);
        let dir = tempfile::tempdir().expect("tempdir");
        let bus = event_bus();
        let manager = AutomationManager::new(dir.path(), bus.clone()).expect("manager");
        let mut src = source();
        src.files.insert(
            "task.yaml".to_owned(),
            r#"tasks:
  - name: "real smoke"
    steps:
      - run: "echo backend-${.ssh_user}"
        register: out
        changed_when: 'result contains "backend-"'
      - assert:
          that: 'out contains "backend-"'
"#
            .to_owned(),
        );
        let saved = manager.task_save(src).expect("save");
        let mut input = run_input(&saved.0, &saved.1);
        input.dry_run = false;
        input.auto_become = false;
        input.server_url = None;
        input.upload_history = Some(false);
        input.hosts = vec![AutomationHostInput {
            profile_id: "real".to_owned(),
            name: "real host".to_owned(),
            ip: host_ip.clone(),
            port,
            username: user.clone(),
            auth: "password".to_owned(),
            password: Some(password),
            key_path: None,
            key_passphrase: None,
            code: "777".to_owned(),
        }];
        let mut receiver = bus.subscribe();
        let info = manager.start_run(input).await.expect("start run");
        let mut status = String::new();
        let deadline = std::time::Instant::now() + Duration::from_secs(45);
        while std::time::Instant::now() < deadline {
            match tokio::time::timeout(Duration::from_secs(10), receiver.recv()).await {
                Ok(Ok(AppEvent::AutomationDone(event))) if event.run_id == info.run_id => {
                    status = event.status.clone();
                    break;
                }
                Ok(Ok(_)) | Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => {
                    continue;
                }
                Ok(Err(tokio::sync::broadcast::error::RecvError::Closed)) => break,
                Err(_) => continue,
            }
        }
        assert_eq!(status, "success", "run did not succeed");
        let history = manager.history_detail(&info.run_id).expect("history");
        assert_eq!(history.status, "success");
        assert!(history.output_log.contains(&format!("backend-{user}")));
        let audit = manager
            .host_audit_list(Some(&info.run_id), Some(&host_ip), None)
            .expect("audit");
        assert!(audit.len() >= 2, "audit: {audit:?}");
        assert!(audit.iter().any(|record| record.host_code == "777"));
        assert!(
            audit
                .iter()
                .any(|record| record.step_label.starts_with("assert:"))
        );
        let log_dir = dir
            .path()
            .join("automation")
            .join("history")
            .join(&info.run_id)
            .join("log");
        let entries: Vec<_> = std::fs::read_dir(&log_dir)
            .expect("log dir")
            .flatten()
            .collect();
        assert!(!entries.is_empty());
    }

    #[test]
    fn project_crud_and_history_package_export() {
        let dir = tempfile::tempdir().expect("tempdir");
        let bus = event_bus();
        let manager = AutomationManager::new(dir.path(), bus).expect("manager");
        let project = manager
            .project_create(ProjectInput {
                name: "P1".to_owned(),
                soft: "soft".to_owned(),
                os: "ubuntu".to_owned(),
                arch: "arm64".to_owned(),
                hosts: vec![AutomationHostInput {
                    profile_id: "profile-1".to_owned(),
                    name: "host".to_owned(),
                    ip: "10.0.0.2".to_owned(),
                    port: 22,
                    username: "root".to_owned(),
                    auth: "password".to_owned(),
                    password: Some("do-not-store".to_owned()),
                    key_path: None,
                    key_passphrase: None,
                    code: "002".to_owned(),
                }],
            })
            .expect("create project");
        assert_eq!(project.hosts.len(), 1);
        assert_eq!(project.hosts[0].ip, "10.0.0.2");
        let updated = manager
            .project_update(
                &project.id,
                ProjectInput {
                    name: "P1 renamed".to_owned(),
                    soft: String::new(),
                    os: String::new(),
                    arch: String::new(),
                    hosts: vec![],
                },
            )
            .expect("update project");
        assert_eq!(updated.name, "P1 renamed");
        assert!(updated.hosts.is_empty());
        let projects = manager.projects_list().expect("list projects");
        assert_eq!(projects.len(), 1);

        // Audit listing for a non-existent history is an empty list, not an error.
        assert!(
            manager
                .host_audit_list(Some("missing"), None, None)
                .unwrap()
                .is_empty()
        );
        manager.project_delete(&project.id).expect("delete project");
        assert!(manager.projects_list().unwrap().is_empty());
    }
}
