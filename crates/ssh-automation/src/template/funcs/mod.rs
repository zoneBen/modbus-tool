//! Builtins and the sshtool FuncMap.

mod fmt;
mod golayout;
mod paths;

use std::cmp::Ordering;

use uuid::Uuid;

use crate::value::Value;

use golayout::{format_default as format_now, format_go_layout, format_rfc3339, now_local};

/// All names accepted in command position (builtins + FuncMap).
pub(super) fn is_function(name: &str) -> bool {
    matches!(
        name,
        "printf"
            | "print"
            | "println"
            | "len"
            | "index"
            | "eq"
            | "ne"
            | "lt"
            | "le"
            | "gt"
            | "ge"
            | "and"
            | "or"
            | "not"
            | "call"
            | "upper"
            | "lower"
            | "title"
            | "trim"
            | "contains"
            | "split"
            | "join"
            | "shellquote"
            | "first"
            | "last"
            | "one_line"
            | "lines"
            | "basename"
            | "dirname"
            | "int"
            | "float"
            | "string"
            | "bool"
            | "add"
            | "sub"
            | "mul"
            | "div"
            | "default"
            | "empty"
            | "now"
            | "repeat"
            | "timestamp"
            | "timestamp_add"
            | "yesterday_timestamp"
            | "datetime"
            | "uuid"
            | "uuidv4"
    )
}

fn exact(name: &str, args: &[Value], count: usize) -> Result<(), String> {
    if args.len() == count {
        Ok(())
    } else {
        Err(format!(
            "wrong number of args for {name}: want {count}, got {}",
            args.len()
        ))
    }
}

fn at_least(name: &str, args: &[Value], count: usize) -> Result<(), String> {
    if args.len() >= count {
        Ok(())
    } else {
        Err(format!(
            "wrong number of args for {name}: want at least {count}, got {}",
            args.len()
        ))
    }
}

fn text(value: &Value) -> String {
    value.to_template_string()
}

/// Invoke a function by name.
pub(super) fn call(name: &str, args: &[Value]) -> Result<Value, String> {
    match name {
        "printf" => {
            at_least(name, args, 1)?;
            Ok(Value::String(fmt::printf(&text(&args[0]), &args[1..])))
        }
        "print" => Ok(Value::String(fmt::sprint(args))),
        "println" => Ok(Value::String(fmt::sprintln(args))),
        "len" => length(args),
        "index" => index(args),
        "eq" => equals(args),
        "ne" => not_equal(args),
        "lt" => compare_op(args, |ordering| ordering == Ordering::Less, "lt"),
        "le" => compare_op(args, |ordering| ordering != Ordering::Greater, "le"),
        "gt" => compare_op(args, |ordering| ordering == Ordering::Greater, "gt"),
        "ge" => compare_op(args, |ordering| ordering != Ordering::Less, "ge"),
        "and" => and_or(args, true),
        "or" => and_or(args, false),
        "not" => {
            exact(name, args, 1)?;
            Ok(Value::Bool(!args[0].is_truthy()))
        }
        "call" => call_indirect(args),
        "upper" => unary_string(name, args, |s| s.to_uppercase()),
        "lower" => unary_string(name, args, |s| s.to_lowercase()),
        "title" => unary_string(name, args, title_case),
        "trim" => unary_string(name, args, |s| s.trim().to_owned()),
        "contains" => {
            exact(name, args, 2)?;
            Ok(Value::Bool(text(&args[0]).contains(&text(&args[1]))))
        }
        "split" => {
            exact(name, args, 2)?;
            // Go's strings.Split takes (s, sep); sshtool docs and scripts also
            // use the separator-first form. Disambiguate the common case where
            // one argument contains the other.
            let first = text(&args[0]);
            let second = text(&args[1]);
            let swap = !first.is_empty()
                && !second.is_empty()
                && !first.contains(&second)
                && second.contains(&first);
            let (value, separator) = if swap {
                (second, first)
            } else {
                (first, second)
            };
            let parts = go_split(&value, &separator);
            Ok(Value::List(parts.into_iter().map(Value::String).collect()))
        }
        "join" => join(args),
        "shellquote" => {
            exact(name, args, 1)?;
            Ok(Value::String(format!(
                "'{}'",
                text(&args[0]).replace('\'', "'\\''")
            )))
        }
        "first" => {
            exact(name, args, 1)?;
            Ok(Value::String(
                split_lines(&args[0]).into_iter().next().unwrap_or_default(),
            ))
        }
        "last" => {
            exact(name, args, 1)?;
            Ok(Value::String(
                split_lines(&args[0]).pop().unwrap_or_default(),
            ))
        }
        "one_line" => {
            exact(name, args, 1)?;
            let joined = text(&args[0])
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            Ok(Value::String(joined))
        }
        "lines" => {
            exact(name, args, 1)?;
            Ok(Value::List(
                split_lines(&args[0])
                    .into_iter()
                    .map(Value::String)
                    .collect(),
            ))
        }
        "basename" => {
            exact(name, args, 1)?;
            Ok(Value::String(paths::basename(&text(&args[0]))))
        }
        "dirname" => {
            exact(name, args, 1)?;
            Ok(Value::String(paths::dirname(&text(&args[0]))))
        }
        "int" => {
            exact(name, args, 1)?;
            Ok(Value::Int(args[0].as_i64().unwrap_or(0)))
        }
        "float" => {
            exact(name, args, 1)?;
            Ok(Value::Float(args[0].as_f64().unwrap_or(0.0)))
        }
        "string" => {
            exact(name, args, 1)?;
            Ok(Value::String(text(&args[0])))
        }
        "bool" => {
            exact(name, args, 1)?;
            Ok(Value::Bool(to_bool(&args[0])))
        }
        "add" => math(name, args, |a, b| a + b),
        "sub" => math(name, args, |a, b| a - b),
        "mul" => math(name, args, |a, b| a * b),
        "div" => math(name, args, |a, b| if b == 0.0 { 0.0 } else { a / b }),
        "default" => {
            exact(name, args, 2)?;
            let value = &args[0];
            if value.is_null() || matches!(value, Value::String(s) if s.is_empty()) {
                Ok(args[1].clone())
            } else {
                Ok(value.clone())
            }
        }
        "empty" => {
            exact(name, args, 1)?;
            Ok(Value::Bool(!args[0].is_truthy()))
        }
        "now" => Ok(Value::String(format_now(now_local()))),
        "repeat" => {
            exact(name, args, 2)?;
            let count = args[1].as_i64().unwrap_or(0);
            if count <= 0 {
                Ok(Value::String(String::new()))
            } else {
                Ok(Value::String(text(&args[0]).repeat(count as usize)))
            }
        }
        "timestamp" => Ok(Value::Int(now_local().unix_timestamp())),
        "timestamp_add" => {
            exact(name, args, 1)?;
            let days = args[0].as_i64().unwrap_or(0);
            Ok(Value::Int(now_local().unix_timestamp() + days * 86_400))
        }
        "yesterday_timestamp" => {
            exact(name, args, 0)?;
            Ok(Value::Int(now_local().unix_timestamp() - 86_400))
        }
        "datetime" => {
            exact(name, args, 1)?;
            let format = text(&args[0]);
            let now = now_local();
            Ok(Value::String(match format.as_str() {
                "unix" => now.unix_timestamp().to_string(),
                "iso" => format_rfc3339(now),
                other => format_go_layout(now, other),
            }))
        }
        "uuid" | "uuidv4" => Ok(Value::String(Uuid::new_v4().to_string())),
        other => Err(format!("function \"{other}\" not defined")),
    }
}

fn unary_string(
    name: &str,
    args: &[Value],
    transform: impl Fn(&str) -> String,
) -> Result<Value, String> {
    exact(name, args, 1)?;
    Ok(Value::String(transform(&text(&args[0]))))
}

fn go_split(value: &str, separator: &str) -> Vec<String> {
    if separator.is_empty() {
        // Go splits after each UTF-8 rune, and returns an empty slice for "".
        value.chars().map(|ch| ch.to_string()).collect()
    } else {
        value.split(separator).map(str::to_owned).collect()
    }
}

fn join(args: &[Value]) -> Result<Value, String> {
    exact("join", args, 2)?;
    let separator = text(&args[0]);
    let joined = match &args[1] {
        Value::List(items) => items.iter().map(text).collect::<Vec<_>>().join(&separator),
        Value::Null => String::new(),
        other => {
            return Err(format!(
                "join expects a list as its second argument, got {}",
                other.type_name()
            ));
        }
    };
    Ok(Value::String(joined))
}

fn split_lines(value: &Value) -> Vec<String> {
    let trimmed = text(value);
    let trimmed = trimmed.trim_end_matches(['\r', '\n']);
    if trimmed.is_empty() {
        return Vec::new();
    }
    let normalized = trimmed.replace("\r\n", "\n");
    normalized.split('\n').map(str::to_owned).collect()
}

fn title_case(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut at_word_start = true;
    for ch in value.chars() {
        if at_word_start {
            out.extend(ch.to_uppercase());
        } else {
            out.push(ch);
        }
        at_word_start = is_separator(ch);
    }
    out
}

fn is_separator(ch: char) -> bool {
    if ch <= ' ' {
        true
    } else if ch.is_ascii_digit() || ch.is_ascii_alphabetic() {
        false
    } else if !ch.is_ascii() {
        !ch.is_alphanumeric()
    } else {
        true
    }
}

fn to_bool(value: &Value) -> bool {
    match value {
        Value::Bool(v) => *v,
        Value::String(s) => matches!(s.trim(), "1" | "t" | "T" | "TRUE" | "true" | "True"),
        Value::Int(v) => *v != 0,
        Value::Float(v) => *v != 0.0,
        _ => false,
    }
}

fn math(name: &str, args: &[Value], op: impl Fn(f64, f64) -> f64) -> Result<Value, String> {
    exact(name, args, 2)?;
    let a = args[0].as_f64().unwrap_or(0.0);
    let b = args[1].as_f64().unwrap_or(0.0);
    Ok(Value::Float(op(a, b)))
}

fn length(args: &[Value]) -> Result<Value, String> {
    exact("len", args, 1)?;
    let len = match &args[0] {
        Value::String(s) => s.len(),
        Value::List(items) => items.len(),
        Value::Map(map) => map.len(),
        Value::Null => return Err("len of untyped nil".to_owned()),
        other => return Err(format!("len of type {}", other.type_name())),
    };
    Ok(Value::Int(len as i64))
}

fn index(args: &[Value]) -> Result<Value, String> {
    at_least("index", args, 2)?;
    let mut current = args[0].clone();
    for key in &args[1..] {
        current = match &current {
            Value::List(items) => {
                let position = key
                    .as_i64()
                    .ok_or_else(|| "index must be an integer".to_owned())?;
                if position < 0 || position as usize >= items.len() {
                    return Err(format!("index out of range: {position}"));
                }
                items[position as usize].clone()
            }
            Value::Map(map) => map.get(&text(key)).cloned().unwrap_or(Value::Null),
            Value::String(s) => {
                let position = key
                    .as_i64()
                    .ok_or_else(|| "index must be an integer".to_owned())?;
                if position < 0 || position as usize >= s.len() {
                    return Err(format!("index out of range: {position}"));
                }
                Value::Int(s.as_bytes()[position as usize] as i64)
            }
            Value::Null => return Err("index of untyped nil".to_owned()),
            other => {
                return Err(format!("can't index item of type {}", other.type_name()));
            }
        };
    }
    Ok(current)
}

fn numeric_equal(a: &Value, b: &Value) -> Option<bool> {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => Some(x == y),
        (Value::Int(x), Value::Float(y)) => Some((*x as f64) == *y),
        (Value::Float(x), Value::Int(y)) => Some(*x == (*y as f64)),
        (Value::Float(x), Value::Float(y)) => Some(x == y),
        _ => None,
    }
}

fn values_equal(a: &Value, b: &Value) -> bool {
    numeric_equal(a, b).unwrap_or(a == b)
}

fn equals(args: &[Value]) -> Result<Value, String> {
    at_least("eq", args, 2)?;
    Ok(Value::Bool(
        args[1..].iter().any(|other| values_equal(&args[0], other)),
    ))
}

fn not_equal(args: &[Value]) -> Result<Value, String> {
    exact("ne", args, 2)?;
    Ok(Value::Bool(!values_equal(&args[0], &args[1])))
}

fn compare_op(
    args: &[Value],
    accepts: impl Fn(Ordering) -> bool,
    name: &str,
) -> Result<Value, String> {
    exact(name, args, 2)?;
    let ordering = compare_values(&args[0], &args[1])?;
    Ok(Value::Bool(accepts(ordering)))
}

fn compare_values(a: &Value, b: &Value) -> Result<Ordering, String> {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => Ok(x.cmp(y)),
        (Value::Int(x), Value::Float(y)) => float_cmp(*x as f64, *y),
        (Value::Float(x), Value::Int(y)) => float_cmp(*x, *y as f64),
        (Value::Float(x), Value::Float(y)) => float_cmp(*x, *y),
        (Value::String(x), Value::String(y)) => Ok(x.cmp(y)),
        _ => Err(format!(
            "invalid types for comparison: {} and {}",
            a.type_name(),
            b.type_name()
        )),
    }
}

fn float_cmp(a: f64, b: f64) -> Result<Ordering, String> {
    a.partial_cmp(&b)
        .ok_or_else(|| "comparison of NaN values".to_owned())
}

fn and_or(args: &[Value], is_and: bool) -> Result<Value, String> {
    at_least(if is_and { "and" } else { "or" }, args, 1)?;
    for value in &args[..args.len() - 1] {
        if value.is_truthy() != is_and {
            return Ok(value.clone());
        }
    }
    Ok(args[args.len() - 1].clone())
}

fn call_indirect(args: &[Value]) -> Result<Value, String> {
    at_least("call", args, 1)?;
    match &args[0] {
        Value::String(name) => {
            if !is_function(name) {
                return Err(format!("function \"{name}\" not defined"));
            }
            call(name, &args[1..])
        }
        other => Err(format!(
            "call of non-function of type {}",
            other.type_name()
        )),
    }
}
