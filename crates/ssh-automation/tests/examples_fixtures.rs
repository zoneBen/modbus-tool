use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use async_trait::async_trait;
use ssh_automation::error::Result;
use ssh_automation::executor::{HostProvider, NoopObserver, RunOptions, RunRequest, Runner};
use ssh_automation::model::TaskFile;
use ssh_automation::transport::{ConnectOptions, HostAuth, HostKeyPolicy, RemoteHost, SshHost};

struct OfflineProvider;

#[async_trait]
impl HostProvider for OfflineProvider {
    async fn connect(
        &self,
        _host: &SshHost,
        _options: &ConnectOptions,
    ) -> Result<Arc<dyn RemoteHost>> {
        panic!("dry-run examples must stay offline");
    }
}

fn example_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("sshtool-examples")
}

#[tokio::test(flavor = "multi_thread")]
async fn all_sshtool_examples_validate_and_dry_run() {
    let mut checked = 0;
    for entry in std::fs::read_dir(example_dir()).expect("fixture dir") {
        let path = entry.expect("entry").path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("yaml") {
            continue;
        }
        let yaml = std::fs::read_to_string(&path).expect("read fixture");
        let task_file = TaskFile::load_from_str(&yaml)
            .unwrap_or_else(|error| panic!("{} failed to load: {error}", path.display()));
        let host = SshHost {
            ip: "10.0.0.1".to_owned(),
            port: 22,
            user: "root".to_owned(),
            code: "0001".to_owned(),
            auth: HostAuth::Password("secret".to_owned()),
        };
        let options = RunOptions {
            dry_run: true,
            verbose: false,
            auto_become: true,
            concurrency: 1,
            connect: ConnectOptions {
                timeout: Duration::from_secs(5),
                retries: 0,
                host_key_policy: HostKeyPolicy::AcceptAny,
            },
            job_dir: "/tmp".to_owned(),
            script_name: path.display().to_string(),
            ..RunOptions::default()
        };
        let runner = Runner::new(
            Arc::new(OfflineProvider),
            Arc::new(NoopObserver),
            Arc::new(AtomicBool::new(false)),
        );
        let summary = runner
            .run(RunRequest {
                task_file,
                hosts: vec![host],
                options,
            })
            .await
            .unwrap_or_else(|error| panic!("{} dry-run failed: {error}", path.display()));
        assert_eq!(summary.summary.failed, 0, "{}: {summary:?}", path.display());
        checked += 1;
    }
    assert!(
        checked >= 8,
        "expected sshtool example fixtures, got {checked}"
    );
}
