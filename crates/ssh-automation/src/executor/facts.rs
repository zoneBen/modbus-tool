//! Host metric and system-info collection (ported from `cmd/host.go`).

use std::collections::BTreeMap;

use crate::transport::RemoteHost;
use crate::value::Value;

pub fn host_info_defaults() -> BTreeMap<String, Value> {
    let mut map = BTreeMap::new();
    for (key, value) in [
        ("hostname", "unknown"),
        ("os", "unknown"),
        ("arch", "unknown"),
        ("kernel", "unknown"),
        ("uptime", "unknown"),
        ("timezone", "unknown"),
        ("os_family", "unknown"),
        ("os_version", "unknown"),
        ("boot_time", "unknown"),
    ] {
        map.insert(key.to_owned(), Value::String(value.to_owned()));
    }
    map
}

#[allow(clippy::too_many_arguments)]
pub fn metric_vars(
    disk_total_gb: f64,
    disk_used_gb: f64,
    disk_percent: f64,
    mem_total_gb: f64,
    mem_used_gb: f64,
    mem_percent: f64,
    cpu_usage: f64,
    host_info: BTreeMap<String, Value>,
) -> BTreeMap<String, Value> {
    let mut vars = BTreeMap::new();
    vars.insert("disk_total_gb".into(), Value::Float(disk_total_gb));
    vars.insert("disk_used_gb".into(), Value::Float(disk_used_gb));
    vars.insert("disk_percent".into(), Value::Float(disk_percent));
    vars.insert(
        "disk_total".into(),
        Value::String(format!("{disk_total_gb:.0}G")),
    );
    vars.insert(
        "disk_used".into(),
        Value::String(format!("{disk_used_gb:.0}G")),
    );
    vars.insert("mem_total_gb".into(), Value::Float(mem_total_gb));
    vars.insert("mem_used_gb".into(), Value::Float(mem_used_gb));
    vars.insert("mem_percent".into(), Value::Float(mem_percent));
    vars.insert(
        "mem_total".into(),
        Value::String(format!("{mem_total_gb:.1}G")),
    );
    vars.insert(
        "mem_used".into(),
        Value::String(format!("{mem_used_gb:.1}G")),
    );
    vars.insert("cpu_usage".into(), Value::Float(cpu_usage));
    vars.extend(host_info);
    vars
}

pub fn dry_run_vars() -> BTreeMap<String, Value> {
    metric_vars(0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, host_info_defaults())
}

pub async fn collect_host_vars(host: &dyn RemoteHost) -> BTreeMap<String, Value> {
    let (total, used, percent) = disk_usage(host).await;
    let (mem_total, mem_used, mem_percent) = memory_usage(host).await;
    let cpu = cpu_usage(host).await;
    let info = host_info(host).await;
    metric_vars(
        total,
        used,
        percent,
        mem_total,
        mem_used,
        mem_percent,
        cpu,
        info,
    )
}

async fn run_trimmed(host: &dyn RemoteHost, command: &str) -> Option<String> {
    let output = host.run(command, None).await;
    if output.success() {
        Some(output.stdout.trim().to_owned())
    } else {
        None
    }
}

async fn disk_usage(host: &dyn RemoteHost) -> (f64, f64, f64) {
    let Some(stdout) = run_trimmed(host, "df -k / | tail -1").await else {
        return (0.0, 0.0, 0.0);
    };
    let fields: Vec<&str> = stdout.split_whitespace().collect();
    if fields.len() < 5 {
        return (0.0, 0.0, 0.0);
    }
    let total_kb: f64 = fields[1].parse().unwrap_or(0.0);
    let used_kb: f64 = fields[2].parse().unwrap_or(0.0);
    let total = total_kb / (1024.0 * 1024.0);
    let used = used_kb / (1024.0 * 1024.0);
    let percent = fields[4]
        .trim_end_matches('%')
        .parse::<f64>()
        .unwrap_or_else(|_| {
            if total > 0.0 {
                used / total * 100.0
            } else {
                0.0
            }
        });
    (total, used, percent)
}

async fn memory_usage(host: &dyn RemoteHost) -> (f64, f64, f64) {
    let Some(stdout) = run_trimmed(host, "free | grep ^Mem").await else {
        return (0.0, 0.0, 0.0);
    };
    let fields: Vec<&str> = stdout.split_whitespace().collect();
    if fields.len() < 3 {
        return (0.0, 0.0, 0.0);
    }
    let total_kb: f64 = fields[1].parse().unwrap_or(0.0);
    let used_kb: f64 = fields[2].parse().unwrap_or(0.0);
    let total = total_kb / (1024.0 * 1024.0);
    let used = used_kb / (1024.0 * 1024.0);
    let percent = if total > 0.0 {
        used / total * 100.0
    } else {
        0.0
    };
    (total, used, percent)
}

async fn cpu_usage(host: &dyn RemoteHost) -> f64 {
    let script = r#"
line=$(head -1 /proc/stat)
set -- $line
shift
user=$1
nice=$2
system=$3
idle=$4
total=$((user + nice + system + idle))
used=$((user + nice + system))
echo "scale=2; $used * 100 / $total" | bc -l
"#;
    run_trimmed(host, script)
        .await
        .and_then(|text| text.parse().ok())
        .unwrap_or(0.0)
}

async fn host_info(host: &dyn RemoteHost) -> BTreeMap<String, Value> {
    let mut vars = host_info_defaults();

    if let Some(value) = run_trimmed(host, "hostname").await {
        vars.insert("hostname".into(), Value::String(value));
    }
    if let Some(value) = run_trimmed(host, "uname -s").await {
        vars.insert("os".into(), Value::String(value));
    }
    if let Some(value) = run_trimmed(host, "uname -m").await {
        let arch = match value.as_str() {
            "x86_64" | "amd64" => "x86_64",
            "aarch64" | "arm64" => "arm64",
            "i386" | "i686" => "i386",
            other => other,
        };
        vars.insert("arch".into(), Value::String(arch.to_owned()));
    }
    if let Some(value) = run_trimmed(host, "uname -r").await {
        vars.insert("kernel".into(), Value::String(value));
    }

    let uptime = match run_trimmed(host, "uptime -p 2>/dev/null").await {
        Some(value) => value,
        None => run_trimmed(
            host,
            "uptime | awk -F'up ' '{print $2}' | awk '{print $1,$2}'",
        )
        .await
        .map(|value| format!("up {value}"))
        .unwrap_or_else(|| "unknown".to_owned()),
    };
    vars.insert("uptime".into(), Value::String(uptime));

    let timezone =
        match run_trimmed(host, "timedatectl | grep 'Time zone' | awk '{print $3}'").await {
            Some(value) => value,
            None => match run_trimmed(host, "cat /etc/timezone 2>/dev/null").await {
                Some(value) => value,
                None => run_trimmed(
                    host,
                    "readlink /etc/localtime | sed 's|.*/zoneinfo/||' 2>/dev/null",
                )
                .await
                .unwrap_or_else(|| "unknown".to_owned()),
            },
        };
    vars.insert("timezone".into(), Value::String(timezone));

    let mut family = run_trimmed(host, "source /etc/os-release && echo \"$ID\"")
        .await
        .unwrap_or_default();
    let mut version = run_trimmed(host, "source /etc/os-release && echo \"$VERSION_ID\"")
        .await
        .unwrap_or_default();
    if family.is_empty() {
        family = run_trimmed(
            host,
            "grep '^ID=' /etc/os-release | cut -d= -f2 | tr -d '\"' 2>/dev/null",
        )
        .await
        .unwrap_or_else(|| "unknown".to_owned());
    }
    if version.is_empty() {
        version = run_trimmed(
            host,
            "grep '^VERSION_ID=' /etc/os-release | cut -d= -f2 | tr -d '\"' 2>/dev/null",
        )
        .await
        .unwrap_or_else(|| "unknown".to_owned());
    }
    vars.insert("os_family".into(), Value::String(family));
    vars.insert("os_version".into(), Value::String(version));

    if let Some(value) = run_trimmed(host, "uptime -s 2>/dev/null").await {
        vars.insert("boot_time".into(), Value::String(value));
    }
    vars
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dry_run_vars_have_type_correct_placeholders() {
        let vars = dry_run_vars();
        assert!(matches!(vars.get("disk_percent"), Some(Value::Float(0.0))));
        assert!(matches!(
            vars.get("hostname"),
            Some(Value::String(value)) if value == "unknown"
        ));
    }
}
