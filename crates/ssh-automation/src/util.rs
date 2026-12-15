//! Small helpers shared by the engine.

use std::collections::BTreeMap;

use crate::value::Value;

pub fn timestamp_file() -> String {
    let now = time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc());
    format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        now.year(),
        now.month() as u8,
        now.day(),
        now.hour(),
        now.minute(),
        now.second()
    )
}

pub fn safe_file_name(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    for ch in value.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
            output.push(ch);
        } else {
            output.push('_');
        }
    }
    output
}

pub fn host_label(ip: &str, code: &str) -> String {
    if code.is_empty() {
        ip.to_owned()
    } else {
        format!("{ip} ({code})")
    }
}

pub fn log_file_stem(ip: &str, code: &str) -> String {
    if code.is_empty() {
        safe_file_name(ip)
    } else {
        format!("{}_{}", safe_file_name(ip), safe_file_name(code))
    }
}

pub fn is_dry_run(vars: &BTreeMap<String, Value>) -> bool {
    matches!(vars.get("dry_run"), Some(Value::Bool(true)))
}

/// `--set`/parameter values keep the type the variable already had.
pub fn coerce_to_existing_type(existing: Option<&Value>, value: &str) -> Value {
    match existing {
        Some(Value::Int(_)) => value
            .parse::<i64>()
            .map(Value::Int)
            .unwrap_or_else(|_| Value::String(value.to_owned())),
        Some(Value::Float(_)) => value
            .parse::<f64>()
            .map(Value::Float)
            .unwrap_or_else(|_| Value::String(value.to_owned())),
        _ => Value::String(value.to_owned()),
    }
}

pub fn apply_var_overrides(
    vars: &mut BTreeMap<String, Value>,
    script_vars: &BTreeMap<String, Value>,
    overrides: &BTreeMap<String, String>,
) {
    for (key, value) in script_vars {
        vars.insert(key.clone(), value.clone());
    }
    for (key, value) in overrides {
        let coerced = coerce_to_existing_type(vars.get(key), value);
        vars.insert(key.clone(), coerced);
    }
}

/// Take the last `max` bytes without splitting a UTF-8 character; prefix with
/// an ellipsis when truncated.
pub fn tail_text(text: &str, max: usize) -> String {
    let trimmed = text.trim();
    if trimmed.len() <= max {
        return trimmed.to_owned();
    }
    let mut cut = trimmed.len() - max;
    while cut < trimmed.len() && !trimmed.is_char_boundary(cut) {
        cut += 1;
    }
    format!("…{}", &trimmed[cut..])
}

pub fn line_count(text: &str) -> usize {
    if text.is_empty() {
        0
    } else {
        text.lines().count()
    }
}

/// Match a host code/ip against a `--limit` pattern with `*` wildcards.
pub fn match_with_wildcard(value: &str, pattern: &str) -> bool {
    if !pattern.contains('*') {
        return value == pattern;
    }
    let parts: Vec<&str> = pattern.split('*').collect();
    if !value.starts_with(parts[0]) {
        return false;
    }
    let mut rest = &value[parts[0].len()..];
    for part in &parts[1..parts.len().saturating_sub(1)] {
        if part.is_empty() {
            continue;
        }
        match rest.find(part) {
            Some(index) => rest = &rest[index + part.len()..],
            None => return false,
        }
    }
    rest.ends_with(parts[parts.len() - 1])
}

/// Format a timestamp like Go's `now()` helper ("2006-01-02 15:04:05").
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

pub fn now_string() -> String {
    let now = time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc());
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        now.year(),
        now.month() as u8,
        now.day(),
        now.hour(),
        now.minute(),
        now.second()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wildcard_matching() {
        assert!(match_with_wildcard("web-01-prod", "web*prod"));
        assert!(match_with_wildcard("web-01", "*"));
        assert!(!match_with_wildcard("db-01", "web*"));
    }

    #[test]
    fn override_keeps_type() {
        let existing = Value::Int(1);
        assert_eq!(
            coerce_to_existing_type(Some(&existing), "92"),
            Value::Int(92)
        );
        assert_eq!(
            coerce_to_existing_type(Some(&Value::String("x".into())), "1.20"),
            Value::String("1.20".into())
        );
        assert_eq!(
            coerce_to_existing_type(Some(&Value::Int(1)), "abc"),
            Value::String("abc".into())
        );
    }

    #[test]
    fn tail_is_utf8_safe() {
        let text = format!("前缀{}", "中".repeat(10));
        let tail = tail_text(&text, 10);
        assert!(tail.starts_with('…'));
    }
}
