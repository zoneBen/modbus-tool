use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::{EngineError, Result};
use crate::validate::validate_task_file;
use crate::value::Value;

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct TaskFile {
    #[serde(default)]
    pub vars: BTreeMap<String, Value>,
    #[serde(default)]
    pub delims: String,
    #[serde(default)]
    pub handlers: Vec<Handler>,
    #[serde(default)]
    pub tasks: Vec<Task>,
    #[serde(skip)]
    pub source: Vec<u8>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Task {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub condition: String,
    #[serde(default)]
    pub then: Vec<Step>,
    #[serde(default)]
    pub r#else: Vec<Step>,
    #[serde(default)]
    pub run: String,
    #[serde(default)]
    pub steps: Vec<Step>,
    #[serde(rename = "become", default)]
    pub r#become: bool,
    #[serde(default)]
    pub raw: bool,
    #[serde(default)]
    pub on_failure: Vec<Step>,
    #[serde(default)]
    pub serial: i32,
    #[serde(default)]
    pub notify: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Handler {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub run: String,
    #[serde(default)]
    pub raw: bool,
    #[serde(default)]
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Step {
    #[serde(default)]
    pub name: String,
    /// Step-level nested conditional: `if: <expr>` with optional `then`/`else`
    /// step lists. This is a builder/engine extension beyond sshtool YAML.
    #[serde(rename = "if", default)]
    pub r#if: String,
    #[serde(default)]
    pub then: Vec<Step>,
    #[serde(rename = "else", default)]
    pub r#else: Vec<Step>,
    #[serde(default)]
    pub run: String,
    #[serde(default)]
    pub register: String,
    #[serde(default)]
    pub cwd: String,
    #[serde(rename = "become", default)]
    pub r#become: bool,
    #[serde(default)]
    pub background: bool,
    #[serde(default)]
    pub job: String,
    #[serde(rename = "async", default)]
    pub r#async: bool,
    #[serde(default)]
    pub join: bool,
    #[serde(default)]
    pub raw: bool,
    #[serde(default)]
    pub wait_for: Option<WaitForSpec>,
    #[serde(default)]
    pub kill_process: Option<KillProcessSpec>,
    #[serde(default)]
    pub upload: Option<FileTransfer>,
    #[serde(default)]
    pub download: Option<FileTransfer>,
    #[serde(default)]
    pub template: Option<TemplateSpec>,
    #[serde(default)]
    pub lineinfile: Option<LineInFileSpec>,
    #[serde(default)]
    pub set_fact: Option<BTreeMap<String, Value>>,
    #[serde(default)]
    pub assert: Option<AssertSpec>,
    #[serde(default)]
    pub creates: String,
    #[serde(default)]
    pub removes: String,
    #[serde(default)]
    pub ignore_errors: bool,
    #[serde(default)]
    pub retries: i32,
    #[serde(default)]
    pub retry_delay: i32,
    #[serde(default)]
    pub timeout: i32,
    #[serde(default)]
    pub until: String,
    #[serde(default)]
    pub changed_when: String,
    #[serde(default)]
    pub failed_when: String,
    #[serde(rename = "loop", default)]
    pub r#loop: Option<Value>,
    #[serde(default)]
    pub loop_var: String,
    #[serde(default)]
    pub notify: Vec<String>,
    #[serde(default)]
    pub flush_handlers: bool,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct AssertSpec {
    #[serde(default)]
    pub that: String,
    #[serde(default)]
    pub fail_msg: String,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct TemplateSpec {
    #[serde(default)]
    pub src: String,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub dst: String,
    #[serde(default)]
    pub owner: String,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub backup: bool,
    #[serde(default)]
    pub validate: String,
}

pub const WAIT_STATE_PRESENT: &str = "present";
pub const WAIT_STATE_ABSENT: &str = "absent";

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct WaitForSpec {
    #[serde(default)]
    pub file: String,
    #[serde(default)]
    pub process: String,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub job: String,
    #[serde(default)]
    pub expect_rc: Option<i32>,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub contains: String,
    #[serde(default)]
    pub contains_any: Vec<String>,
    #[serde(default)]
    pub regex: Option<String>,
    #[serde(default)]
    pub timeout: i32,
    #[serde(default)]
    pub interval: i32,
}

impl WaitForSpec {
    pub fn needles(&self) -> Vec<String> {
        if !self.contains_any.is_empty() {
            self.contains_any.clone()
        } else if !self.contains.is_empty() {
            vec![self.contains.clone()]
        } else {
            Vec::new()
        }
    }

    pub fn is_process(&self) -> bool {
        !self.process.is_empty()
    }

    pub fn is_command(&self) -> bool {
        !self.command.is_empty()
    }

    pub fn is_job(&self) -> bool {
        !self.job.is_empty()
    }

    pub fn job_waits_for_finish(&self) -> bool {
        self.state.is_empty() || self.state == WAIT_STATE_ABSENT
    }

    pub fn expected_exit_code(&self) -> i32 {
        self.expect_rc.unwrap_or(0)
    }

    pub fn normalized_state(&self) -> &str {
        if self.state.is_empty() {
            WAIT_STATE_PRESENT
        } else {
            self.state.as_str()
        }
    }

    pub fn waits_for_exit(&self) -> bool {
        self.state == WAIT_STATE_ABSENT
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct KillProcessSpec {
    #[serde(default)]
    pub pattern: String,
    #[serde(default)]
    pub signal: String,
}

impl KillProcessSpec {
    pub fn normalized_signal(&self) -> String {
        let sig = self.signal.trim().to_ascii_uppercase();
        sig.strip_prefix("SIG").unwrap_or(&sig).to_owned()
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct LineInFileSpec {
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub line: String,
    #[serde(default)]
    pub regexp: String,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub insertafter: String,
    #[serde(default)]
    pub create: bool,
    #[serde(default)]
    pub backup: bool,
    #[serde(default)]
    pub owner: String,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub mode: String,
}

impl LineInFileSpec {
    pub fn normalized_state(&self) -> &str {
        if self.state.is_empty() {
            "present"
        } else {
            self.state.as_str()
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct FileTransfer {
    #[serde(default)]
    pub src: String,
    #[serde(default)]
    pub dst: String,
}

/// Parsed `package.json` of an assistant task package.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct PackageJson {
    #[serde(default)]
    pub info: TaskInfo,
    #[serde(default)]
    pub commands: Vec<CommandDef>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct TaskInfo {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub task_code: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub download_url: String,
    #[serde(default)]
    pub task_type: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct CommandDef {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub task_file: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub params: Vec<ParamDef>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct ParamDef {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub code: String,
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(rename = "enum", default, skip_serializing_if = "Option::is_none")]
    pub enum_values: Option<String>,
    #[serde(default)]
    pub default: Value,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<i64>,
}

impl TaskFile {
    pub fn load_from_bytes(data: &[u8]) -> Result<Self> {
        let raw: serde_yaml::Value = serde_yaml::from_slice(data)
            .map_err(|error| EngineError::new(format!("解析 YAML 失败: {error}")))?;
        let mut task_file: TaskFile = serde_yaml::from_value(raw.clone())
            .map_err(|error| EngineError::new(format!("解析任务配置失败: {error}")))?;
        task_file.source = data.to_vec();
        validate_task_file(&raw, &task_file)?;
        Ok(task_file)
    }

    pub fn load_from_str(text: &str) -> Result<Self> {
        Self::load_from_bytes(text.as_bytes())
    }
}

/// Parse delimiters exactly like sshtool's `util.ParseDelims`.
pub fn parse_delims(value: &str) -> Result<(&'static str, &'static str)> {
    match value {
        "" | "dollar" | "${ }" => Ok(("${", "}")),
        "go" | "{{ }}" => Ok(("{{", "}}")),
        other => Err(EngineError::new(format!(
            "未知的分隔符取值 {other:?}（可选：dollar 即 \"${{ }}\"，go 即 \"{{{{ }}}}\"）"
        ))),
    }
}

pub const WAIT_STATE_PRESENT_STR: &str = WAIT_STATE_PRESENT;
