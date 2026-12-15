//! Built-in functions available to expressions.
//!
//! The first group mirrors `expr/context.go` from the Go project
//! (`contains`, `len`, `lines`, `split`, `in`, `remoteFileExists`,
//! `runRemote`). The second group is a pragmatic set of expr-lang style
//! helpers (`upper`, `int`, `max`, ...) used by task scripts.

use crate::error::{EngineError, Result};
use crate::value::Value;

use super::ExprHost;
use super::eval::values_equal;

/// Inclusive argument-count range for a builtin, or `None` if unknown.
pub fn arity(name: &str) -> Option<(usize, usize)> {
    Some(match name {
        "contains" | "split" | "in" | "hasPrefix" | "hasSuffix" => (2, 2),
        "len" | "lines" | "remoteFileExists" | "runRemote" | "upper" | "lower" | "trim" | "int"
        | "float" | "string" | "first" | "last" => (1, 1),
        "max" | "min" => (1, usize::MAX),
        _ => return None,
    })
}

/// Invoke a builtin. Unknown names are reported as errors so conditions can
/// never silently evaluate to false because of a typo.
pub fn call(name: &str, args: Vec<Value>, host: &dyn ExprHost) -> Result<Value> {
    let (min, max) =
        arity(name).ok_or_else(|| EngineError::new(format!("unknown function {name}")))?;
    if args.len() < min || args.len() > max {
        return Err(EngineError::new(format!(
            "函数 {name} 需要 {} 个参数，得到 {}",
            if min == max {
                min.to_string()
            } else if max == usize::MAX {
                format!("至少 {min}")
            } else {
                format!("{min}..={max}")
            },
            args.len()
        )));
    }

    match name {
        "contains" => Ok(Value::Bool(text(&args[0]).contains(&text(&args[1])))),
        "len" => Ok(Value::Int(len_of(&args[0]))),
        "lines" => Ok(Value::List(lines_of(&args[0]))),
        "split" => Ok(Value::List(split_of(&args[0], &args[1]))),
        "in" => Ok(Value::Bool(in_value(&args[0], &args[1]))),
        "remoteFileExists" => Ok(Value::Bool(host.remote_file_exists(&text(&args[0])))),
        "runRemote" => Ok(Value::String(
            host.run_remote(&text(&args[0])).trim().to_owned(),
        )),
        "upper" => Ok(Value::String(text(&args[0]).to_uppercase())),
        "lower" => Ok(Value::String(text(&args[0]).to_lowercase())),
        "trim" => Ok(Value::String(text(&args[0]).trim().to_owned())),
        "int" => int_of(&args[0]).map(Value::Int),
        "float" => float_of(&args[0]).map(Value::Float),
        "string" => Ok(Value::String(args[0].to_template_string())),
        "max" => pick_extreme(&args, true),
        "min" => pick_extreme(&args, false),
        "first" => Ok(first_of(&args[0], true)),
        "last" => Ok(first_of(&args[0], false)),
        "hasPrefix" => Ok(Value::Bool(text(&args[0]).starts_with(&text(&args[1])))),
        "hasSuffix" => Ok(Value::Bool(text(&args[0]).ends_with(&text(&args[1])))),
        other => Err(EngineError::new(format!("unknown function {other}"))),
    }
}

fn text(value: &Value) -> String {
    value.to_template_string()
}

/// Mirrors `len` from `expr/context.go`: strings count bytes, lists count
/// items, everything else is 0.
fn len_of(value: &Value) -> i64 {
    match value {
        Value::String(text) => text.len() as i64,
        Value::List(items) => items.len() as i64,
        _ => 0,
    }
}

fn lines_of(value: &Value) -> Vec<Value> {
    let text = match value {
        Value::Null => return Vec::new(),
        Value::String(text) => text.clone(),
        other => other.to_go_string(),
    };
    let trimmed = text.trim_end_matches(['\r', '\n']);
    if trimmed.is_empty() {
        return Vec::new();
    }
    trimmed
        .replace("\r\n", "\n")
        .split('\n')
        .map(|line| Value::String(line.to_owned()))
        .collect()
}

fn split_of(separator: &Value, value: &Value) -> Vec<Value> {
    if matches!(value, Value::Null) {
        return Vec::new();
    }
    let text = match value {
        Value::String(text) => text.clone(),
        other => other.to_go_string(),
    };
    if text.is_empty() {
        return Vec::new();
    }
    let separator = match separator {
        Value::String(separator) => separator.clone(),
        other => other.to_go_string(),
    };
    if separator.is_empty() {
        return text
            .chars()
            .map(|ch| Value::String(ch.to_string()))
            .collect();
    }
    text.split(&separator)
        .map(|part| Value::String(part.to_owned()))
        .collect()
}

fn in_value(needle: &Value, haystack: &Value) -> bool {
    match haystack {
        Value::String(text) => needle
            .as_str()
            .map(|needle_text| text.contains(needle_text))
            .unwrap_or(false),
        Value::List(items) => items.iter().any(|item| values_equal(item, needle)),
        Value::Map(map) => map.contains_key(&needle.to_template_string()),
        _ => false,
    }
}

fn int_of(value: &Value) -> Result<i64> {
    match value {
        Value::Int(value) => Ok(*value),
        Value::Float(value) => Ok(*value as i64),
        Value::Bool(value) => Ok(if *value { 1 } else { 0 }),
        Value::String(value) => value
            .trim()
            .parse::<i64>()
            .map_err(|_| EngineError::new(format!("无法把 {value:?} 转为整数"))),
        other => Err(EngineError::new(format!(
            "无法把 {} 转为整数",
            other.type_name()
        ))),
    }
}

fn float_of(value: &Value) -> Result<f64> {
    match value {
        Value::Int(value) => Ok(*value as f64),
        Value::Float(value) => Ok(*value),
        Value::Bool(value) => Ok(if *value { 1.0 } else { 0.0 }),
        Value::String(value) => value
            .trim()
            .parse::<f64>()
            .map_err(|_| EngineError::new(format!("无法把 {value:?} 转为浮点数"))),
        other => Err(EngineError::new(format!(
            "无法把 {} 转为浮点数",
            other.type_name()
        ))),
    }
}

fn pick_extreme(args: &[Value], want_max: bool) -> Result<Value> {
    let values: Vec<Value> = if args.len() == 1 {
        match args[0].as_list() {
            Some(items) => items.to_vec(),
            None => args.to_vec(),
        }
    } else {
        args.to_vec()
    };
    let mut best: Option<(f64, &Value)> = None;
    for value in &values {
        let number = match value {
            Value::Int(value) => *value as f64,
            Value::Float(value) => *value,
            other => {
                return Err(EngineError::new(format!(
                    "{}(...) 只接受数字，得到 {}",
                    if want_max { "max" } else { "min" },
                    other.type_name()
                )));
            }
        };
        let replace = match best {
            None => true,
            Some((current, _)) => {
                if want_max {
                    number > current
                } else {
                    number < current
                }
            }
        };
        if replace {
            best = Some((number, value));
        }
    }
    best.map(|(_, value)| value.clone())
        .ok_or_else(|| EngineError::new("max/min 需要一个非空数字列表"))
}

fn first_of(value: &Value, first: bool) -> Value {
    match value {
        Value::List(items) => {
            let item = if first { items.first() } else { items.last() };
            item.cloned().unwrap_or(Value::Null)
        }
        Value::String(text) => {
            let ch = if first {
                text.chars().next()
            } else {
                text.chars().last()
            };
            ch.map(|ch| Value::String(ch.to_string()))
                .unwrap_or(Value::Null)
        }
        _ => Value::Null,
    }
}
