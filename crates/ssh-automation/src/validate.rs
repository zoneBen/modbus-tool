use std::collections::{BTreeMap, BTreeSet};

use regex::Regex;
use serde_yaml::Value as Yaml;

use crate::error::{EngineError, Result};
use crate::expr;
use crate::model::parse_delims;
use crate::model::{
    Handler, LineInFileSpec, Step, Task, TaskFile, TemplateSpec, WAIT_STATE_ABSENT,
    WAIT_STATE_PRESENT, WaitForSpec,
};

fn sorted_keys(keys: impl IntoIterator<Item = String>) -> String {
    let mut list: Vec<String> = keys.into_iter().collect();
    list.sort();
    list.join(", ")
}

fn yaml_key(yaml: &Yaml) -> Option<&str> {
    yaml.as_str()
}

fn yaml_get<'a>(yaml: &'a Yaml, key: &str) -> Option<&'a Yaml> {
    yaml.as_mapping()?.get(Yaml::String(key.to_owned()))
}

fn yaml_has_unknown_keys(
    yaml: &Yaml,
    known: &[&str],
    format_error: impl Fn(&str) -> String,
) -> Result<()> {
    let Some(mapping) = yaml.as_mapping() else {
        return Ok(());
    };
    for (key, _) in mapping {
        let Some(key) = yaml_key(key) else {
            continue;
        };
        if !known.contains(&key) {
            return Err(EngineError::new(format_error(key)));
        }
    }
    Ok(())
}

const TOP_LEVEL_KNOWN_KEYS: &[&str] = &["vars", "delims", "handlers", "tasks"];
const TASK_KNOWN_KEYS: &[&str] = &[
    "name",
    "tags",
    "condition",
    "then",
    "else",
    "run",
    "steps",
    "become",
    "raw",
    "on_failure",
    "serial",
    "notify",
];
const HANDLER_KNOWN_KEYS: &[&str] = &["name", "run", "raw", "steps"];
const STEP_KNOWN_KEYS: &[&str] = &[
    "name",
    "if",
    "then",
    "else",
    "run",
    "register",
    "cwd",
    "become",
    "background",
    "job",
    "async",
    "join",
    "raw",
    "wait_for",
    "kill_process",
    "upload",
    "download",
    "template",
    "lineinfile",
    "set_fact",
    "assert",
    "creates",
    "removes",
    "ignore_errors",
    "retries",
    "retry_delay",
    "timeout",
    "until",
    "changed_when",
    "failed_when",
    "loop",
    "loop_var",
    "notify",
    "flush_handlers",
];
const ASSERT_KNOWN_KEYS: &[&str] = &["that", "fail_msg"];
const FILE_TRANSFER_KNOWN_KEYS: &[&str] = &["src", "dst"];
const TEMPLATE_KNOWN_KEYS: &[&str] = &[
    "src", "content", "dst", "owner", "group", "mode", "backup", "validate",
];
const WAIT_FOR_KNOWN_KEYS: &[&str] = &[
    "file",
    "process",
    "command",
    "job",
    "expect_rc",
    "state",
    "contains",
    "contains_any",
    "regex",
    "timeout",
    "interval",
];
const KILL_PROCESS_KNOWN_KEYS: &[&str] = &["pattern", "signal"];
const LINE_IN_FILE_KNOWN_KEYS: &[&str] = &[
    "path",
    "line",
    "regexp",
    "state",
    "insertafter",
    "create",
    "backup",
    "owner",
    "group",
    "mode",
];

const VALID_SIGNALS: &[&str] = &[
    "HUP", "INT", "QUIT", "ILL", "TRAP", "ABRT", "BUS", "FPE", "KILL", "USR1", "SEGV", "USR2",
    "PIPE", "ALRM", "TERM", "CHLD", "CONT", "STOP", "TSTP", "TTIN", "TTOU", "URG", "XCPU", "XFSZ",
    "VTALRM", "PROF", "WINCH", "IO", "PWR", "SYS",
];

pub fn is_valid_ident(value: &str) -> bool {
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

pub fn is_builtin_var(name: &str) -> bool {
    if name.starts_with("disk_") || name.starts_with("mem_") {
        return true;
    }
    matches!(
        name,
        "ssh_ip"
            | "ssh_port"
            | "ssh_user"
            | "ssh_password"
            | "host_code"
            | "hostname"
            | "os_family"
            | "os_version"
            | "arch"
            | "kernel"
            | "uptime"
            | "timezone"
            | "cpu_usage"
            | "dry_run"
            | "verbose"
            | "script"
            | "result"
            | "exit_code"
    )
}

pub fn validate_task_file(root: &Yaml, tf: &TaskFile) -> Result<()> {
    validate_top_level_keys(root)?;
    validate_vars(&tf.vars)?;
    parse_delims(&tf.delims)
        .map_err(|error| EngineError::new(format!("顶层字段 'delims': {error}")))?;
    if tf.tasks.is_empty() {
        return Err(EngineError::new("task file contains no tasks"));
    }
    validate_handlers(&tf.handlers, root)?;
    for (index, task) in tf.tasks.iter().enumerate() {
        validate_task(task, index, root)?;
    }
    validate_notify_refs(tf)?;
    validate_job_refs(tf)?;
    Ok(())
}

fn validate_top_level_keys(root: &Yaml) -> Result<()> {
    yaml_has_unknown_keys(root, TOP_LEVEL_KNOWN_KEYS, |key| {
        format!(
            "顶层字段 '{}' 未知（typo? 合法字段: {}）",
            key,
            sorted_keys(TOP_LEVEL_KNOWN_KEYS.iter().map(|s| s.to_string()))
        )
    })
}

fn validate_vars(vars: &BTreeMap<String, crate::Value>) -> Result<()> {
    for (key, value) in vars {
        if value.is_null() {
            return Err(EngineError::new(format!(
                "顶层 'vars' 里的 '{}' 没有取值（YAML 里写成了 '{}:'）：渲染进命令会变成 <no value>。请补上值，或删掉这一行",
                key, key
            )));
        }
    }
    Ok(())
}

fn handlers_sequence(root: &Yaml) -> Option<&Vec<Yaml>> {
    yaml_get(root, "handlers")?.as_sequence()
}

fn tasks_sequence(root: &Yaml) -> Option<&Vec<Yaml>> {
    yaml_get(root, "tasks")?.as_sequence()
}

fn task_node_at(root: &Yaml, index: usize) -> Option<&Yaml> {
    tasks_sequence(root)?.get(index)
}

fn step_sequence_node<'a>(task_node: &'a Yaml, section: &str) -> Option<&'a Vec<Yaml>> {
    yaml_get(task_node, section)?.as_sequence()
}

fn validate_handlers(handlers: &[Handler], root: &Yaml) -> Result<()> {
    let handlers_node = handlers_sequence(root);
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    for (index, handler) in handlers.iter().enumerate() {
        if handler.name.is_empty() {
            return Err(EngineError::new(format!(
                "handlers[{index}]: handler 缺少 'name'"
            )));
        }
        if let Some(prev) = seen.insert(handler.name.as_str(), index) {
            return Err(EngineError::new(format!(
                "handlers[{index}]: handler 名 {:?} 重复（已在 handlers[{prev}] 声明）",
                handler.name
            )));
        }
        if let Some(node) = handlers_node.and_then(|seq| seq.get(index)) {
            yaml_has_unknown_keys(node, HANDLER_KNOWN_KEYS, |key| {
                format!(
                    "handlers[{}] '{}': unknown field '{}' (typo? valid fields: {})",
                    index,
                    handler.name,
                    key,
                    sorted_keys(HANDLER_KNOWN_KEYS.iter().map(|s| s.to_string()))
                )
            })?;
        }

        let has_run = !handler.run.is_empty();
        let has_steps = !handler.steps.is_empty();
        if !has_run && !has_steps {
            return Err(EngineError::new(format!(
                "handlers[{}] '{}': handler 需要 'run' 或 'steps'",
                index, handler.name
            )));
        }
        if has_run && has_steps {
            return Err(EngineError::new(format!(
                "handlers[{}] '{}': handler 不能同时有 'run' 和 'steps'",
                index, handler.name
            )));
        }
        if handler.raw && !has_run {
            return Err(EngineError::new(format!(
                "handlers[{}] '{}': 'raw' 只对 handler 的 'run' 有效",
                index, handler.name
            )));
        }

        for (step_index, step) in handler.steps.iter().enumerate() {
            let where_label = format!("handler '{}'", handler.name);
            if !step.notify.is_empty() {
                return Err(EngineError::new(format!(
                    "handlers[{}] '{}' steps[{}]: handler 内不能再 notify handler",
                    index, handler.name, step_index
                )));
            }
            if step.flush_handlers {
                return Err(EngineError::new(format!(
                    "handlers[{}] '{}' steps[{}]: handler 内不能 flush_handlers",
                    index, handler.name, step_index
                )));
            }
            if step.r#async {
                return Err(EngineError::new(format!(
                    "handlers[{}] '{}' steps[{}]: handler 内不能使用 async",
                    index, handler.name, step_index
                )));
            }
            if step.join {
                return Err(EngineError::new(format!(
                    "handlers[{}] '{}' steps[{}]: handler 内不能使用 join",
                    index, handler.name, step_index
                )));
            }
            validate_step(step, &where_label, "steps", step_index)?;
        }
    }
    Ok(())
}

fn validate_notify_refs(tf: &TaskFile) -> Result<()> {
    let names: BTreeSet<&str> = tf.handlers.iter().map(|h| h.name.as_str()).collect();
    let check = |refs: &[String], where_label: &str| -> Result<()> {
        for reference in refs {
            if !names.contains(reference.as_str()) {
                return Err(EngineError::new(format!(
                    "{where_label}: notify 引用了不存在的 handler {reference:?}"
                )));
            }
        }
        Ok(())
    };
    for (index, task) in tf.tasks.iter().enumerate() {
        let name = if task.name.is_empty() {
            format!("#{}", index + 1)
        } else {
            task.name.clone()
        };
        check(&task.notify, &format!("task '{name}'"))?;
        for (step_index, step) in task.steps.iter().enumerate() {
            check(&step.notify, &format!("task '{name}' steps[{step_index}]"))?;
        }
        for (step_index, step) in task.then.iter().enumerate() {
            check(&step.notify, &format!("task '{name}' then[{step_index}]"))?;
        }
        for (step_index, step) in task.r#else.iter().enumerate() {
            check(&step.notify, &format!("task '{name}' else[{step_index}]"))?;
        }
        for (step_index, step) in task.on_failure.iter().enumerate() {
            check(
                &step.notify,
                &format!("task '{name}' on_failure[{step_index}]"),
            )?;
        }
    }
    Ok(())
}

fn validate_job_refs(tf: &TaskFile) -> Result<()> {
    let mut declared: BTreeSet<String> = BTreeSet::new();
    let mut add_declared = |steps: &[Step]| {
        for step in steps {
            if !step.job.is_empty() {
                declared.insert(step.job.clone());
            }
        }
    };
    for handler in &tf.handlers {
        add_declared(&handler.steps);
    }
    for task in &tf.tasks {
        add_declared(&task.steps);
        add_declared(&task.then);
        add_declared(&task.r#else);
        add_declared(&task.on_failure);
    }

    let check = |steps: &[Step], where_prefix: &str| -> Result<()> {
        for (index, step) in steps.iter().enumerate() {
            let Some(spec) = &step.wait_for else {
                continue;
            };
            if !spec.is_job() {
                continue;
            }
            if declared.contains(&spec.job) {
                continue;
            }
            let list = if declared.is_empty() {
                "(无)".to_owned()
            } else {
                declared.iter().cloned().collect::<Vec<_>>().join(", ")
            };
            return Err(EngineError::new(format!(
                "{where_prefix}[{index}]: wait_for 引用了未声明的 job {:?}（已声明: {}）",
                spec.job, list
            )));
        }
        Ok(())
    };

    for handler in &tf.handlers {
        check(&handler.steps, &format!("handler '{}' steps", handler.name))?;
    }
    for (task_index, task) in tf.tasks.iter().enumerate() {
        let name = if task.name.is_empty() {
            format!("#{}", task_index + 1)
        } else {
            task.name.clone()
        };
        check(&task.steps, &format!("task '{name}' steps"))?;
        check(&task.then, &format!("task '{name}' then"))?;
        check(&task.r#else, &format!("task '{name}' else"))?;
        check(&task.on_failure, &format!("task '{name}' on_failure"))?;
    }
    Ok(())
}

fn validate_task(task: &Task, index: usize, root: &Yaml) -> Result<()> {
    let task_name = if task.name.is_empty() {
        format!("#{}", index + 1)
    } else {
        task.name.clone()
    };

    let has_condition = !task.condition.is_empty();
    let has_then = !task.then.is_empty();
    let has_else = !task.r#else.is_empty();
    let has_run = !task.run.is_empty();
    let has_steps = !task.steps.is_empty();

    if has_condition && !has_then && !has_else {
        return Err(EngineError::new(format!(
            "task '{task_name}': has 'condition' but no 'then' or 'else' steps"
        )));
    }
    if !has_condition && has_then {
        return Err(EngineError::new(format!(
            "task '{task_name}': 'then' requires 'condition'"
        )));
    }
    if !has_condition && has_else {
        return Err(EngineError::new(format!(
            "task '{task_name}': 'else' requires 'condition'"
        )));
    }
    if has_condition && has_run {
        return Err(EngineError::new(format!(
            "task '{task_name}': cannot have both 'condition' and 'run' at task level (use 'then'/'else' with 'run:')"
        )));
    }
    if has_condition && has_steps {
        return Err(EngineError::new(format!(
            "task '{task_name}': cannot have both 'condition' and 'steps' at task level (use 'then'/'else')"
        )));
    }
    if has_run && has_steps {
        return Err(EngineError::new(format!(
            "task '{task_name}': cannot have both 'run' and 'steps'"
        )));
    }
    if task.raw && !has_run {
        return Err(EngineError::new(format!(
            "task '{task_name}': 'raw' 只对任务级 'run' 有效（步骤级的 run 请写在步骤上）"
        )));
    }

    let node = task_node_at(root, index);
    if let Some(node) = node {
        yaml_has_unknown_keys(node, TASK_KNOWN_KEYS, |key| {
            format!(
                "task '{}': unknown field '{}' (typo? valid fields: {})",
                task_name,
                key,
                sorted_keys(TASK_KNOWN_KEYS.iter().map(|s| s.to_string()))
            )
        })?;
        for section in ["steps", "then", "else", "on_failure"] {
            validate_step_keys(node, section, &task_name)?;
        }
    }

    if !has_condition && !has_run && !has_steps {
        return Err(EngineError::new(format!(
            "task '{task_name}': must have 'run', 'steps', or 'condition' + 'then'/'else'"
        )));
    }
    if task.serial < 0 {
        return Err(EngineError::new(format!(
            "task '{task_name}': 'serial' must be >= 0, got {}",
            task.serial
        )));
    }

    for (step_index, step) in task.steps.iter().enumerate() {
        validate_step(step, &task_name, "steps", step_index)?;
    }
    for (step_index, step) in task.then.iter().enumerate() {
        validate_step(step, &task_name, "then", step_index)?;
    }
    for (step_index, step) in task.r#else.iter().enumerate() {
        validate_step(step, &task_name, "else", step_index)?;
    }
    for (step_index, step) in task.on_failure.iter().enumerate() {
        if step.r#async {
            return Err(EngineError::new(format!(
                "task '{task_name}' on_failure[{step_index}]: on_failure 步骤不能使用 async（没有后续 join；要收尾已有作业请用 join）"
            )));
        }
        validate_step(step, &task_name, "on_failure", step_index)?;
    }
    Ok(())
}

fn validate_step_keys(task_node: &Yaml, section: &str, task_name: &str) -> Result<()> {
    let Some(seq) = step_sequence_node(task_node, section) else {
        return Ok(());
    };
    validate_step_sequence_keys(seq, section, task_name)
}

fn validate_step_sequence_keys(seq: &[Yaml], section: &str, task_name: &str) -> Result<()> {
    for (index, step_node) in seq.iter().enumerate() {
        validate_step_node_keys(step_node, section, index, task_name)?;
    }
    Ok(())
}

fn validate_step_node_keys(
    step_node: &Yaml,
    section: &str,
    index: usize,
    task_name: &str,
) -> Result<()> {
    let Some(mapping) = step_node.as_mapping() else {
        return Ok(());
    };
    for (key, value) in mapping {
        let Some(key_str) = yaml_key(key) else {
            continue;
        };
        if !STEP_KNOWN_KEYS.contains(&key_str) {
            return Err(EngineError::new(format!(
                "task '{}' {}[{}]: unknown field '{}' (typo? valid fields: {})",
                task_name,
                section,
                index,
                key_str,
                sorted_keys(STEP_KNOWN_KEYS.iter().map(|s| s.to_string()))
            )));
        }
        match key_str {
            "upload" | "download" => validate_nested_keys(
                value,
                FILE_TRANSFER_KNOWN_KEYS,
                key_str,
                task_name,
                section,
                index,
            )?,
            "wait_for" => validate_nested_keys(
                value,
                WAIT_FOR_KNOWN_KEYS,
                key_str,
                task_name,
                section,
                index,
            )?,
            "kill_process" => validate_nested_keys(
                value,
                KILL_PROCESS_KNOWN_KEYS,
                key_str,
                task_name,
                section,
                index,
            )?,
            "template" => validate_nested_keys(
                value,
                TEMPLATE_KNOWN_KEYS,
                key_str,
                task_name,
                section,
                index,
            )?,
            "lineinfile" => validate_nested_keys(
                value,
                LINE_IN_FILE_KNOWN_KEYS,
                key_str,
                task_name,
                section,
                index,
            )?,
            "assert" => {
                validate_nested_keys(value, ASSERT_KNOWN_KEYS, key_str, task_name, section, index)?
            }
            "then" | "else" => {
                if let Some(nested_seq) = value.as_sequence() {
                    let nested_section = format!("{section}[{index}].{key_str}");
                    validate_step_sequence_keys(nested_seq, &nested_section, task_name)?;
                }
            }
            "set_fact" if !value.is_mapping() => {
                return Err(EngineError::new(format!(
                    "task '{task_name}' {section}[{index}]: 'set_fact' 必须是键值映射（形如 set_fact:\n  key: value）；写成列表或标量都无法确定变量名"
                )));
            }
            _ => {}
        }
    }
    Ok(())
}

fn validate_nested_keys(
    node: &Yaml,
    known: &[&str],
    what: &str,
    task_name: &str,
    section: &str,
    index: usize,
) -> Result<()> {
    let Some(mapping) = node.as_mapping() else {
        return Ok(());
    };
    for (key, _) in mapping {
        let Some(key_str) = yaml_key(key) else {
            continue;
        };
        if !known.contains(&key_str) {
            return Err(EngineError::new(format!(
                "task '{}' {}[{}]: '{}' has unknown field '{}' (valid fields: {})",
                task_name,
                section,
                index,
                what,
                key_str,
                sorted_keys(known.iter().map(|s| s.to_string()))
            )));
        }
    }
    Ok(())
}

fn validate_step(step: &Step, task_name: &str, section: &str, index: usize) -> Result<()> {
    let has_if = !step.r#if.is_empty();
    let has_then = !step.then.is_empty();
    let has_else = !step.r#else.is_empty();
    if !has_if && (has_then || has_else) {
        return Err(EngineError::new(format!(
            "task '{task_name}' {section}[{index}]: 'then'/'else' requires 'if'"
        )));
    }
    if has_if && !has_then && !has_else {
        return Err(EngineError::new(format!(
            "task '{task_name}' {section}[{index}]: 'if' requires 'then' or 'else' steps"
        )));
    }

    let has_run = !step.run.is_empty();
    let has_upload = step.upload.is_some();
    let has_download = step.download.is_some();
    let has_wait_for = step.wait_for.is_some();
    let has_kill_process = step.kill_process.is_some();
    let has_template = step.template.is_some();
    let has_lineinfile = step.lineinfile.is_some();
    let has_set_fact = step.set_fact.is_some();
    let has_assert = step.assert.is_some();
    let has_flush = step.flush_handlers;
    let has_join = step.join;

    let mut actions: Vec<&str> = Vec::new();
    if has_if {
        actions.push("if");
    }
    if has_run {
        actions.push("run");
    }
    if has_upload {
        actions.push("upload");
    }
    if has_download {
        actions.push("download");
    }
    if has_wait_for {
        actions.push("wait_for");
    }
    if has_kill_process {
        actions.push("kill_process");
    }
    if has_template {
        actions.push("template");
    }
    if has_lineinfile {
        actions.push("lineinfile");
    }
    if has_set_fact {
        actions.push("set_fact");
    }
    if has_assert {
        actions.push("assert");
    }
    if has_flush {
        actions.push("flush_handlers");
    }
    if has_join {
        actions.push("join");
    }

    if actions.is_empty() {
        return Err(EngineError::new(format!(
            "task '{task_name}' {section}[{index}]: step has no action (need 'if', 'run', 'upload', 'download', 'wait_for', 'kill_process', 'template', 'lineinfile', 'set_fact', 'assert', 'flush_handlers', or 'join')"
        )));
    }
    if actions.len() > 1 {
        return Err(EngineError::new(format!(
            "task '{task_name}' {section}[{index}]: step can only have one action (have: {})",
            actions.join(", ")
        )));
    }

    if has_if {
        let mut unsupported: Option<&str> = None;
        if !step.register.is_empty() {
            unsupported = Some("register");
        } else if !step.cwd.is_empty() {
            unsupported = Some("cwd");
        } else if step.r#become {
            unsupported = Some("become");
        } else if step.background {
            unsupported = Some("background");
        } else if !step.job.is_empty() {
            unsupported = Some("job");
        } else if step.r#async {
            unsupported = Some("async");
        } else if step.raw {
            unsupported = Some("raw");
        } else if !step.creates.is_empty() {
            unsupported = Some("creates");
        } else if !step.removes.is_empty() {
            unsupported = Some("removes");
        } else if step.ignore_errors {
            unsupported = Some("ignore_errors");
        } else if step.retries != 0 {
            unsupported = Some("retries");
        } else if step.retry_delay != 0 {
            unsupported = Some("retry_delay");
        } else if step.timeout != 0 {
            unsupported = Some("timeout");
        } else if !step.until.is_empty() {
            unsupported = Some("until");
        } else if !step.changed_when.is_empty() {
            unsupported = Some("changed_when");
        } else if !step.failed_when.is_empty() {
            unsupported = Some("failed_when");
        } else if step.r#loop.is_some() {
            unsupported = Some("loop");
        } else if !step.loop_var.is_empty() {
            unsupported = Some("loop_var");
        } else if !step.notify.is_empty() {
            unsupported = Some("notify");
        }
        if let Some(field) = unsupported {
            return Err(EngineError::new(format!(
                "task '{task_name}' {section}[{index}]: if 步骤不支持修饰符 '{field}'（分支内步骤可单独设置）"
            )));
        }
        if let Err(error) = expr::validate_syntax(&step.r#if) {
            return Err(EngineError::new(format!(
                "task '{task_name}' {section}[{index}]: if 表达式语法错误: {error}"
            )));
        }
        for (nested_index, nested) in step.then.iter().enumerate() {
            validate_step(
                nested,
                task_name,
                &format!("{section}[{index}].then"),
                nested_index,
            )?;
        }
        for (nested_index, nested) in step.r#else.iter().enumerate() {
            validate_step(
                nested,
                task_name,
                &format!("{section}[{index}].else"),
                nested_index,
            )?;
        }
    }

    if let Some(spec) = &step.lineinfile {
        validate_line_infile(spec, task_name, section, index)?;
    }
    if let Some(facts) = &step.set_fact {
        validate_set_fact(facts, task_name, section, index)?;
    }
    if let Some(assert) = &step.assert {
        validate_assert(assert, task_name, section, index)?;
    }
    if let Some(kill) = &step.kill_process {
        validate_kill_process(kill, task_name, section, index)?;
    }

    if step.raw && !has_run {
        return Err(EngineError::new(format!(
            "task '{task_name}' {section}[{index}]: 'raw' 只对 'run' 步骤有效（它关掉的是命令的模板渲染）"
        )));
    }
    if step.raw && step.r#loop.is_some() {
        return Err(EngineError::new(format!(
            "task '{task_name}' {section}[{index}]: 'raw' 不能与 'loop' 同用（循环变量无法插进不渲染的命令）"
        )));
    }

    if step.join {
        if step.background || step.r#async || !step.job.is_empty() {
            return Err(EngineError::new(format!(
                "task '{task_name}' {section}[{index}]: 'join' 是独立动作，不能与 'background'/'async'/'job' 同用"
            )));
        }
        if step.r#loop.is_some() {
            return Err(EngineError::new(format!(
                "task '{task_name}' {section}[{index}]: 'join' 不能与 'loop' 同用（它一次等待当前所有未 join 的作业）"
            )));
        }
        if !step.notify.is_empty() {
            return Err(EngineError::new(format!(
                "task '{task_name}' {section}[{index}]: 'join' 不能写 'notify'（它本身不改变远端状态）"
            )));
        }
        if !step.creates.is_empty() || !step.removes.is_empty() {
            return Err(EngineError::new(format!(
                "task '{task_name}' {section}[{index}]: 'join' 不能写 'creates'/'removes'（守卫跳过 join 会留下未等待的 async 作业）"
            )));
        }
        if step.retries > 0 || !step.until.is_empty() {
            return Err(EngineError::new(format!(
                "task '{task_name}' {section}[{index}]: 'join' 不能写 'retries'/'until'（第一次 join 后就清空了作业列表，重试会变成空 join；失败判定请用 failed_when）"
            )));
        }
    }

    if step.r#async {
        if !has_run {
            return Err(EngineError::new(format!(
                "task '{task_name}' {section}[{index}]: 'async' 只能用于 'run' 步骤"
            )));
        }
        if step.background {
            return Err(EngineError::new(format!(
                "task '{task_name}' {section}[{index}]: 'async' 与 'background' 互斥（async 本身就是受管理的后台作业，用 join 等待）"
            )));
        }
        if !step.job.is_empty() {
            return Err(EngineError::new(format!(
                "task '{task_name}' {section}[{index}]: 'async' 不能同时写 'job'（async 作业用 join 等待，不需要名字）"
            )));
        }
        if step.r#loop.is_some() {
            return Err(EngineError::new(format!(
                "task '{task_name}' {section}[{index}]: 'async' 不能与 'loop' 同用（一次启动一个作业，避免 join 对应关系不清）"
            )));
        }
        if !step.register.is_empty() {
            return Err(EngineError::new(format!(
                "task '{task_name}' {section}[{index}]: 'async' 不能写 'register'（作业输出要等 join 之后在 join 步骤上取）"
            )));
        }
        if !step.notify.is_empty() {
            return Err(EngineError::new(format!(
                "task '{task_name}' {section}[{index}]: 'async' 不能写 'notify'（changed 要等作业结束才可能确定，延迟通知不受支持）"
            )));
        }
        if step.retries > 0 || !step.until.is_empty() {
            return Err(EngineError::new(format!(
                "task '{task_name}' {section}[{index}]: 'async' 不能写 'retries'/'until'（启动是一次性的；失败判定放到 join 的 failed_when）"
            )));
        }
        if !step.changed_when.is_empty() || !step.failed_when.is_empty() {
            return Err(EngineError::new(format!(
                "task '{task_name}' {section}[{index}]: 'async' 不能写 'changed_when'/'failed_when'（请写在 join 步骤上，那里才有 result/exit_code）"
            )));
        }
        if step.ignore_errors {
            return Err(EngineError::new(format!(
                "task '{task_name}' {section}[{index}]: 'async' 不能写 'ignore_errors'（请写在 join 步骤上）"
            )));
        }
        if !step.creates.is_empty() || !step.removes.is_empty() {
            return Err(EngineError::new(format!(
                "task '{task_name}' {section}[{index}]: 'async' 不能写 'creates'/'removes'（守卫跳过启动会让后续 join 等一个不存在的作业）"
            )));
        }
    }

    if !step.job.is_empty() {
        if !step.background || !has_run {
            return Err(EngineError::new(format!(
                "task '{task_name}' {section}[{index}]: 'job' 只能与 'background: true' 的 'run' 一起用"
            )));
        }
        if !is_valid_ident(&step.job) {
            return Err(EngineError::new(format!(
                "task '{task_name}' {section}[{index}]: 'job' 名 {:?} 不是合法标识符（只能由字母、数字、下划线组成且不以数字开头）",
                step.job
            )));
        }
    }

    if step.background && !has_run {
        return Err(EngineError::new(format!(
            "task '{task_name}' {section}[{index}]: 'background' only works with 'run'"
        )));
    }
    if step.r#loop.is_some() && step.background {
        return Err(EngineError::new(format!(
            "task '{task_name}' {section}[{index}]: 'loop' 不能与 'background' 同用（后台执行不等待，循环无意义且会留下失控进程）"
        )));
    }
    if step.background && (step.retries > 0 || !step.until.is_empty()) {
        return Err(EngineError::new(format!(
            "task '{task_name}' {section}[{index}]: 'background' 不能写 'retries'/'until'（会重复启动作业；等待与判定请用 wait_for: {{job: ...}}）"
        )));
    }

    if let Some(crate::Value::String(expr_str)) = &step.r#loop
        && !expr_str.is_empty()
        && let Err(error) = expr::validate_syntax(expr_str.as_str())
    {
        let hint = if expr_str.contains("${") || expr_str.contains("{{") {
            "。loop 收的是 expr 表达式，不是模板：去掉 ${...} 直接写变量名（如 loop: files），或用列表函数（如 loop: \"lines(.files)\"）"
        } else {
            ""
        };
        return Err(EngineError::new(format!(
            "task '{task_name}' {section}[{index}]: loop 表达式语法错误: {error}{hint}"
        )));
    }

    for (field, source) in [
        ("until", step.until.as_str()),
        ("changed_when", step.changed_when.as_str()),
        ("failed_when", step.failed_when.as_str()),
    ] {
        if source.is_empty() {
            continue;
        }
        if let Err(error) = expr::validate_syntax(source) {
            return Err(EngineError::new(format!(
                "task '{task_name}' {section}[{index}]: {field} 表达式语法错误: {error}"
            )));
        }
    }

    if !step.loop_var.is_empty() {
        if !is_valid_ident(&step.loop_var) {
            return Err(EngineError::new(format!(
                "task '{task_name}' {section}[{index}]: 'loop_var' {:?} 不是合法标识符",
                step.loop_var
            )));
        }
        if is_builtin_var(&step.loop_var) {
            return Err(EngineError::new(format!(
                "task '{task_name}' {section}[{index}]: 'loop_var' {:?} 与内置变量重名，会静默遮蔽内置值",
                step.loop_var
            )));
        }
    }

    if let Some(spec) = &step.template {
        validate_template_spec(spec, task_name, section, index)?;
    }
    if let Some(transfer) = &step.upload
        && (transfer.src.is_empty() || transfer.dst.is_empty())
    {
        return Err(EngineError::new(format!(
            "task '{task_name}' {section}[{index}]: upload requires both 'src' and 'dst'"
        )));
    }
    if let Some(transfer) = &step.download
        && (transfer.src.is_empty() || transfer.dst.is_empty())
    {
        return Err(EngineError::new(format!(
            "task '{task_name}' {section}[{index}]: download requires both 'src' and 'dst'"
        )));
    }
    if let Some(spec) = &step.wait_for {
        validate_wait_for(spec, task_name, section, index)?;
    }
    Ok(())
}

fn validate_wait_for(
    spec: &WaitForSpec,
    task_name: &str,
    section: &str,
    index: usize,
) -> Result<()> {
    let modes = [
        !spec.file.is_empty(),
        !spec.process.is_empty(),
        !spec.command.is_empty(),
        !spec.job.is_empty(),
    ]
    .iter()
    .filter(|present| **present)
    .count();
    if modes == 0 {
        return Err(EngineError::new(format!(
            "task '{task_name}' {section}[{index}]: wait_for 需要 'file'（等文件内容）、'process'（等进程）、'command'（等命令退出码）或 'job'（等后台作业），四选一"
        )));
    }
    if modes > 1 {
        return Err(EngineError::new(format!(
            "task '{task_name}' {section}[{index}]: wait_for 的 'file'、'process'、'command'、'job' 只能四选一（它们各自有一整套判定方式，写在一起没有意义）"
        )));
    }
    if spec.timeout < 0 {
        return Err(EngineError::new(format!(
            "task '{task_name}' {section}[{index}]: wait_for 'timeout' 不能为负数"
        )));
    }
    if spec.interval < 0 {
        return Err(EngineError::new(format!(
            "task '{task_name}' {section}[{index}]: wait_for 'interval' 不能为负数"
        )));
    }

    let match_fields = [
        !spec.contains.is_empty(),
        !spec.contains_any.is_empty(),
        spec.regex.is_some(),
    ]
    .iter()
    .filter(|present| **present)
    .count();
    if spec.is_process() || spec.is_command() || spec.is_job() {
        let mode = if spec.is_command() {
            "command"
        } else if spec.is_job() {
            "job"
        } else {
            "process"
        };
        if match_fields > 0 {
            return Err(EngineError::new(format!(
                "task '{task_name}' {section}[{index}]: wait_for 等 {mode} 时不能写 'contains'/'contains_any'/'regex'（它们只在 file 模式下有意义，写了也不会被检查）"
            )));
        }
    }
    if spec.is_command() && !spec.state.is_empty() {
        return Err(EngineError::new(format!(
            "task '{task_name}' {section}[{index}]: wait_for 的 'state' 只对 process/job 有意义（command 模式用的是 'expect_rc'）"
        )));
    }

    if spec.is_job() {
        if !is_valid_ident(&spec.job) {
            return Err(EngineError::new(format!(
                "task '{task_name}' {section}[{index}]: wait_for 'job' 名 {:?} 不是合法标识符",
                spec.job
            )));
        }
        match spec.state.as_str() {
            "" | WAIT_STATE_PRESENT | WAIT_STATE_ABSENT => {}
            other => {
                return Err(EngineError::new(format!(
                    "task '{task_name}' {section}[{index}]: wait_for job 的 'state' 只能是 {WAIT_STATE_PRESENT:?}（等它开始运行）或 {WAIT_STATE_ABSENT:?}（等它结束，默认），收到 {other:?}"
                )));
            }
        }
        if spec.job_waits_for_finish() {
            validate_expect_rc(spec, task_name, section, index)?;
        } else if spec.expect_rc.is_some() {
            return Err(EngineError::new(format!(
                "task '{task_name}' {section}[{index}]: wait_for job 的 state: present 只等开始运行，作业还没结束，没有退出码可比较"
            )));
        }
        return Ok(());
    }

    if spec.is_process() {
        match spec.normalized_state() {
            WAIT_STATE_PRESENT | WAIT_STATE_ABSENT => {}
            other => {
                return Err(EngineError::new(format!(
                    "task '{task_name}' {section}[{index}]: wait_for 'state' 只能是 {WAIT_STATE_PRESENT:?}（等进程出现）或 {WAIT_STATE_ABSENT:?}（等它退出），收到 {other:?}"
                )));
            }
        }
        if spec.expect_rc.is_some() {
            return Err(EngineError::new(format!(
                "task '{task_name}' {section}[{index}]: wait_for 的 'expect_rc' 只对 command/job 有意义"
            )));
        }
        return Ok(());
    }

    if spec.is_command() {
        if spec.command.trim().is_empty() {
            return Err(EngineError::new(format!(
                "task '{task_name}' {section}[{index}]: wait_for 'command' 不能为空（空命令只会立刻成功）"
            )));
        }
        return validate_expect_rc(spec, task_name, section, index);
    }

    if !spec.state.is_empty() {
        return Err(EngineError::new(format!(
            "task '{task_name}' {section}[{index}]: wait_for 的 'state' 只对 process/job 有意义（文件模式等的是「出现目标内容」，没有取反的语义）"
        )));
    }
    if spec.expect_rc.is_some() {
        return Err(EngineError::new(format!(
            "task '{task_name}' {section}[{index}]: wait_for 的 'expect_rc' 只对 command/job 有意义（文件模式等的是内容出现）"
        )));
    }
    if match_fields > 1 {
        return Err(EngineError::new(format!(
            "task '{task_name}' {section}[{index}]: wait_for 的 'contains'、'contains_any'、'regex' 只能选一个（要「或」就用 contains_any 列出全部）"
        )));
    }
    if match_fields == 0 {
        return Err(EngineError::new(format!(
            "task '{task_name}' {section}[{index}]: wait_for 需要 'contains'（单个）、'contains_any'（任意一个）或 'regex'（正则）之一"
        )));
    }
    if matches!(&spec.regex, Some(regex) if regex.is_empty()) {
        return Err(EngineError::new(format!(
            "task '{task_name}' {section}[{index}]: wait_for 'regex' 不能是空字符串（空正则匹配任何内容）"
        )));
    }
    for (needle_index, needle) in spec.contains_any.iter().enumerate() {
        if needle.is_empty() {
            return Err(EngineError::new(format!(
                "task '{task_name}' {section}[{index}]: wait_for 'contains_any[{needle_index}]' 不能是空字符串（会匹配任何内容）"
            )));
        }
    }
    Ok(())
}

fn validate_expect_rc(
    spec: &WaitForSpec,
    task_name: &str,
    section: &str,
    index: usize,
) -> Result<()> {
    if let Some(rc) = spec.expect_rc
        && !(0..=255).contains(&rc)
    {
        return Err(EngineError::new(format!(
            "task '{task_name}' {section}[{index}]: wait_for 'expect_rc' 必须在 0~255 之间，收到 {rc}"
        )));
    }
    Ok(())
}

fn validate_line_infile(
    spec: &LineInFileSpec,
    task_name: &str,
    section: &str,
    index: usize,
) -> Result<()> {
    let where_label = format!("task '{task_name}' {section}[{index}]");
    if spec.path.trim().is_empty() {
        return Err(EngineError::new(format!(
            "{where_label}: lineinfile 需要 path（要改哪个文件）"
        )));
    }
    let state = spec.normalized_state();
    if state != "present" && state != "absent" {
        return Err(EngineError::new(format!(
            "{where_label}: lineinfile state 只能是 'present' 或 'absent'（得到 {:?}）",
            spec.state
        )));
    }
    if state == "absent" {
        if spec.regexp.is_empty() && spec.line.trim().is_empty() {
            return Err(EngineError::new(format!(
                "{where_label}: lineinfile state=absent 需要用 regexp 或 line 指明删哪些行（两者都没有的话，这一步既不知道删什么，也永远不会改动文件）"
            )));
        }
    } else if spec.line.trim().is_empty() {
        return Err(EngineError::new(format!(
            "{where_label}: lineinfile 需要 line（要确保存在的那一行）"
        )));
    }
    if !spec.regexp.is_empty() {
        Regex::new(&spec.regexp).map_err(|error| {
            EngineError::new(format!(
                "{where_label}: lineinfile regexp 不是合法正则: {error}"
            ))
        })?;
    }
    if !spec.insertafter.is_empty() && spec.insertafter != "BOF" && spec.insertafter != "EOF" {
        Regex::new(&spec.insertafter).map_err(|error| {
            EngineError::new(format!(
                "{where_label}: lineinfile insertafter 既不是 BOF/EOF 也不是合法正则: {error}"
            ))
        })?;
    }
    if state == "absent" && !spec.insertafter.is_empty() {
        return Err(EngineError::new(format!(
            "{where_label}: lineinfile state=absent 只删不插，insertafter 没有意义（要么去掉 insertafter，要么把 state 改成 present）"
        )));
    }
    if state == "absent" && spec.create {
        return Err(EngineError::new(format!(
            "{where_label}: lineinfile create 只用于 state=present（文件不存在时，absent 要的「匹配的行都不在」本来就已成立）"
        )));
    }
    Ok(())
}

fn validate_kill_process(
    spec: &crate::model::KillProcessSpec,
    task_name: &str,
    section: &str,
    index: usize,
) -> Result<()> {
    if spec.pattern.trim().is_empty() {
        return Err(EngineError::new(format!(
            "task '{task_name}' {section}[{index}]: kill_process 需要 'pattern'（按字面量匹配命令行；空模式会匹配所有进程）"
        )));
    }
    if spec.signal.is_empty() {
        return Ok(());
    }
    let sig = spec.normalized_signal();
    if let Ok(number) = sig.parse::<i32>() {
        if !(1..=64).contains(&number) {
            return Err(EngineError::new(format!(
                "task '{task_name}' {section}[{index}]: kill_process 'signal' 数字必须在 1~64 之间，收到 {number}"
            )));
        }
        return Ok(());
    }
    if !VALID_SIGNALS.contains(&sig.as_str()) {
        return Err(EngineError::new(format!(
            "task '{task_name}' {section}[{index}]: kill_process 'signal' {:?} 不认识（可用信号名如 TERM/KILL/HUP，或 1~64 的数字）",
            spec.signal
        )));
    }
    Ok(())
}

fn validate_set_fact(
    facts: &BTreeMap<String, crate::Value>,
    task_name: &str,
    section: &str,
    index: usize,
) -> Result<()> {
    if facts.is_empty() {
        return Err(EngineError::new(format!(
            "task '{task_name}' {section}[{index}]: 'set_fact' 是空的，没有变量会被设置"
        )));
    }
    for key in facts.keys() {
        if !is_valid_ident(key) {
            return Err(EngineError::new(format!(
                "task '{task_name}' {section}[{index}]: set_fact 的键 {key:?} 不是合法标识符（只能由字母、数字、下划线组成且不以数字开头）"
            )));
        }
        if is_builtin_var(key) {
            return Err(EngineError::new(format!(
                "task '{task_name}' {section}[{index}]: set_fact 的键 {key:?} 与内置变量重名，会永久遮蔽内置值；请换个名字"
            )));
        }
    }
    Ok(())
}

fn validate_assert(
    spec: &crate::model::AssertSpec,
    task_name: &str,
    section: &str,
    index: usize,
) -> Result<()> {
    if spec.that.trim().is_empty() {
        return Err(EngineError::new(format!(
            "task '{task_name}' {section}[{index}]: assert 需要 'that'（一个必须为真的表达式）"
        )));
    }
    if let Err(error) = expr::validate_syntax(&spec.that) {
        return Err(EngineError::new(format!(
            "task '{task_name}' {section}[{index}]: assert 的 'that' 语法错误: {error}"
        )));
    }
    Ok(())
}

fn validate_template_spec(
    spec: &TemplateSpec,
    task_name: &str,
    section: &str,
    index: usize,
) -> Result<()> {
    let has_src = !spec.src.is_empty();
    let has_content = !spec.content.is_empty();
    if has_src && has_content {
        return Err(EngineError::new(format!(
            "task '{task_name}' {section}[{index}]: template 的 'src' 与 'content' 只能二选一"
        )));
    }
    if !has_src && !has_content {
        return Err(EngineError::new(format!(
            "task '{task_name}' {section}[{index}]: template 需要 'src' 或 'content' 之一"
        )));
    }
    if spec.dst.is_empty() {
        return Err(EngineError::new(format!(
            "task '{task_name}' {section}[{index}]: template requires 'dst'"
        )));
    }
    if !spec.mode.is_empty()
        && let Err(reason) = validate_mode(&spec.mode)
    {
        return Err(EngineError::new(format!(
            "task '{task_name}' {section}[{index}]: template 'mode' {reason}"
        )));
    }
    if !spec.validate.is_empty() && !spec.validate.contains("%s") {
        return Err(EngineError::new(format!(
            "task '{task_name}' {section}[{index}]: template 'validate' 必须包含 %s 占位符（否则无法校验待落位文件）"
        )));
    }
    Ok(())
}

fn validate_mode(mode: &str) -> std::result::Result<(), String> {
    if mode.len() < 3 || mode.len() > 4 {
        return Err(format!(
            "{mode:?} 不是合法的权限字符串（应为 3~4 位八进制，如 \"0644\"）"
        ));
    }
    for ch in mode.chars() {
        if !('0'..='7').contains(&ch) {
            return Err(format!(
                "{mode:?} 不是合法的八进制权限（只能含 0-7，如 \"0644\"）"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(yaml: &str) -> Result<TaskFile> {
        TaskFile::load_from_str(yaml)
    }

    #[test]
    fn rejects_unknown_top_level_key() {
        let error = load("var:\n  a: 1\ntasks:\n  - name: t\n    run: echo hi\n").unwrap_err();
        assert!(error.0.contains("顶层字段 'var' 未知"));
    }

    #[test]
    fn rejects_unknown_step_key() {
        let error = load("tasks:\n  - name: t\n    steps:\n      - run: echo hi\n        foo: 1\n")
            .unwrap_err();
        assert!(error.0.contains("unknown field 'foo'"));
    }

    #[test]
    fn rejects_multiple_actions() {
        let error = load(
            "tasks:\n  - name: t\n    steps:\n      - run: echo hi\n        assert:\n          that: 'true'\n",
        )
        .unwrap_err();
        assert!(error.0.contains("step can only have one action"));
    }

    #[test]
    fn validates_notify_and_job_refs() {
        let error = load(
            "tasks:\n  - name: t\n    steps:\n      - run: echo hi\n        notify: [missing]\n",
        )
        .unwrap_err();
        assert!(error.0.contains("notify 引用了不存在的 handler"));

        let error = load(
            "tasks:\n  - name: t\n    steps:\n      - wait_for:\n          job: nope\n          timeout: 1\n",
        )
        .unwrap_err();
        assert!(error.0.contains("未声明的 job"));
    }

    #[test]
    fn validates_wait_for_modes() {
        let error = load(
            "tasks:\n  - name: t\n    steps:\n      - wait_for:\n          file: /tmp/a\n          process: nginx\n          contains: ok\n",
        )
        .unwrap_err();
        assert!(error.0.contains("只能四选一"));
    }

    #[test]
    fn validates_nested_step_if_else() {
        let task = load(
            "tasks:\n  - name: nested\n    steps:\n      - if: \"env == 'dev'\"\n        then:\n          - run: echo then\n          - if: 'true'\n            then:\n              - run: echo deep\n        else:\n          - run: echo else\n",
        )
        .unwrap();
        assert_eq!(task.tasks[0].steps[0].r#if, "env == 'dev'");

        let error =
            load("tasks:\n  - name: t\n    steps:\n      - then:\n          - run: echo hi\n")
                .unwrap_err();
        assert!(error.0.contains("'then'/'else' requires 'if'"));

        let error = load(
            "tasks:\n  - name: t\n    steps:\n      - if: 'env == \"dev\"'\n        run: echo both\n        then:\n          - run: echo hi\n",
        )
        .unwrap_err();
        assert!(error.0.contains("only have one action"));

        let error = load(
            "tasks:\n  - name: t\n    steps:\n      - if: 'true'\n        then:\n          - run: echo hi\n            bogus: 1\n",
        )
        .unwrap_err();
        assert!(error.0.contains("steps[0].then[0]: unknown field 'bogus'"));

        let error = load(
            "tasks:\n  - name: t\n    steps:\n      - if: 'true'\n        register: out\n        then:\n          - run: echo hi\n",
        )
        .unwrap_err();
        assert!(error.0.contains("if 步骤不支持修饰符 'register'"));

        let error = load(
            "tasks:\n  - name: t\n    steps:\n      - if: 'env =='\n        then:\n          - run: echo hi\n",
        )
        .unwrap_err();
        assert!(error.0.contains("if 表达式语法错误"));
    }

    #[test]
    fn accepts_existing_example_shape() {
        let task = load(
            "vars:\n  env: dev2\ntasks:\n  - name: check\n    condition: \"env == 'dev2'\"\n    then:\n      - upload:\n          src: ./a\n          dst: /tmp/a\n      - run: chmod +x /tmp/a\n    else:\n      - run: echo skip\n",
        )
        .unwrap();
        assert_eq!(task.tasks.len(), 1);
    }
}
