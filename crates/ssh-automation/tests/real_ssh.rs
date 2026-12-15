use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ssh_automation::executor::{
    HostProvider, LogLevel, RunObserver, RunOptions, RunRequest, Runner, RusshProvider,
};
use ssh_automation::model::TaskFile;
use ssh_automation::transport::{ConnectOptions, HostAuth, HostKeyPolicy, SshHost};

struct CaptureObserver {
    logs: Mutex<Vec<String>>,
}

impl RunObserver for CaptureObserver {
    fn log(&self, host: &str, level: LogLevel, text: &str) {
        self.logs
            .lock()
            .unwrap()
            .push(format!("{host} [{}] {text}", level.label()));
    }
}

/// Real-host smoke test. Set SSH_AUTOMATION_TEST_HOST / USER / PASSWORD to run.
#[tokio::test(flavor = "multi_thread")]
async fn real_ssh_remote_smoke() {
    let Ok(host_ip) = std::env::var("SSH_AUTOMATION_TEST_HOST") else {
        eprintln!("skipping real SSH smoke test (SSH_AUTOMATION_TEST_HOST not set)");
        return;
    };
    let user = std::env::var("SSH_AUTOMATION_TEST_USER").expect("SSH_AUTOMATION_TEST_USER");
    let password =
        std::env::var("SSH_AUTOMATION_TEST_PASSWORD").expect("SSH_AUTOMATION_TEST_PASSWORD");
    let port: u16 = std::env::var("SSH_AUTOMATION_TEST_PORT")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(22);

    let tag = uuid::Uuid::new_v4().simple().to_string();
    let short = &tag[..8];
    let temp = tempfile::tempdir().expect("tempdir");
    let local_upload = temp.path().join(format!("upload-{short}.txt"));
    let local_download = temp.path().join(format!("download-{short}.txt"));
    let remote_base = format!("/tmp/ssh-automation-test-{short}");
    let remote_upload = format!("{remote_base}-upload.txt");
    let remote_download = format!("{remote_base}-download.txt");
    let test_file = format!("{remote_base}.conf");
    std::fs::write(&local_upload, "uploaded content\n").expect("write local upload");

    let yaml = r#"
vars:
  greeting: hello
tasks:
  - name: smoke
    steps:
      - run: "echo ${.greeting}-${.ssh_user}"
        register: out
        changed_when: 'result contains "hello-"'
      - assert:
          that: 'out contains "hello-"'
      - template:
          content: "hello ${.ssh_user}\n"
          dst: "${.test_file}"
          mode: "0644"
      - lineinfile:
          path: "${.test_file}"
          line: "second line"
          create: true
      - wait_for:
          file: "${.test_file}"
          contains: "second line"
          timeout: 5
          interval: 1
      - upload:
          src: "${.local_upload}"
          dst: "${.remote_upload}"
      - download:
          src: "${.remote_upload}"
          dst: "${.local_download}"
      - run: "cp ${.remote_upload} ${.remote_download}"
        creates: "${.remote_download}"
      - run: "echo background-output; sleep 1; echo bg-done"
        background: true
        job: bgtest
      - wait_for:
          job: bgtest
          timeout: 10
          interval: 1
    on_failure:
      - run: "rm -f ${.test_file} ${.remote_upload} ${.remote_download}"
  - name: cleanup
    run: "rm -f ${.test_file} ${.remote_upload} ${.remote_download}"
"#;
    let task_file = TaskFile::load_from_str(yaml).expect("task yaml");
    let mut overrides = BTreeMap::new();
    overrides.insert("test_file".to_owned(), test_file.clone());
    overrides.insert(
        "local_upload".to_owned(),
        local_upload.to_string_lossy().to_string(),
    );
    overrides.insert(
        "local_download".to_owned(),
        local_download.to_string_lossy().to_string(),
    );
    overrides.insert("remote_upload".to_owned(), remote_upload.clone());
    overrides.insert("remote_download".to_owned(), remote_download.clone());

    let options = RunOptions {
        auto_become: false,
        concurrency: 1,
        connect: ConnectOptions {
            timeout: Duration::from_secs(10),
            retries: 1,
            host_key_policy: HostKeyPolicy::AcceptAny,
        },
        overrides,
        script_name: "real-smoke.yaml".to_owned(),
        ..RunOptions::default()
    };
    let observer = Arc::new(CaptureObserver {
        logs: Mutex::new(Vec::new()),
    });
    let provider: Arc<dyn HostProvider> = Arc::new(RusshProvider);
    let runner = Runner::new(provider, observer.clone(), Arc::new(AtomicBool::new(false)));
    let summary = runner
        .run(RunRequest {
            task_file,
            hosts: vec![SshHost {
                ip: host_ip,
                port,
                user,
                code: "test".to_owned(),
                auth: HostAuth::Password(password),
            }],
            options,
        })
        .await
        .expect("run summary");

    if summary.summary.failed > 0 {
        let logs = observer.logs.lock().unwrap().join("\n");
        panic!("real SSH smoke failed: {summary:?}\n--- logs ---\n{logs}");
    }
    assert_eq!(summary.summary.ok, 1, "summary: {summary:?}");
    let downloaded = std::fs::read_to_string(&local_download).expect("downloaded file");
    assert_eq!(downloaded, "uploaded content\n");
    let task = &summary.hosts[0].tasks[0];
    assert!(
        task.steps
            .iter()
            .any(|step| step.label.contains("wait_for"))
    );
}
