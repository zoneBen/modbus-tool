//! Step action implementations for the task engine.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::error::{EngineError, Result};
use crate::executor::diff::{DiffKind, lcs_diff};
use crate::executor::engine::{ActionOutcome, Engine, StepFailure};
use crate::executor::jobcmd::{
    build_kill_process_command, build_process_probe, build_upload_move_command,
    build_wait_for_command, build_wait_for_regex_command, describe_needles,
};
use crate::executor::jobs::{JobWaitError, job_names, start_background_job, wait_for_job};
use crate::executor::lineinfile::LineEditor;
use crate::executor::sudo::{become_wrap, escape_shell_arg, sudo_wrap};
use crate::model::{LineInFileSpec, Step, TemplateSpec, WaitForSpec};
use crate::util;
use crate::value::Value;

impl Engine<'_> {
    pub(crate) async fn execute_action(&mut self, step: &Step, become_on: bool) -> ActionOutcome {
        if !step.run.is_empty() {
            if step.background || step.r#async {
                return self.execute_background(step, become_on).await;
            }
            let result = self
                .execute_run_text(&step.run, step.raw, become_on, step.timeout)
                .await;
            return match result {
                Ok(stdout) => ActionOutcome {
                    stdout,
                    executed: true,
                    explicit_changed: None,
                    failure: None,
                    exit_code: None,
                },
                Err(failure) => ActionOutcome {
                    stdout: failure.stdout.clone(),
                    executed: true,
                    explicit_changed: None,
                    failure: Some(failure),
                    exit_code: None,
                },
            };
        }
        if let Some(wait) = &step.wait_for {
            return self.execute_wait_for(step, wait, become_on).await;
        }
        if let Some(kill) = &step.kill_process {
            return self.execute_kill_process(step, kill, become_on).await;
        }
        if let Some(upload) = &step.upload {
            return self.execute_upload(step, upload, become_on).await;
        }
        if let Some(download) = &step.download {
            return self.execute_download(step, download, become_on).await;
        }
        if let Some(template) = &step.template {
            return self.execute_template(step, template, become_on).await;
        }
        if let Some(line) = &step.lineinfile {
            return self.execute_lineinfile(step, line, become_on).await;
        }
        if let Some(facts) = &step.set_fact {
            return self.execute_set_fact(facts).await;
        }
        if let Some(assert) = &step.assert {
            return self.execute_assert(assert).await;
        }
        if step.join {
            return self.execute_join(step, become_on).await;
        }
        if step.flush_handlers {
            return self.execute_flush_handlers(become_on).await;
        }
        ActionOutcome {
            executed: true,
            ..ActionOutcome::default()
        }
    }

    async fn execute_background(&mut self, step: &Step, become_on: bool) -> ActionOutcome {
        let rendered = if step.raw {
            self.logger.debug("raw 步骤：跳过模板渲染");
            step.run.clone()
        } else {
            match self.render(&step.run) {
                Ok(rendered) => rendered,
                Err(error) => {
                    return ActionOutcome::failure(format!("模板解析失败: {error}"));
                }
            }
        };
        warn_background_kill(&rendered, self.logger);

        let name = if step.r#async {
            self.async_seq += 1;
            if !step.name.is_empty() {
                step.name.clone()
            } else {
                format!("async_{}", self.async_seq)
            }
        } else if !step.job.is_empty() {
            step.job.clone()
        } else {
            self.async_seq += 1;
            format!("bg_{}", self.async_seq)
        };

        let timeout = if step.timeout > 0 {
            Some(Duration::from_secs(step.timeout as u64))
        } else {
            None
        };
        let started = start_background_job(
            self.host,
            &rendered,
            &name,
            become_on,
            &self.user,
            &self.password,
            timeout,
            &self.job_dir,
            self.logger,
            self.dry_run,
        )
        .await;

        let (mut job, pid) = match started {
            Ok(value) => value,
            Err(error) => return ActionOutcome::failure(error.to_string()),
        };
        job.pid = pid.max(0) as u32;

        if step.r#async {
            self.async_jobs.push(job);
            return ActionOutcome {
                stdout: if pid > 0 {
                    pid.to_string()
                } else {
                    String::new()
                },
                executed: true,
                explicit_changed: None,
                failure: None,
                exit_code: None,
            };
        }
        if !step.job.is_empty() {
            if let Some(previous) = self.jobs.get(&job.name) {
                self.logger.info(format!(
                    "job {:?} 重新注册：旧作业 (pid={}, log={}) 的句柄被替换",
                    job.name, previous.pid, previous.log_file
                ));
            }
            self.jobs.insert(job.name.clone(), job);
        }
        ActionOutcome {
            stdout: if pid > 0 {
                pid.to_string()
            } else {
                String::new()
            },
            executed: true,
            explicit_changed: None,
            failure: None,
            exit_code: None,
        }
    }

    #[allow(unused_assignments)]
    async fn execute_wait_for(
        &mut self,
        _step: &Step,
        wait: &WaitForSpec,
        become_on: bool,
    ) -> ActionOutcome {
        if wait.is_job() {
            if self.dry_run {
                let what = if wait.job_waits_for_finish() {
                    "结束"
                } else {
                    "开始运行"
                };
                self.logger.info(format!(
                    "[DRY RUN] 无法离线确认 job {:?} 是否{what}；跳过等待",
                    wait.job
                ));
                return ActionOutcome {
                    executed: false,
                    ..ActionOutcome::default()
                };
            }
            let Some(job) = self.jobs.get(&wait.job).cloned() else {
                return ActionOutcome::failure(format!(
                    "wait_for job {:?} 未注册（background 步骤是否被跳过，或名字写错？）",
                    wait.job
                ));
            };
            let state = if wait.job_waits_for_finish() {
                "absent"
            } else {
                "present"
            };
            let host = match self.host() {
                Ok(host) => host,
                Err(error) => return ActionOutcome::failure(error.to_string()),
            };
            let result = wait_for_job(
                host,
                &job,
                state,
                wait.expected_exit_code(),
                wait.timeout,
                wait.interval,
                become_on,
                &self.user,
                &self.password,
                self.logger,
            )
            .await;
            return match result {
                Ok(tail) => ActionOutcome {
                    stdout: tail,
                    executed: true,
                    explicit_changed: Some(false),
                    failure: None,
                    exit_code: None,
                },
                Err(error) => ActionOutcome {
                    stdout: String::new(),
                    executed: true,
                    explicit_changed: Some(false),
                    failure: Some(StepFailure::from_job(error)),
                    exit_code: None,
                },
            };
        }

        let timeout = if wait.timeout <= 0 { 60 } else { wait.timeout };
        let interval = if wait.interval <= 0 { 2 } else { wait.interval };

        let mut check_command = String::new();
        let mut waiting_for = String::new();
        let mut offline_what = String::new();
        let expect_rc = if wait.is_command() {
            wait.expected_exit_code()
        } else {
            0
        };

        if wait.is_process() {
            let pattern = match self.render(&wait.process) {
                Ok(pattern) => pattern,
                Err(error) => {
                    return ActionOutcome::failure(format!(
                        "wait_for process 渲染失败 {:?}: {error}",
                        wait.process
                    ));
                }
            };
            if pattern.trim().is_empty() {
                return ActionOutcome::failure(format!(
                    "wait_for process {:?} 渲染后为空（会匹配到几乎所有命令行）",
                    wait.process
                ));
            }
            let probe = build_process_probe(&pattern);
            if wait.waits_for_exit() {
                check_command = format!("! {probe}");
                waiting_for = format!("process {pattern:?} to exit");
                offline_what = format!("进程 {pattern:?} 是否已退出");
            } else {
                check_command = probe;
                waiting_for = format!("process {pattern:?} to be running");
                offline_what = format!("进程 {pattern:?} 是否在运行");
            }
        } else if wait.is_command() {
            let rendered = match self.render(&wait.command) {
                Ok(rendered) => rendered,
                Err(error) => {
                    return ActionOutcome::failure(format!(
                        "wait_for command 渲染失败 {:?}: {error}",
                        wait.command
                    ));
                }
            };
            if rendered.trim().is_empty() {
                return ActionOutcome::failure(format!(
                    "wait_for command {:?} 渲染后为空（空命令无法作为等待条件）",
                    wait.command
                ));
            }
            check_command = rendered.clone();
            waiting_for = format!("command to exit {expect_rc}: {}", one_line(&rendered));
            offline_what = format!("命令 {:?} 是否返回退出码 {expect_rc}", one_line(&rendered));
        } else {
            let file = match self.render(&wait.file) {
                Ok(file) => file,
                Err(error) => {
                    return ActionOutcome::failure(format!("wait_for file 渲染失败: {error}"));
                }
            };
            if let Some(regex) = &wait.regex {
                let pattern = match self.render(regex) {
                    Ok(pattern) => pattern,
                    Err(error) => {
                        return ActionOutcome::failure(format!(
                            "wait_for regex 渲染失败 {regex:?}: {error}"
                        ));
                    }
                };
                if pattern.is_empty() {
                    return ActionOutcome::failure(format!(
                        "wait_for regex {regex:?} 渲染后为空（空正则匹配任何内容）"
                    ));
                }
                check_command = build_wait_for_regex_command(&pattern, &file);
                waiting_for = format!("file {file} to match regex {pattern:?}");
                offline_what = format!("{file} 是否匹配正则 {pattern:?}");
            } else {
                let mut needles = Vec::new();
                for needle in wait.needles() {
                    match self.render(&needle) {
                        Ok(rendered) => needles.push(rendered),
                        Err(error) => {
                            return ActionOutcome::failure(format!(
                                "wait_for contains 渲染失败 {needle:?}: {error}"
                            ));
                        }
                    }
                }
                let targets = describe_needles(&needles);
                check_command = build_wait_for_command(&needles, &file);
                waiting_for = format!("file {file} to contain {targets}");
                offline_what = format!("{file} 是否包含 {targets}");
            }
        }

        if self.dry_run {
            self.logger.info(format!(
                "[DRY RUN] 无法离线确认 {offline_what}；跳过等待（本应轮询 {timeout}s，间隔 {interval}s）"
            ));
            return ActionOutcome {
                executed: false,
                ..ActionOutcome::default()
            };
        }

        self.logger.info(format!(
            "Waiting for {waiting_for} (timeout={timeout}s, interval={interval}s)"
        ));
        let deadline = Instant::now() + Duration::from_secs(timeout as u64);
        let mut last_rc = -1;
        let mut last_stdout = String::new();
        let mut last_stderr = String::new();
        let mut last_error: Option<String> = None;

        loop {
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            let remaining = deadline.saturating_duration_since(now);
            let host = match self.host() {
                Ok(host) => host,
                Err(error) => return ActionOutcome::failure(error.to_string()),
            };
            let check = crate::executor::jobs::run_wait_for_check(
                host,
                &check_command,
                become_on,
                &self.user,
                &self.password,
                remaining,
            )
            .await;
            match check {
                Err(error) if error.fatal => {
                    return ActionOutcome {
                        executed: true,
                        explicit_changed: Some(false),
                        failure: Some(StepFailure::from_job(error)),
                        ..ActionOutcome::default()
                    };
                }
                Err(error) => {
                    last_error = Some(error.message);
                    last_rc = -1;
                }
                Ok(outcome) => {
                    last_rc = outcome.rc;
                    last_stdout = outcome.stdout;
                    last_stderr = outcome.stderr;
                    last_error = outcome.error;
                    if outcome.rc == expect_rc {
                        self.logger
                            .info(format!("WaitFor satisfied: {waiting_for}"));
                        return ActionOutcome {
                            executed: true,
                            explicit_changed: Some(false),
                            ..ActionOutcome::default()
                        };
                    }
                }
            }

            let mut pause = Duration::from_secs(interval as u64);
            let remaining = deadline.saturating_duration_since(Instant::now());
            if pause > remaining {
                pause = remaining;
            }
            if !pause.is_zero() {
                tokio::time::sleep(pause).await;
            }
            if let Err(error) = self.check_cancelled() {
                return ActionOutcome {
                    executed: true,
                    failure: Some(StepFailure::new(error.to_string())),
                    ..ActionOutcome::default()
                };
            }
        }

        let detail =
            wait_timeout_detail(last_rc, last_error.as_deref(), &last_stderr, &last_stdout);
        ActionOutcome {
            executed: true,
            explicit_changed: Some(false),
            failure: Some(StepFailure::new(format!(
                "wait_for timed out after {timeout}s: {waiting_for}{detail}"
            ))),
            ..ActionOutcome::default()
        }
    }

    async fn execute_kill_process(
        &mut self,
        step: &Step,
        spec: &crate::model::KillProcessSpec,
        become_on: bool,
    ) -> ActionOutcome {
        let pattern = match self.render(&spec.pattern) {
            Ok(pattern) => pattern,
            Err(error) => {
                return ActionOutcome::failure(format!(
                    "kill_process pattern 渲染失败 {:?}: {error}",
                    spec.pattern
                ));
            }
        };
        if pattern.trim().is_empty() {
            return ActionOutcome::failure(format!(
                "kill_process pattern {:?} 渲染后为空（会匹配所有进程）",
                spec.pattern
            ));
        }
        let signal = spec.normalized_signal();
        if self.dry_run {
            self.logger.info(format!(
                "[DRY RUN] Would kill processes matching {pattern:?} with SIG{signal}"
            ));
            return ActionOutcome {
                executed: true,
                explicit_changed: Some(true),
                ..ActionOutcome::default()
            };
        }

        let command = become_wrap(
            &build_kill_process_command(&pattern, &signal),
            become_on,
            &self.user,
            &self.password,
        );
        self.logger.info(format!(
            "Killing processes matching {pattern:?} with SIG{signal}"
        ));
        let timeout = if step.timeout > 0 {
            Some(Duration::from_secs(step.timeout as u64))
        } else {
            None
        };
        let host = match self.host() {
            Ok(host) => host,
            Err(error) => return ActionOutcome::failure(error.to_string()),
        };
        let output = host.run(&command, timeout).await;
        if !output.success() {
            return ActionOutcome {
                stdout: output.stdout.clone(),
                executed: true,
                explicit_changed: Some(!output.stdout.trim().is_empty()),
                failure: Some(StepFailure::new(format!(
                    "kill_process {pattern:?} 失败: {}{}",
                    output.error_text().unwrap_or_default(),
                    if output.stderr.trim().is_empty() {
                        String::new()
                    } else {
                        format!(" (stderr: {})", output.stderr.trim())
                    }
                ))),
                exit_code: Some(output.exit_code()),
            };
        }
        let pids: Vec<&str> = output.stdout.split_whitespace().collect();
        if pids.is_empty() {
            self.logger.info(format!(
                "kill_process: 没有需要处理的进程（未匹配，或匹配到的进程已经退出；`{pattern}`）"
            ));
        } else {
            self.logger.info(format!(
                "kill_process: 已向 PID {} 发送 SIG{signal}",
                pids.join(", ")
            ));
        }
        ActionOutcome {
            stdout: output.stdout.clone(),
            executed: true,
            explicit_changed: Some(!output.stdout.trim().is_empty()),
            failure: None,
            exit_code: None,
        }
    }

    async fn execute_upload(
        &mut self,
        step: &Step,
        transfer: &crate::model::FileTransfer,
        become_on: bool,
    ) -> ActionOutcome {
        let upload_src = match self.render(&transfer.src) {
            Ok(value) => value,
            Err(error) => return ActionOutcome::failure(error),
        };
        let remote_dst = match self.render(&transfer.dst) {
            Ok(value) => value,
            Err(error) => return ActionOutcome::failure(error),
        };
        let src = resolve_local_path(&upload_src, &step.cwd, self.upload_path.as_deref());
        if self.dry_run {
            self.logger.info(format!(
                "[DRY RUN] Would upload: {} -> {remote_dst}",
                src.display()
            ));
            return ActionOutcome {
                executed: true,
                ..ActionOutcome::default()
            };
        }
        let metadata = match std::fs::metadata(&src) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return ActionOutcome::failure(format!(
                    "upload failed: local source does not exist: {}",
                    src.display()
                ));
            }
            Err(error) => {
                return ActionOutcome::failure(format!(
                    "upload failed: cannot access local file {}: {error}",
                    src.display()
                ));
            }
        };

        let need_become = become_on && self.user != "root";
        let mut target = remote_dst.clone();
        if need_become {
            let basename = Path::new(&remote_dst)
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("upload");
            target = format!("/tmp/sshtool_upload_{basename}");
            self.logger
                .info(format!("[become] Uploading to temp path: {target}"));
        }

        let host = match self.host() {
            Ok(host) => host,
            Err(error) => return ActionOutcome::failure(error.to_string()),
        };
        let upload_result = if metadata.is_dir() {
            host.upload_dir(&src, &target).await
        } else {
            host.upload_file(&src, &target).await
        };
        if let Err(error) = upload_result {
            return ActionOutcome::failure(format!(
                "upload failed: {} -> {target}: {error}",
                src.display()
            ));
        }

        if need_become {
            let move_command = build_upload_move_command(&target, &remote_dst);
            let output = host
                .run(&sudo_wrap(&self.password, &move_command), None)
                .await;
            if !output.success() {
                return ActionOutcome::failure(format!(
                    "upload become failed: {}\n提示: 已先执行 mkdir -p {}；如果这里仍失败，通常是目标路径无权限、或 dst 指向了一个已存在的目录",
                    output.error_text().unwrap_or_default(),
                    Path::new(&remote_dst)
                        .parent()
                        .map(|path| path.display().to_string())
                        .unwrap_or_default()
                ));
            }
            self.logger
                .info(format!("[become] Moved to final destination: {remote_dst}"));
        }
        ActionOutcome {
            executed: true,
            ..ActionOutcome::default()
        }
    }

    async fn execute_download(
        &mut self,
        step: &Step,
        transfer: &crate::model::FileTransfer,
        become_on: bool,
    ) -> ActionOutcome {
        let remote_src = match self.render(&transfer.src) {
            Ok(value) => value,
            Err(error) => return ActionOutcome::failure(error),
        };
        let download_dst = match self.render(&transfer.dst) {
            Ok(value) => value,
            Err(error) => return ActionOutcome::failure(error),
        };
        let dst = resolve_local_path(&download_dst, &step.cwd, self.download_path.as_deref());
        if self.dry_run {
            self.logger.info(format!(
                "[DRY RUN] Would download: {remote_src} -> {}",
                dst.display()
            ));
            return ActionOutcome {
                executed: true,
                ..ActionOutcome::default()
            };
        }

        let need_become = become_on && self.user != "root";
        let mut source = remote_src.clone();
        let host = match self.host() {
            Ok(host) => host,
            Err(error) => return ActionOutcome::failure(error.to_string()),
        };

        if need_become {
            let basename = Path::new(&remote_src)
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("download");
            source = format!("/tmp/sshtool_dl_{basename}");
            self.logger
                .info(format!("[become] Copying to temp path: {source}"));
            let command = format!(
                "cp -r {} {} && chmod -R a+r {}",
                escape_shell_arg(&remote_src),
                escape_shell_arg(&source),
                escape_shell_arg(&source)
            );
            let output = host.run(&sudo_wrap(&self.password, &command), None).await;
            if !output.success() {
                return ActionOutcome::failure(format!(
                    "download become failed: cannot copy source to temp: {}",
                    output.error_text().unwrap_or_default()
                ));
            }
        }

        let is_dir = match host.is_dir(&source).await {
            Ok(value) => value,
            Err(error) => return ActionOutcome::failure(error.to_string()),
        };
        let result = if is_dir {
            host.download_dir(&source, &dst).await
        } else {
            host.download_file(&source, &dst).await
        };
        if let Err(error) = result {
            return ActionOutcome::failure(format!(
                "download {} failed: {remote_src} -> {}: {error}",
                if is_dir { "dir" } else { "" },
                dst.display()
            ));
        }
        if need_become {
            let command = format!("rm -rf {}", escape_shell_arg(&source));
            let _ = host.run(&sudo_wrap(&self.password, &command), None).await;
        }
        ActionOutcome {
            executed: true,
            ..ActionOutcome::default()
        }
    }

    async fn execute_template(
        &mut self,
        step: &Step,
        template: &TemplateSpec,
        become_on: bool,
    ) -> ActionOutcome {
        let mut src_desc = "<inline content>".to_owned();
        let template_content = if !template.src.is_empty() {
            let src_path = match self.render(&template.src) {
                Ok(value) => value,
                Err(error) => return ActionOutcome::failure(error),
            };
            src_desc = src_path.clone();
            let resolved = resolve_local_path(&src_path, &step.cwd, self.upload_path.as_deref());
            match std::fs::read_to_string(&resolved) {
                Ok(content) => content,
                Err(error) => {
                    return ActionOutcome::failure(format!(
                        "template 读取本地文件 {} 失败: {error}",
                        resolved.display()
                    ));
                }
            }
        } else {
            template.content.clone()
        };

        let rendered = match self.render(&template_content) {
            Ok(rendered) => rendered,
            Err(error) => {
                return ActionOutcome::failure(format!("template 渲染失败: {error}"));
            }
        };
        let dst_path = match self.render(&template.dst) {
            Ok(value) => value,
            Err(error) => return ActionOutcome::failure(error),
        };

        if self.dry_run {
            self.logger.info(format!(
                "[DRY RUN] 已渲染 {src_desc}（{} bytes）",
                rendered.len()
            ));
            self.logger.info(format!(
                "[DRY RUN] 无法离线读取远端 {dst_path} 内容，按「会变更」处理"
            ));
            self.logger.info(format!(
                "[DRY RUN] Would template: {src_desc} -> {dst_path} (mode={}, owner={}, group={}, backup={}, validate={})",
                if template.mode.is_empty() { "(保持远端默认)" } else { &template.mode },
                if template.owner.is_empty() { "(不变)" } else { &template.owner },
                if template.group.is_empty() { "(不变)" } else { &template.group },
                template.backup,
                if template.validate.is_empty() { "(无)" } else { &template.validate }
            ));
            if self.diff {
                self.logger
                    .info(format!("[DRY RUN] --- {dst_path}  (远端，离线不可读)"));
                self.logger
                    .info(format!("[DRY RUN] +++ {dst_path}  (渲染结果)"));
                for line in rendered.lines() {
                    self.logger.info(format!("[DRY RUN] +  {line}"));
                }
            }
            return ActionOutcome {
                executed: true,
                explicit_changed: Some(true),
                ..ActionOutcome::default()
            };
        }

        let need_become = become_on && self.user != "root";
        let remote_content = match self.read_remote_content(&dst_path, need_become).await {
            Ok(content) => content,
            Err(error) => {
                return ActionOutcome::failure(format!("template 读取远端文件失败: {error}"));
            }
        };
        if Sha256::digest(remote_content.as_bytes()) == Sha256::digest(rendered.as_bytes()) {
            self.logger
                .info(format!("template: {dst_path} 内容未变，跳过写入"));
            return ActionOutcome {
                executed: true,
                explicit_changed: Some(false),
                ..ActionOutcome::default()
            };
        }
        if self.diff {
            print_content_diff(
                self.logger,
                &dst_path,
                &remote_content,
                &rendered,
                "渲染结果",
            );
        }

        let (landed, failure) = self
            .write_remote_file(
                "template",
                &dst_path,
                &rendered,
                !remote_content.is_empty(),
                template.backup,
                &template.mode,
                &template.owner,
                &template.group,
                &template.validate,
                need_become,
            )
            .await;
        if let Some(failure) = failure {
            return ActionOutcome {
                executed: true,
                explicit_changed: Some(landed),
                failure: Some(failure),
                ..ActionOutcome::default()
            };
        }
        self.logger.info(format!(
            "template: {dst_path} 已更新（{} bytes）",
            rendered.len()
        ));
        ActionOutcome {
            executed: true,
            explicit_changed: Some(true),
            ..ActionOutcome::default()
        }
    }

    async fn execute_lineinfile(
        &mut self,
        _step: &Step,
        spec: &LineInFileSpec,
        become_on: bool,
    ) -> ActionOutcome {
        let path = match self.render_line_field("path", &spec.path) {
            Ok(value) => value,
            Err(error) => return ActionOutcome::failure(error),
        };
        if path.is_empty() {
            return ActionOutcome::failure("lineinfile path 渲染后为空");
        }
        let line = match self.render_line_field("line", &spec.line) {
            Ok(value) => value,
            Err(error) => return ActionOutcome::failure(error),
        };
        let regexp = match self.render_line_field("regexp", &spec.regexp) {
            Ok(value) => value,
            Err(error) => return ActionOutcome::failure(error),
        };
        let insert_after = match self.render_line_field("insertafter", &spec.insertafter) {
            Ok(value) => value,
            Err(error) => return ActionOutcome::failure(error),
        };
        let editor = match LineEditor::new(&line, &spec.state, &regexp, &insert_after) {
            Ok(editor) => editor,
            Err(error) => return ActionOutcome::failure(error.to_string()),
        };

        let need_become = become_on && self.user != "root";
        if self.dry_run {
            self.logger.info(format!(
                "[DRY RUN] Would lineinfile: {path} -> {}",
                editor.describe()
            ));
            if !editor.is_absent() {
                self.logger
                    .info(format!("[DRY RUN] 插入位置：{}", editor.insert_desc()));
            }
            if !spec.create {
                self.logger
                    .info("[DRY RUN] create 未开启，文件不存在时会失败");
            }
            self.logger.info(format!(
                "[DRY RUN] 无法离线读取远端 {path} 内容，按「会变更」处理"
            ));
            return ActionOutcome {
                executed: true,
                explicit_changed: Some(true),
                ..ActionOutcome::default()
            };
        }

        let exists = match self.remote_path_exists(&path, need_become).await {
            Ok(exists) => exists,
            Err(error) => {
                return ActionOutcome::failure(format!("lineinfile 检查 {path} 失败: {error}"));
            }
        };
        if !exists && !spec.create {
            return ActionOutcome::failure(format!(
                "lineinfile: 目标文件 {path} 不存在。确认路径无误后加 create: true 允许新建；不加的话，路径写错会被一个静默新建的文件掩盖"
            ));
        }
        let content = if exists {
            match self.read_remote_content(&path, need_become).await {
                Ok(content) => content,
                Err(error) => {
                    return ActionOutcome::failure(format!("lineinfile 读取 {path} 失败: {error}"));
                }
            }
        } else {
            self.logger
                .info(format!("lineinfile: {path} 不存在，按 create 新建"));
            String::new()
        };

        let result = editor.apply(&content);
        if !result.changed {
            self.logger
                .info(format!("lineinfile: {path} 已是目标状态，跳过写入"));
            return ActionOutcome {
                executed: true,
                explicit_changed: Some(false),
                ..ActionOutcome::default()
            };
        }
        if result.fell_back {
            self.logger.info(format!(
                "lineinfile: {path} 没有一行匹配 insertafter {insert_after:?}，已插入到文件末尾"
            ));
        }
        if self.diff {
            print_content_diff(self.logger, &path, &content, &result.content, "编辑结果");
        }
        let (landed, failure) = self
            .write_remote_file(
                "lineinfile",
                &path,
                &result.content,
                exists,
                spec.backup,
                &spec.mode,
                &spec.owner,
                &spec.group,
                "",
                need_become,
            )
            .await;
        if let Some(failure) = failure {
            return ActionOutcome {
                executed: true,
                explicit_changed: Some(landed),
                failure: Some(failure),
                ..ActionOutcome::default()
            };
        }
        self.logger.info(format!(
            "lineinfile: {path} 已更新（{}）",
            editor.describe()
        ));
        ActionOutcome {
            executed: true,
            explicit_changed: Some(true),
            ..ActionOutcome::default()
        }
    }

    async fn execute_set_fact(&mut self, facts: &BTreeMap<String, Value>) -> ActionOutcome {
        let base = self.vars.clone();
        let mut pending: BTreeMap<String, Value> = facts.clone();
        let mut created: BTreeMap<String, Value> = BTreeMap::new();

        loop {
            if pending.is_empty() {
                break;
            }
            let mut ready = Vec::new();
            for (key, value) in &pending {
                if waiting_on_siblings(value, &pending, &base, &self.left_delim, &self.right_delim)
                    .is_empty()
                {
                    ready.push(key.clone());
                }
            }
            if ready.is_empty() {
                return ActionOutcome::failure(format!(
                    "set_fact 存在循环引用，谁也无法先落位：{}。互相依赖的取值请拆成两个 set_fact 步骤",
                    describe_pending(&pending, &base, &self.left_delim, &self.right_delim)
                ));
            }
            ready.sort();
            let mut env = base.clone();
            env.extend(created.clone());
            for key in ready {
                let value = pending.get(&key).cloned().unwrap_or(Value::Null);
                let rendered = match render_fact_value(
                    &value,
                    &env,
                    self.strict_vars,
                    &self.left_delim,
                    &self.right_delim,
                ) {
                    Ok(rendered) => rendered,
                    Err(error) => {
                        return ActionOutcome::failure(format!(
                            "set_fact '{key}' 渲染失败: {error}"
                        ));
                    }
                };
                created.insert(key.clone(), rendered);
                pending.remove(&key);
            }
        }

        for (key, value) in &created {
            self.vars.insert(key.clone(), value.clone());
            self.logger
                .info(format!("set_fact: {key} = {}", value.to_go_string()));
        }
        ActionOutcome {
            executed: true,
            explicit_changed: Some(false),
            ..ActionOutcome::default()
        }
    }

    async fn execute_assert(&mut self, spec: &crate::model::AssertSpec) -> ActionOutcome {
        let verdict = self.eval_bool(&spec.that).await;
        match verdict {
            Ok(true) => {
                self.logger.info(format!("assert 通过: {}", spec.that));
                ActionOutcome {
                    executed: true,
                    explicit_changed: Some(false),
                    ..ActionOutcome::default()
                }
            }
            Ok(false) => {
                let detail = crate::expr::snapshot(&self.vars, &crate::expr::names(&spec.that));
                let detail = if detail.is_empty() {
                    String::new()
                } else {
                    format!(" ({detail})")
                };
                let message = if spec.fail_msg.is_empty() {
                    format!("assert 失败: {}{detail}", spec.that)
                } else {
                    format!("assert 失败: {}{detail} [{}]", spec.fail_msg, spec.that)
                };
                ActionOutcome {
                    executed: true,
                    explicit_changed: Some(false),
                    failure: Some(StepFailure::new(message)),
                    ..ActionOutcome::default()
                }
            }
            Err(error) => ActionOutcome {
                executed: true,
                explicit_changed: Some(false),
                failure: Some(StepFailure::new(format!(
                    "assert 求值失败 ({}): {error}",
                    spec.that
                ))),
                ..ActionOutcome::default()
            },
        }
    }

    async fn execute_join(&mut self, step: &Step, become_on: bool) -> ActionOutcome {
        if self.dry_run {
            self.logger.info(format!(
                "[DRY RUN] Would join {} async job(s): {}",
                self.async_jobs.len(),
                job_names(&self.async_jobs)
            ));
            self.async_jobs.clear();
            return ActionOutcome {
                executed: true,
                explicit_changed: Some(false),
                ..ActionOutcome::default()
            };
        }
        if self.async_jobs.is_empty() {
            self.logger.info("join: 没有待等待的 async 作业");
            return ActionOutcome {
                executed: true,
                explicit_changed: Some(false),
                ..ActionOutcome::default()
            };
        }
        let timeout = if step.timeout > 0 {
            step.timeout as u64
        } else {
            self.logger.info("join: 未设置 timeout，使用默认 3600s");
            3600
        };
        self.logger.info(format!(
            "Joining {} async job(s): {} (timeout={}s)",
            self.async_jobs.len(),
            job_names(&self.async_jobs),
            timeout
        ));
        let deadline = Instant::now() + Duration::from_secs(timeout);
        let jobs = std::mem::take(&mut self.async_jobs);
        let host = match self.host() {
            Ok(host) => host,
            Err(error) => return ActionOutcome::failure(error.to_string()),
        };
        let mut first_error: Option<JobWaitError> = None;
        let mut first_tail = String::new();
        let mut last_tail = String::new();
        let mut not_waited = 0usize;
        for job in &jobs {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                not_waited += 1;
                continue;
            }
            let timeout_secs = (remaining.as_secs() as i32).max(1);
            let result = wait_for_job(
                host,
                job,
                "absent",
                0,
                timeout_secs,
                2,
                become_on,
                &self.user,
                &self.password,
                self.logger,
            )
            .await;
            match result {
                Ok(tail) => last_tail = tail,
                Err(error) => {
                    self.logger
                        .error(format!("async job {:?} 失败: {}", job.name, error.message));
                    if first_error.is_none() {
                        first_tail = last_tail.clone();
                        first_error = Some(error);
                    }
                }
            }
        }
        if let Some(mut error) = first_error {
            if not_waited > 0 {
                error.message = format!(
                    "{}；另有 {} 个 async job 因 join 总超时未等待",
                    error.message, not_waited
                );
            }
            return ActionOutcome {
                stdout: first_tail,
                executed: true,
                explicit_changed: Some(false),
                failure: Some(StepFailure::from_job(error)),
                ..ActionOutcome::default()
            };
        }
        if not_waited > 0 {
            return ActionOutcome {
                stdout: last_tail,
                executed: true,
                explicit_changed: Some(false),
                failure: Some(StepFailure::new(format!(
                    "join 超时：还有 {not_waited} 个 async job 未等待"
                ))),
                ..ActionOutcome::default()
            };
        }
        ActionOutcome {
            stdout: last_tail,
            executed: true,
            explicit_changed: Some(false),
            ..ActionOutcome::default()
        }
    }

    async fn execute_flush_handlers(&mut self, become_on: bool) -> ActionOutcome {
        if self.dry_run {
            self.logger.info(format!(
                "[DRY RUN] Would flush {} handler(s): {:?}",
                self.handler_state.pending_list().len(),
                self.handler_state.pending_list()
            ));
            return ActionOutcome {
                executed: true,
                ..ActionOutcome::default()
            };
        }
        match self.flush_handlers(become_on).await {
            Ok(count) => {
                self.logger
                    .info(format!("flush_handlers: {count} handler(s) 已执行"));
                ActionOutcome {
                    executed: true,
                    ..ActionOutcome::default()
                }
            }
            Err(error) => ActionOutcome {
                executed: true,
                failure: Some(StepFailure::new(error.to_string())),
                ..ActionOutcome::default()
            },
        }
    }

    /// Execute a step inside a handler (no task counters), including nested
    /// step-level `if`/`else` blocks.
    pub(crate) async fn execute_inline_step(
        &mut self,
        step: &Step,
        become_on: bool,
    ) -> ActionOutcome {
        if !step.r#if.is_empty() {
            let condition = step.r#if.clone();
            let matched = match self.eval_bool(&condition).await {
                Ok(value) => value,
                Err(error) => {
                    return ActionOutcome::failure(format!(
                        "if 条件 '{condition}' 求值失败: {error}"
                    ));
                }
            };
            let branch = if matched { &step.then } else { &step.r#else };
            self.logger.info(format!(
                "if '{condition}' -> {}",
                if matched { "then" } else { "else" }
            ));
            let mut last = ActionOutcome {
                executed: true,
                ..ActionOutcome::default()
            };
            for nested in branch {
                let label = crate::executor::engine::step_label(nested);
                self.logger.info(format!("  ▶ Step: {label}"));
                let nested_become = nested.r#become || become_on;
                let outcome = Box::pin(self.execute_inline_step(nested, nested_become)).await;
                if let Some(failure) = &outcome.failure {
                    return ActionOutcome {
                        failure: Some(failure.clone()),
                        ..outcome
                    };
                }
                if !nested.register.is_empty() {
                    self.vars.insert(
                        nested.register.clone(),
                        Value::String(outcome.stdout.trim().to_owned()),
                    );
                }
                last = outcome;
            }
            return last;
        }
        self.execute_action(step, become_on).await
    }

    pub(crate) async fn flush_handlers(&mut self, become_on: bool) -> Result<usize> {
        let pending = self.handler_state.pending_list();
        if pending.is_empty() {
            return Ok(0);
        }
        let mut executed = Vec::new();
        for name in pending {
            let index = match self.handler_state.name_index.get(&name) {
                Some(index) => *index,
                None => continue,
            };
            let handler = self.handlers[index].clone();
            self.logger.info(format!("▶ Handler: {name}"));
            if !handler.run.is_empty() {
                if let Err(failure) = self
                    .execute_run_text(&handler.run, handler.raw, become_on, 0)
                    .await
                {
                    return Err(EngineError::new(format!(
                        "handler '{name}' 执行失败: {}（已执行: {executed:?}）",
                        failure.message
                    )));
                }
            } else {
                for (step_index, handler_step) in handler.steps.iter().enumerate() {
                    let label = crate::executor::engine::step_label(handler_step);
                    self.logger
                        .info(format!("  ▶ Handler step {}: {label}", step_index + 1));
                    let step_become = handler_step.r#become || become_on;
                    let outcome =
                        Box::pin(self.execute_inline_step(handler_step, step_become)).await;
                    if let Some(failure) = outcome.failure {
                        return Err(EngineError::new(format!(
                            "handler '{name}' steps[{}] 失败: {}（已执行: {executed:?}）",
                            step_index, failure.message
                        )));
                    }
                    if !handler_step.register.is_empty() {
                        self.vars.insert(
                            handler_step.register.clone(),
                            Value::String(outcome.stdout.trim().to_owned()),
                        );
                    }
                }
            }
            self.handler_state.completed.insert(name.clone());
            self.handler_state.pending.remove(&name);
            executed.push(name);
        }
        Ok(executed.len())
    }

    fn render_line_field(&self, name: &str, raw: &str) -> std::result::Result<String, String> {
        if raw.is_empty() {
            return Ok(String::new());
        }
        let rendered = self.render(raw)?;
        if rendered != raw {
            self.logger.info(format!(
                "lineinfile: {name} 渲染为 {rendered:?}（原值 {raw:?}）"
            ));
        }
        Ok(rendered)
    }

    pub(crate) async fn read_remote_content(
        &self,
        path: &str,
        need_become: bool,
    ) -> Result<String> {
        if !need_become {
            let host = self.host()?;
            let bytes = host.read_file(path, 64 * 1024 * 1024).await?;
            return Ok(String::from_utf8_lossy(&bytes).into_owned());
        }
        let host = self.host()?;
        let command = sudo_wrap(&self.password, &format!("cat {}", escape_shell_arg(path)));
        let output = host.run(&command, None).await;
        if output.success() {
            return Ok(output.stdout);
        }
        let lower = output.stderr.to_ascii_lowercase();
        if lower.contains("no such file") || lower.contains("不存在") {
            return Ok(String::new());
        }
        Err(EngineError::new(format!(
            "sudo cat {path} 失败: {}{}",
            output.error_text().unwrap_or_default(),
            if output.stderr.trim().is_empty() {
                String::new()
            } else {
                format!(" (stderr: {})", output.stderr.trim())
            }
        )))
    }

    async fn remote_path_exists(&self, path: &str, need_become: bool) -> Result<bool> {
        let host = self.host()?;
        if !need_become {
            return host.file_exists(path).await;
        }
        let command = sudo_wrap(
            &self.password,
            &format!("test -e {} && echo yes || echo no", escape_shell_arg(path)),
        );
        let output = host.run(&command, None).await;
        if !output.success() {
            return Err(EngineError::new(format!(
                "sudo test -e {path} 失败: {}{}",
                output.error_text().unwrap_or_default(),
                if output.stderr.trim().is_empty() {
                    String::new()
                } else {
                    format!(" (stderr: {})", output.stderr.trim())
                }
            )));
        }
        Ok(output.stdout.trim() == "yes")
    }

    #[allow(clippy::too_many_arguments)]
    async fn write_remote_file(
        &self,
        label: &str,
        path: &str,
        content: &str,
        existed: bool,
        backup: bool,
        mode: &str,
        owner: &str,
        group: &str,
        validate: &str,
        need_become: bool,
    ) -> (bool, Option<StepFailure>) {
        let host = match self.host() {
            Ok(host) => host,
            Err(error) => return (false, Some(StepFailure::new(error.to_string()))),
        };
        if backup && existed {
            let backup_path = format!("{path}.{}.bak", util::timestamp_file());
            let result = if need_become {
                self.run_sudo(&format!(
                    "cp -p {} {}",
                    escape_shell_arg(path),
                    escape_shell_arg(&backup_path)
                ))
                .await
            } else {
                host.copy_file(path, &backup_path)
                    .await
                    .map_err(|error| StepFailure::new(error.to_string()))
            };
            if let Err(error) = result {
                return (
                    false,
                    Some(StepFailure::new(format!(
                        "{label} 备份失败: {}",
                        error.message
                    ))),
                );
            }
            self.logger
                .info(format!("{label}: 已备份原文件为 {backup_path}"));
        }

        let basename = Path::new(path)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("file");
        let short = &Uuid::new_v4().simple().to_string()[..8];
        let tmp_path = if need_become {
            format!("/tmp/sshtool_tmp_{basename}_{short}")
        } else {
            let dir = Path::new(path)
                .parent()
                .map(|parent| parent.to_string_lossy().to_string())
                .unwrap_or_else(|| ".".to_owned());
            format!("{dir}/.sshtool_tmp_{basename}_{short}")
        };
        if let Err(error) = host.write_file(&tmp_path, content.as_bytes()).await {
            return (
                false,
                Some(StepFailure::new(format!(
                    "{label} 写入临时文件失败: {error}"
                ))),
            );
        }

        if !validate.is_empty() {
            let validate_command = validate.replace("%s", &tmp_path);
            self.logger
                .info(format!("{label}: 执行校验: {validate_command}"));
            let output = if need_become {
                host.run(&sudo_wrap(&self.password, &validate_command), None)
                    .await
            } else {
                host.run(&validate_command, None).await
            };
            if !output.success() {
                if need_become {
                    let _ = host
                        .run(
                            &sudo_wrap(
                                &self.password,
                                &format!("rm -f {}", escape_shell_arg(&tmp_path)),
                            ),
                            None,
                        )
                        .await;
                } else {
                    let _ = host.remove_file(&tmp_path).await;
                }
                return (
                    false,
                    Some(StepFailure::new(format!(
                        "{label} 校验失败: {}\nstdout: {}\nstderr: {}",
                        output.error_text().unwrap_or_default(),
                        output.stdout,
                        output.stderr
                    ))),
                );
            }
        }

        if need_become {
            let mut commands = vec![format!(
                "mv -f {} {}",
                escape_shell_arg(&tmp_path),
                escape_shell_arg(path)
            )];
            if !mode.is_empty() {
                commands.push(format!("chmod {mode} {}", escape_shell_arg(path)));
            }
            if !owner.is_empty() || !group.is_empty() {
                let spec = if group.is_empty() {
                    owner.to_owned()
                } else {
                    format!("{owner}:{group}")
                };
                commands.push(format!("chown {spec} {}", escape_shell_arg(path)));
            }
            if let Err(failure) = self.run_sudo(&commands.join(" && ")).await {
                return (
                    false,
                    Some(StepFailure::new(format!(
                        "{label} 落位或设置权限失败: {}",
                        failure.message
                    ))),
                );
            }
            return (true, None);
        }

        if let Err(error) = host.rename(&tmp_path, path).await {
            return (
                false,
                Some(StepFailure::new(format!("{label} 原子落位失败: {error}"))),
            );
        }
        if !mode.is_empty()
            && let Err(error) = host.chmod(path, mode).await
        {
            return (
                false,
                Some(StepFailure::new(format!("{label} 设置权限失败: {error}"))),
            );
        }
        if (!owner.is_empty() || !group.is_empty())
            && let Err(error) = host.chown(path, owner, group).await
        {
            return (
                true,
                Some(StepFailure::new(format!(
                    "{label} 设置属主失败（内容已更新）: {error}"
                ))),
            );
        }
        (true, None)
    }

    async fn run_sudo(&self, command: &str) -> std::result::Result<(), StepFailure> {
        let host = self
            .host()
            .map_err(|error| StepFailure::new(error.to_string()))?;
        let output = host.run(&sudo_wrap(&self.password, command), None).await;
        if output.success() {
            Ok(())
        } else {
            Err(StepFailure::new(format!(
                "{}{}",
                output.error_text().unwrap_or_default(),
                if output.stderr.trim().is_empty() {
                    String::new()
                } else {
                    format!(" (stderr: {})", output.stderr.trim())
                }
            )))
        }
    }
}

fn resolve_local_path(path: &str, step_cwd: &str, base_path: Option<&Path>) -> PathBuf {
    let candidate = Path::new(path);
    if candidate.is_absolute() {
        return candidate.to_path_buf();
    }
    if !step_cwd.is_empty() {
        return Path::new(step_cwd).join(candidate);
    }
    if let Some(base) = base_path {
        return base.join(candidate);
    }
    candidate.to_path_buf()
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn wait_timeout_detail(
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
    let stdout = util::tail_text(last_stdout, 200);
    if !stdout.is_empty() {
        detail.push_str(&format!("，stdout: {}", one_line(&stdout)));
    }
    detail
}

fn print_content_diff(
    logger: &crate::executor::log::Logger,
    path: &str,
    old_content: &str,
    new_content: &str,
    new_label: &str,
) {
    let old_trimmed = old_content.trim_end_matches('\n');
    let new_trimmed = new_content.trim_end_matches('\n');
    let old_lines: Vec<String> = if old_content.is_empty() {
        Vec::new()
    } else {
        old_trimmed.split('\n').map(str::to_owned).collect()
    };
    let new_lines: Vec<String> = new_trimmed.split('\n').map(str::to_owned).collect();

    logger.info(format!("--- {path}  (远端)"));
    logger.info(format!("+++ {path}  ({new_label})"));
    for line in lcs_diff(&old_lines, &new_lines) {
        match line.kind {
            DiffKind::Same => logger.info(format!("   {}", line.text)),
            DiffKind::Remove => logger.info(format!("-  {}", line.text)),
            DiffKind::Add => logger.info(format!("+  {}", line.text)),
        }
    }
}

fn waiting_on_siblings(
    value: &Value,
    pending: &BTreeMap<String, Value>,
    vars: &BTreeMap<String, Value>,
    left: &str,
    right: &str,
) -> Vec<String> {
    let mut waiting = BTreeSet::new();
    walk_fact_strings(value, &mut |text| {
        for reference in crate::template::template_var_refs(text, left, right) {
            let head = reference
                .split('.')
                .next()
                .unwrap_or(reference.as_str())
                .to_owned();
            if !pending.contains_key(&head) {
                continue;
            }
            if vars.contains_key(&head) {
                continue;
            }
            waiting.insert(head);
        }
    });
    waiting.into_iter().collect()
}

fn describe_pending(
    pending: &BTreeMap<String, Value>,
    vars: &BTreeMap<String, Value>,
    left: &str,
    right: &str,
) -> String {
    pending
        .iter()
        .map(|(key, value)| {
            format!(
                "{key}（等待 {}）",
                waiting_on_siblings(value, pending, vars, left, right).join(", ")
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn render_fact_value(
    value: &Value,
    vars: &BTreeMap<String, Value>,
    strict: bool,
    left: &str,
    right: &str,
) -> std::result::Result<Value, String> {
    match value {
        Value::String(text) => crate::template::render_template(text, vars, strict, left, right)
            .map(Value::String)
            .map_err(|error| error.to_string()),
        Value::List(items) => items
            .iter()
            .map(|item| render_fact_value(item, vars, strict, left, right))
            .collect::<std::result::Result<Vec<_>, _>>()
            .map(Value::List),
        Value::Map(map) => {
            let mut rendered = BTreeMap::new();
            for (key, value) in map {
                rendered.insert(
                    key.clone(),
                    render_fact_value(value, vars, strict, left, right)?,
                );
            }
            Ok(Value::Map(rendered))
        }
        other => Ok(other.clone()),
    }
}

fn walk_fact_strings(value: &Value, visit: &mut impl FnMut(&str)) {
    match value {
        Value::String(text) => visit(text),
        Value::List(items) => {
            for item in items {
                walk_fact_strings(item, visit);
            }
        }
        Value::Map(map) => {
            for item in map.values() {
                walk_fact_strings(item, visit);
            }
        }
        _ => {}
    }
}

fn warn_background_kill(command: &str, logger: &crate::executor::log::Logger) {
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
