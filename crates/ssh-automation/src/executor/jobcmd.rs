//! Pure command builders shared by background jobs, `wait_for`, `kill_process`
//! and `template`/`lineinfile` write paths.

use std::path::Path;

use crate::executor::sudo::escape_shell_arg;

pub const WAIT_FOR_PROBE_MARKER: &str = "__sshtool_wait_for_probe__";

pub fn build_background_command(
    rendered: &str,
    log_file: &str,
    pid_file: &str,
    rc_file: &str,
) -> String {
    let inner = format!(
        "(\n{rendered}\n); __sshtool_job_rc=$?; echo \"$__sshtool_job_rc\" > {}; exit \"$__sshtool_job_rc\"",
        escape_shell_arg(rc_file)
    );
    format!(
        "nohup sh -c {} > {} 2>&1 & echo $! > {}; echo $!",
        escape_shell_arg(&inner),
        escape_shell_arg(log_file),
        escape_shell_arg(pid_file)
    )
}

pub fn build_wait_for_command(needles: &[String], file: &str) -> String {
    let mut args = Vec::with_capacity(needles.len() * 2 + 1);
    for needle in needles {
        args.push("-e".to_owned());
        args.push(escape_shell_arg(needle));
    }
    args.push(escape_shell_arg(file));
    format!("grep -q -F {}", args.join(" "))
}

pub fn build_wait_for_regex_command(pattern: &str, file: &str) -> String {
    format!(
        "grep -q -E -e {} {}",
        escape_shell_arg(pattern),
        escape_shell_arg(file)
    )
}

pub fn build_process_probe(pattern: &str) -> String {
    format!(
        "ps -eo args= | grep -v -F {} | grep -q -F -e {} -e {}",
        escape_shell_arg(WAIT_FOR_PROBE_MARKER),
        escape_shell_arg(pattern),
        escape_shell_arg(WAIT_FOR_PROBE_MARKER)
    )
}

pub fn wrap_wait_for_command_with_marker(command: &str, marker: &str) -> String {
    format!("(\n{command}\n); __sshtool_rc=$?; echo {marker}:$__sshtool_rc")
}

pub fn parse_wait_for_exit_marker(stdout: &str, marker: &str) -> Option<i32> {
    let needle = format!("{marker}:");
    let index = stdout.rfind(&needle)?;
    let rest = &stdout[index + needle.len()..];
    let rest = rest
        .split_once(['\r', '\n'])
        .map(|(head, _)| head)
        .unwrap_or(rest);
    rest.trim().parse().ok()
}

pub fn strip_wait_for_exit_marker(stdout: &str, marker: &str) -> String {
    let needle = format!("{marker}:");
    let Some(index) = stdout.rfind(&needle) else {
        return stdout.to_owned();
    };
    let mut end = index + needle.len();
    let tail = &stdout[end..];
    if let Some(position) = tail.find(['\r', '\n']) {
        end += position + 1;
    } else {
        end = stdout.len();
    }
    let mut combined = String::with_capacity(stdout.len());
    combined.push_str(&stdout[..index]);
    combined.push_str(&stdout[end..]);
    combined.trim_end_matches(['\r', '\n']).to_owned()
}

pub fn is_sudo_failure(stderr: &str) -> bool {
    let stderr = stderr.to_ascii_lowercase();
    [
        "not in the sudoers file",
        "is not allowed to execute",
        "command not allowed",
        "a password is required",
        "no password was provided",
        "incorrect password",
        "sorry, try again",
        "no tty present",
        "must have a tty",
        "a terminal is required",
        "no askpass program",
        "sudo:",
    ]
    .iter()
    .any(|needle| stderr.contains(needle))
}

pub fn build_process_pid_list(pattern: &str) -> String {
    format!(
        "ps -eo pid=,args= | grep -v -F {} | grep -F -e {} -e {} | awk '{{print $1}}'",
        escape_shell_arg(WAIT_FOR_PROBE_MARKER),
        escape_shell_arg(pattern),
        escape_shell_arg(WAIT_FOR_PROBE_MARKER)
    )
}

pub fn build_kill_process_command(pattern: &str, signal: &str) -> String {
    format!(
        r#"pids=$({})
signaled=""
failed=""
for p in $pids; do
  if kill -{} "$p" 2>/dev/null; then
    signaled="$signaled $p"
  elif ps -p "$p" >/dev/null 2>&1; then
    failed="$failed $p"
  fi
done
echo "$signaled"
if [ -n "$failed" ]; then
  echo "kill failed for PID(s):$failed" >&2
  exit 1
fi"#,
        build_process_pid_list(pattern),
        signal
    )
}

pub fn build_upload_move_command(tmp_dst: &str, dst: &str) -> String {
    let prefix = match Path::new(dst).parent().and_then(|parent| parent.to_str()) {
        Some(parent) if !parent.is_empty() && parent != "/" && parent != "." => {
            format!("mkdir -p {} && ", escape_shell_arg(parent))
        }
        _ => String::new(),
    };
    format!(
        "{prefix}mv {} {} && chown -R root:root {}",
        escape_shell_arg(tmp_dst),
        escape_shell_arg(dst),
        escape_shell_arg(dst)
    )
}

pub fn describe_needles(needles: &[String]) -> String {
    if needles.len() == 1 {
        return format!("{:?}", needles[0]);
    }
    let quoted: Vec<String> = needles.iter().map(|needle| format!("{needle:?}")).collect();
    format!("any of [{}]", quoted.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_command_writes_rc_and_pid() {
        let command = build_background_command("sleep 1", "/tmp/a.log", "/tmp/a.pid", "/tmp/a.rc");
        assert!(command.starts_with("nohup sh -c "));
        assert!(command.contains("$__sshtool_job_rc"));
        assert!(command.contains("/tmp/a.rc"));
        assert!(command.contains("echo $! > /tmp/a.pid") || command.contains("/tmp/a.pid"));
        assert!(command.ends_with("echo $!"));
    }

    #[test]
    fn wait_for_uses_multiple_grep_needles() {
        let command = build_wait_for_command(&["a".into(), "b".into()], "/tmp/f");
        assert_eq!(command, "grep -q -F -e 'a' -e 'b' '/tmp/f'");
    }

    #[test]
    fn marker_roundtrip() {
        let wrapped = wrap_wait_for_command_with_marker("false", "MARK");
        assert!(wrapped.contains("echo MARK:$__sshtool_rc"));
        assert_eq!(parse_wait_for_exit_marker("out\nMARK:1\n", "MARK"), Some(1));
        assert_eq!(strip_wait_for_exit_marker("out\nMARK:1\n", "MARK"), "out");
        assert_eq!(parse_wait_for_exit_marker("out", "MARK"), None);
    }

    #[test]
    fn detects_sudo_failures() {
        assert!(is_sudo_failure("Sorry, try again."));
        assert!(is_sudo_failure("user is not in the sudoers file"));
        assert!(!is_sudo_failure("command failed"));
    }

    #[test]
    fn upload_move_creates_parent() {
        let command = build_upload_move_command("/tmp/f", "/etc/app/f");
        assert_eq!(
            command,
            "mkdir -p '/etc/app' && mv '/tmp/f' '/etc/app/f' && chown -R root:root '/etc/app/f'"
        );
    }
}
