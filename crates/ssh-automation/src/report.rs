//! Structured execution results (sshtool `--output json` semantics).

use serde::{Deserialize, Serialize};

pub const REPORT_SCHEMA: &str = "sshtool/v1";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunSummary {
    pub schema: String,
    pub summary: SummaryCounts,
    pub hosts: Vec<HostReport>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryCounts {
    pub hosts: usize,
    pub ok: usize,
    pub failed: usize,
    pub changed: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostReport {
    pub ip: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub code: String,
    pub status: String,
    pub changed: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub tasks: Vec<TaskReport>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskReport {
    pub name: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reason: String,
    pub ok: usize,
    pub changed: usize,
    pub skipped: usize,
    pub ignored: usize,
    pub failed: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<StepReport>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepReport {
    pub index: usize,
    pub label: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reason: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub stdout_tail: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default)]
    pub started_at_ms: i64,
    #[serde(default)]
    pub finished_at_ms: i64,
}

pub mod status {
    pub const OK: &str = "ok";
    pub const FAILED: &str = "failed";
    pub const SKIPPED: &str = "skipped";
    pub const IGNORED: &str = "ignored";
    pub const CHANGED: &str = "changed";
}

impl RunSummary {
    pub fn new() -> Self {
        Self {
            schema: REPORT_SCHEMA.to_owned(),
            ..Self::default()
        }
    }

    pub fn finish_counts(&mut self) {
        self.summary.hosts = self.hosts.len();
        self.summary.ok = self
            .hosts
            .iter()
            .filter(|host| host.status == status::OK)
            .count();
        self.summary.failed = self
            .hosts
            .iter()
            .filter(|host| host.status == status::FAILED)
            .count();
        self.summary.changed = self.hosts.iter().map(|host| host.changed).sum();
    }
}
