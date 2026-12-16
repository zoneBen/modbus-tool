use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use ssh_automation::error::Result;
use ssh_automation::executor::{HostProvider, NoopObserver, RunOptions, RunRequest, Runner};
use ssh_automation::model::TaskFile;
use ssh_automation::report::RunSummary;
use ssh_automation::transport::{
    CommandOutput, CommandStatus, ConnectOptions, HostAuth, HostKeyPolicy, RemoteHost, SshHost,
};

type RunHandler = Arc<dyn Fn(&str) -> CommandOutput + Send + Sync>;

#[derive(Default)]
struct FakeState {
    files: BTreeMap<String, String>,
    commands: Vec<String>,
    chmods: Vec<String>,
    handler: Option<RunHandler>,
}

#[derive(Clone)]
struct FakeHost {
    host: SshHost,
    state: Arc<Mutex<FakeState>>,
}

fn ok(stdout: &str) -> CommandOutput {
    CommandOutput {
        stdout: stdout.to_owned(),
        stderr: String::new(),
        status: CommandStatus::Exited(0),
    }
}

fn exit(code: i32, stdout: &str, stderr: &str) -> CommandOutput {
    CommandOutput {
        stdout: stdout.to_owned(),
        stderr: stderr.to_owned(),
        status: CommandStatus::Exited(code),
    }
}

#[async_trait]
impl RemoteHost for FakeHost {
    fn host(&self) -> &SshHost {
        &self.host
    }

    async fn run(&self, command: &str, _timeout: Option<Duration>) -> CommandOutput {
        let handler = {
            let mut state = self.state.lock().unwrap();
            state.commands.push(command.to_owned());
            state.handler.clone()
        };
        match handler {
            Some(handler) => handler(command),
            None => ok(""),
        }
    }

    async fn upload_file(&self, _local: &Path, _remote: &str) -> Result<()> {
        Ok(())
    }

    async fn upload_dir(&self, _local: &Path, _remote: &str) -> Result<()> {
        Ok(())
    }

    async fn download_file(&self, _remote: &str, _local: &Path) -> Result<()> {
        Ok(())
    }

    async fn download_dir(&self, _remote: &str, _local: &Path) -> Result<()> {
        Ok(())
    }

    async fn read_file(&self, remote: &str, _max: usize) -> Result<Vec<u8>> {
        let state = self.state.lock().unwrap();
        Ok(state
            .files
            .get(remote)
            .map(|value| value.as_bytes().to_vec())
            .unwrap_or_default())
    }

    async fn read_file_tail(&self, remote: &str, max: usize) -> Result<String> {
        let content = self.read_file(remote, max).await?;
        let text = String::from_utf8_lossy(&content).into_owned();
        if text.len() <= max {
            Ok(text)
        } else {
            Ok(text[text.len() - max..].to_owned())
        }
    }

    async fn write_file(&self, remote: &str, content: &[u8]) -> Result<()> {
        let mut state = self.state.lock().unwrap();
        state.files.insert(
            remote.to_owned(),
            String::from_utf8_lossy(content).into_owned(),
        );
        Ok(())
    }

    async fn file_exists(&self, remote: &str) -> Result<bool> {
        let state = self.state.lock().unwrap();
        Ok(state.files.contains_key(remote)
            || state
                .files
                .keys()
                .any(|key| key.starts_with(&format!("{remote}/"))))
    }

    async fn is_dir(&self, remote: &str) -> Result<bool> {
        let state = self.state.lock().unwrap();
        Ok(state
            .files
            .keys()
            .any(|key| key.starts_with(&format!("{remote}/"))))
    }

    async fn mkdir_all(&self, _remote: &str) -> Result<()> {
        Ok(())
    }

    async fn rename(&self, from: &str, to: &str) -> Result<()> {
        let mut state = self.state.lock().unwrap();
        if let Some(value) = state.files.remove(from) {
            state.files.insert(to.to_owned(), value);
        }
        Ok(())
    }

    async fn remove_file(&self, remote: &str) -> Result<()> {
        let mut state = self.state.lock().unwrap();
        state.files.remove(remote);
        Ok(())
    }

    async fn copy_file(&self, from: &str, to: &str) -> Result<()> {
        let mut state = self.state.lock().unwrap();
        if let Some(value) = state.files.get(from).cloned() {
            state.files.insert(to.to_owned(), value);
        }
        Ok(())
    }

    async fn chmod(&self, remote: &str, mode: &str) -> Result<()> {
        let mut state = self.state.lock().unwrap();
        state.chmods.push(format!("{remote}:{mode}"));
        Ok(())
    }

    async fn chown(&self, _remote: &str, _owner: &str, _group: &str) -> Result<()> {
        Ok(())
    }

    async fn close(&self) {}
}

struct FakeProvider {
    state: Arc<Mutex<FakeState>>,
    connect_attempts: Arc<AtomicBool>,
}

impl FakeProvider {
    fn new(state: Arc<Mutex<FakeState>>) -> Self {
        Self {
            state,
            connect_attempts: Arc::new(AtomicBool::new(false)),
        }
    }
}

#[async_trait]
impl HostProvider for FakeProvider {
    async fn connect(
        &self,
        host: &SshHost,
        _options: &ConnectOptions,
    ) -> Result<Arc<dyn RemoteHost>> {
        self.connect_attempts.store(true, Ordering::SeqCst);
        Ok(Arc::new(FakeHost {
            host: host.clone(),
            state: self.state.clone(),
        }))
    }
}

struct FailingProvider;

#[async_trait]
impl HostProvider for FailingProvider {
    async fn connect(
        &self,
        _host: &SshHost,
        _options: &ConnectOptions,
    ) -> Result<Arc<dyn RemoteHost>> {
        panic!("dry-run must not connect to any host");
    }
}

fn test_host() -> SshHost {
    SshHost {
        ip: "10.0.0.1".to_owned(),
        port: 22,
        user: "root".to_owned(),
        code: "0001".to_owned(),
        auth: HostAuth::Password("secret".to_owned()),
    }
}

fn base_options(dry_run: bool) -> RunOptions {
    RunOptions {
        dry_run,
        auto_become: false,
        strict_vars: false,
        concurrency: 1,
        connect: ConnectOptions {
            timeout: Duration::from_secs(5),
            retries: 0,
            host_key_policy: HostKeyPolicy::AcceptAny,
        },
        job_dir: "/tmp".to_owned(),
        script_name: "test.yaml".to_owned(),
        ..RunOptions::default()
    }
}

async fn run_with_provider(
    yaml: &str,
    state: Option<Arc<Mutex<FakeState>>>,
    options: RunOptions,
) -> RunSummary {
    let task_file = TaskFile::load_from_str(yaml).expect("task yaml should load");
    let provider: Arc<dyn HostProvider> = if options.dry_run {
        Arc::new(FailingProvider)
    } else {
        Arc::new(FakeProvider::new(state.unwrap_or_default()))
    };
    let runner = Runner::new(
        provider,
        Arc::new(NoopObserver),
        Arc::new(AtomicBool::new(false)),
    );
    runner
        .run(RunRequest {
            task_file,
            hosts: vec![test_host()],
            options,
        })
        .await
        .expect("run should produce a summary")
}

fn echo_handler() -> RunHandler {
    Arc::new(|command| {
        if let Some(rest) = command.strip_prefix("echo ") {
            ok(&format!("{rest}\n"))
        } else {
            ok("")
        }
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn condition_branch_uses_script_vars() {
    let state = Arc::new(Mutex::new(FakeState::default()));
    let summary = run_with_provider(
        r#"
vars:
  env: dev2
tasks:
  - name: branch
    condition: "env == 'dev2'"
    then:
      - run: "echo then-${.env}"
    else:
      - run: "echo else"
"#,
        Some(state.clone()),
        base_options(false),
    )
    .await;
    assert_eq!(summary.summary.ok, 1, "summary: {summary:?}");
    let commands = state.lock().unwrap().commands.clone();
    assert!(commands.iter().any(|command| command == "echo then-dev2"));
    assert!(!commands.iter().any(|command| command == "echo else"));
}

#[tokio::test(flavor = "multi_thread")]
async fn failed_when_sees_result_and_exit_code() {
    let state = Arc::new(Mutex::new(FakeState::default()));
    state.lock().unwrap().handler = Some(Arc::new(|command| {
        if command == "deploy" {
            exit(1, "already exists\n", "boom")
        } else if let Some(rest) = command.strip_prefix("echo ") {
            ok(&format!("{rest}\n"))
        } else {
            ok("")
        }
    }));
    let summary = run_with_provider(
        r#"
tasks:
  - name: tolerate
    steps:
      - run: deploy
        register: out
        failed_when: 'exit_code != 0 and !(result contains "already exists")'
      - run: "echo got-${one_line .out}"
"#,
        Some(state.clone()),
        base_options(false),
    )
    .await;
    assert_eq!(summary.summary.ok, 1, "summary: {summary:?}");
    let commands = state.lock().unwrap().commands.clone();
    assert!(
        commands
            .iter()
            .any(|command| command == "echo got-already exists"),
        "commands: {commands:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn failed_step_marks_host_failed_and_runs_on_failure() {
    let state = Arc::new(Mutex::new(FakeState::default()));
    state.lock().unwrap().handler = Some(Arc::new(|command| {
        if command == "boom" {
            exit(2, "", "bad")
        } else if let Some(rest) = command.strip_prefix("echo ") {
            ok(&format!("{rest}\n"))
        } else {
            ok("")
        }
    }));
    let summary = run_with_provider(
        r#"
tasks:
  - name: fail
    steps:
      - run: boom
    on_failure:
      - run: "echo cleanup"
  - name: never
    run: "echo should-not-run"
"#,
        Some(state.clone()),
        base_options(false),
    )
    .await;
    assert_eq!(summary.summary.failed, 1);
    let commands = state.lock().unwrap().commands.clone();
    assert!(commands.iter().any(|command| command == "echo cleanup"));
    assert!(
        !commands
            .iter()
            .any(|command| command == "echo should-not-run")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn changed_when_false_skips_notify_and_true_runs_handler_once() {
    let state = Arc::new(Mutex::new(FakeState::default()));
    state.lock().unwrap().handler = Some(Arc::new(|command| {
        if command == "touch" {
            ok("file updated\n")
        } else if let Some(rest) = command.strip_prefix("echo ") {
            ok(&format!("{rest}\n"))
        } else {
            ok("")
        }
    }));
    let summary = run_with_provider(
        r#"
handlers:
  - name: restart
    run: "echo restarting"
tasks:
  - name: svc
    steps:
      - run: touch
        changed_when: 'result contains "updated"'
        notify: [restart]
      - run: touch
        changed_when: 'result contains "never"'
        notify: [restart]
"#,
        Some(state.clone()),
        base_options(false),
    )
    .await;
    assert_eq!(summary.summary.ok, 1);
    let commands = state.lock().unwrap().commands.clone();
    assert_eq!(
        commands
            .iter()
            .filter(|command| *command == "echo restarting")
            .count(),
        1,
        "commands: {commands:?}"
    );
    let task = &summary.hosts[0].tasks[0];
    assert_eq!(task.ok, 2);
    assert_eq!(task.changed, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn set_fact_resolves_sibling_dependencies_and_asserts() {
    let summary = run_with_provider(
        r#"
tasks:
  - name: facts
    steps:
      - set_fact:
          base: /opt
          dir: "${.base}/app"
          port: 8080
      - assert:
          that: 'port == 8080 && dir == "/opt/app"'
"#,
        Some(Arc::new(Mutex::new(FakeState::default()))),
        base_options(false),
    )
    .await;
    assert_eq!(summary.summary.ok, 1, "summary: {summary:?}");
    let task = &summary.hosts[0].tasks[0];
    assert_eq!(task.ok, 2);
    assert_eq!(task.changed, 0);
    assert!(!task.steps.iter().any(|step| step.status == "failed"));
}

#[tokio::test(flavor = "multi_thread")]
async fn loop_register_and_template_shaping() {
    let state = Arc::new(Mutex::new(FakeState::default()));
    state.lock().unwrap().handler = Some(echo_handler());
    let summary = run_with_provider(
        r#"
tasks:
  - name: loop
    steps:
      - run: "echo ${.item}"
        loop: [a, b]
        register: out
      - run: "echo count-${len (lines .out)}"
"#,
        Some(state.clone()),
        base_options(false),
    )
    .await;
    assert_eq!(summary.summary.ok, 1, "summary: {summary:?}");
    let commands = state.lock().unwrap().commands.clone();
    assert!(
        commands.iter().any(|command| command == "echo count-2"),
        "commands: {commands:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn lineinfile_and_template_modify_remote_files() {
    let state = Arc::new(Mutex::new(FakeState::default()));
    state
        .lock()
        .unwrap()
        .files
        .insert("/etc/a.conf".to_owned(), "Port 22\nOther\n".to_owned());
    let summary = run_with_provider(
        r#"
tasks:
  - name: files
    steps:
      - lineinfile:
          path: /etc/a.conf
          line: "Port 2222"
          regexp: "^Port "
      - template:
          content: "host=${.ssh_ip}\n"
          dst: /etc/b.conf
          mode: "0644"
"#,
        Some(state.clone()),
        base_options(false),
    )
    .await;
    assert_eq!(summary.summary.ok, 1, "summary: {summary:?}");
    let snapshot = state.lock().unwrap();
    assert_eq!(
        snapshot.files.get("/etc/a.conf").map(String::as_str),
        Some("Port 2222\nOther\n")
    );
    assert_eq!(
        snapshot.files.get("/etc/b.conf").map(String::as_str),
        Some("host=10.0.0.1\n")
    );
    assert!(snapshot.chmods.contains(&"/etc/b.conf:0644".to_owned()));
    let task = &summary.hosts[0].tasks[0];
    assert_eq!(task.changed, 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn wait_for_command_polls_until_expected_exit_code() {
    let state = Arc::new(Mutex::new(FakeState::default()));
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let calls_for_handler = calls.clone();
    state.lock().unwrap().handler = Some(Arc::new(move |command| {
        if command == "check-service" {
            let call = calls_for_handler.fetch_add(1, Ordering::SeqCst);
            if call == 0 { exit(1, "", "") } else { ok("") }
        } else {
            ok("")
        }
    }));
    let summary = run_with_provider(
        r#"
tasks:
  - name: wait
    steps:
      - wait_for:
          command: check-service
          expect_rc: 0
          timeout: 5
          interval: 1
        changed_when: "false"
"#,
        Some(state.clone()),
        base_options(false),
    )
    .await;
    assert_eq!(summary.summary.ok, 1, "summary: {summary:?}");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn nested_if_steps_execute_recursively() {
    let state = Arc::new(Mutex::new(FakeState::default()));
    state.lock().unwrap().handler = Some(echo_handler());
    let summary = run_with_provider(
        r#"
vars:
  mode: prod
tasks:
  - name: nested-if
    steps:
      - if: "mode == 'prod'"
        then:
          - run: "echo prod-${.mode}"
          - if: "mode == 'staging'"
            then:
              - run: "echo wrong-branch"
            else:
              - run: "echo inner-else"
        else:
          - run: "echo not-prod"
"#,
        Some(state.clone()),
        base_options(false),
    )
    .await;
    assert_eq!(summary.summary.ok, 1, "summary: {summary:?}");
    let commands = state.lock().unwrap().commands.clone();
    assert!(commands.iter().any(|command| command == "echo prod-prod"));
    assert!(commands.iter().any(|command| command == "echo inner-else"));
    assert!(!commands.iter().any(|command| command == "echo not-prod"));
    assert!(
        !commands
            .iter()
            .any(|command| command == "echo wrong-branch")
    );
    let task = &summary.hosts[0].tasks[0];
    assert_eq!(task.ok, 2, "only concrete nested steps count: {task:?}");
    assert_eq!(task.changed, 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn nested_if_failure_propagates_to_task() {
    let state = Arc::new(Mutex::new(FakeState::default()));
    state.lock().unwrap().handler = Some(Arc::new(|command| {
        if command == "boom" {
            exit(3, "", "nested bad")
        } else {
            ok("")
        }
    }));
    let summary = run_with_provider(
        r#"
tasks:
  - name: nested-fail
    steps:
      - if: 'true'
        then:
          - run: boom
    on_failure:
      - run: "echo cleanup-nested"
"#,
        Some(state.clone()),
        base_options(false),
    )
    .await;
    assert_eq!(summary.summary.failed, 1);
    let commands = state.lock().unwrap().commands.clone();
    assert!(
        commands
            .iter()
            .any(|command| command == "echo cleanup-nested")
    );
    assert!(summary.hosts[0].error.as_deref().is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn handler_supports_nested_if_steps() {
    let state = Arc::new(Mutex::new(FakeState::default()));
    state.lock().unwrap().handler = Some(echo_handler());
    let summary = run_with_provider(
        r#"
vars:
  flag: "yes"
handlers:
  - name: restart
    steps:
      - if: "flag == 'yes'"
        then:
          - run: "echo handler-then"
        else:
          - run: "echo handler-else"
tasks:
  - name: trigger
    steps:
      - run: "echo changed"
        notify: [restart]
"#,
        Some(state.clone()),
        base_options(false),
    )
    .await;
    assert_eq!(summary.summary.ok, 1, "summary: {summary:?}");
    let commands = state.lock().unwrap().commands.clone();
    assert!(
        commands
            .iter()
            .any(|command| command == "echo handler-then")
    );
    assert!(
        !commands
            .iter()
            .any(|command| command == "echo handler-else")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn dry_run_is_offline_and_uses_type_preserving_overrides() {
    let mut options = base_options(true);
    options
        .overrides
        .insert("disk_percent".to_owned(), "92".to_owned());
    let summary = run_with_provider(
        r#"
tasks:
  - name: dry
    condition: "disk_percent > 90"
    then:
      - assert:
          that: "disk_percent > 90"
      - run: "echo never-executed"
      - wait_for:
          file: /tmp/never
          contains: done
          timeout: 1
"#,
        None,
        options,
    )
    .await;
    assert_eq!(summary.summary.ok, 1, "summary: {summary:?}");
    let task = &summary.hosts[0].tasks[0];
    assert_eq!(task.ok, 2, "assert + dry-run run; wait skipped");
    assert_eq!(task.skipped, 1);
    let step = task
        .steps
        .iter()
        .find(|step| step.label.contains("assert"))
        .unwrap();
    assert_eq!(step.status, "ok");
}
