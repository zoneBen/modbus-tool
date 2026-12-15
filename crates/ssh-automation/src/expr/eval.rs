//! Static checking and evaluation of parsed expressions.
//!
//! Checking is deliberately lightweight but still catches the type errors
//! expr-lang would report at compile time (`a && b` with strings, `!x` where
//! `x` is a number, ...). That matters for the non-strict fill logic: an
//! empty-string fill must fail for boolean positions so the caller can retry
//! with `false`.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use regex::Regex;

use crate::error::{EngineError, Result};
use crate::value::Value;

use super::ExprHost;
use super::builtins;
use super::parser::{BinOp, Expr, UnOp};

const UNKNOWN_NAME_PREFIX: &str = "unknown name ";
const MAX_UNDEFINED_FILLS: usize = 16;

/// Result of the lightweight static type pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ty {
    Bool,
    Number,
    String,
    List,
    Map,
    Null,
    Unknown,
}

pub fn ty_of(value: &Value) -> Ty {
    match value {
        Value::Null => Ty::Null,
        Value::Bool(_) => Ty::Bool,
        Value::Int(_) | Value::Float(_) => Ty::Number,
        Value::String(_) => Ty::String,
        Value::List(_) => Ty::List,
        Value::Map(_) => Ty::Map,
    }
}

fn unknown_name(name: &str, line: u32, col: u32) -> EngineError {
    EngineError::new(format!("{UNKNOWN_NAME_PREFIX}{name} ({line}:{col})"))
}

fn unknown_function(name: &str, line: u32, col: u32) -> EngineError {
    EngineError::new(format!("unknown function {name} ({line}:{col})"))
}

fn type_error(message: impl Into<String>, line: u32, col: u32) -> EngineError {
    EngineError::new(format!("类型不匹配: {} ({}:{})", message.into(), line, col))
}

fn eval_error(message: impl Into<String>, line: u32, col: u32) -> EngineError {
    EngineError::new(format!("求值失败: {} ({}:{})", message.into(), line, col))
}

pub fn unknown_name_of(message: &str) -> Option<&str> {
    message
        .strip_prefix(UNKNOWN_NAME_PREFIX)?
        .split_whitespace()
        .next()
        .filter(|name| !name.is_empty())
}

fn allows(actual: Ty, allowed: &[Ty]) -> bool {
    actual == Ty::Unknown || allowed.contains(&actual)
}

/// Static check used both as "compile" and as the first pass of `eval`.
pub fn typecheck(expr: &Expr, env: &BTreeMap<String, Value>) -> Result<Ty> {
    match expr {
        Expr::Literal(value, _, _) => Ok(ty_of(value)),
        Expr::Ident { name, line, col } => match env.get(name) {
            Some(value) => Ok(ty_of(value)),
            None => Err(unknown_name(name, *line, *col)),
        },
        Expr::List(items, _, _) => {
            for item in items {
                typecheck(item, env)?;
            }
            Ok(Ty::List)
        }
        Expr::Map(entries, _, _) => {
            for (key, value) in entries {
                typecheck(key, env)?;
                typecheck(value, env)?;
            }
            Ok(Ty::Map)
        }
        Expr::Unary {
            op,
            expr,
            line,
            col,
        } => {
            let operand = typecheck(expr, env)?;
            match op {
                UnOp::Not => {
                    require(operand, &[Ty::Bool], "操作符 '!' 需要布尔值", *line, *col)?;
                    Ok(Ty::Bool)
                }
                UnOp::Neg | UnOp::Pos => {
                    require(operand, &[Ty::Number], "一元 +/- 需要数字", *line, *col)?;
                    Ok(Ty::Number)
                }
            }
        }
        Expr::Binary {
            op,
            left,
            right,
            line,
            col,
        } => {
            let left_ty = typecheck(left, env)?;
            let right_ty = typecheck(right, env)?;
            match op {
                BinOp::And | BinOp::Or => {
                    require(left_ty, &[Ty::Bool], "逻辑运算需要布尔值", *line, *col)?;
                    require(right_ty, &[Ty::Bool], "逻辑运算需要布尔值", *line, *col)?;
                    Ok(Ty::Bool)
                }
                BinOp::Eq | BinOp::Ne => Ok(Ty::Bool),
                BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                    let comparable = matches!(
                        (left_ty, right_ty),
                        (Ty::Number, Ty::Number) | (Ty::String, Ty::String)
                    ) || left_ty == Ty::Unknown
                        || right_ty == Ty::Unknown;
                    if !comparable {
                        return Err(type_error("比较运算两侧必须是数字或字符串", *line, *col));
                    }
                    Ok(Ty::Bool)
                }
                BinOp::In | BinOp::NotIn => {
                    if !allows(right_ty, &[Ty::List, Ty::Map, Ty::String, Ty::Null]) {
                        return Err(type_error(
                            "'in' 的右侧必须是列表、map 或字符串",
                            *line,
                            *col,
                        ));
                    }
                    Ok(Ty::Bool)
                }
                BinOp::Contains => {
                    if !allows(left_ty, &[Ty::String, Ty::List, Ty::Null]) {
                        return Err(type_error(
                            "'contains' 的左侧必须是字符串或列表",
                            *line,
                            *col,
                        ));
                    }
                    Ok(Ty::Bool)
                }
                BinOp::StartsWith | BinOp::EndsWith | BinOp::Matches => {
                    if !allows(left_ty, &[Ty::String, Ty::Null]) || !allows(right_ty, &[Ty::String])
                    {
                        return Err(type_error("字符串匹配运算两侧必须是字符串", *line, *col));
                    }
                    Ok(Ty::Bool)
                }
                BinOp::Add => match (left_ty, right_ty) {
                    (Ty::String, _) | (_, Ty::String) => Ok(Ty::String),
                    (Ty::List, Ty::List) => Ok(Ty::List),
                    (Ty::Number, Ty::Number) => Ok(Ty::Number),
                    (Ty::Unknown, _) | (_, Ty::Unknown) => Ok(Ty::Unknown),
                    (Ty::Null, _) | (_, Ty::Null) => Ok(Ty::Unknown),
                    _ => Err(type_error("'+' 的操作数类型不兼容", *line, *col)),
                },
                BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod => {
                    require(left_ty, &[Ty::Number], "算术运算需要数字", *line, *col)?;
                    require(right_ty, &[Ty::Number], "算术运算需要数字", *line, *col)?;
                    if left_ty == Ty::Unknown || right_ty == Ty::Unknown {
                        Ok(Ty::Unknown)
                    } else {
                        Ok(Ty::Number)
                    }
                }
                BinOp::Coalesce => {
                    if left_ty == Ty::Null {
                        Ok(right_ty)
                    } else if left_ty == right_ty {
                        Ok(left_ty)
                    } else {
                        Ok(Ty::Unknown)
                    }
                }
            }
        }
        Expr::Ternary {
            cond,
            then,
            otherwise,
            line,
            col,
        } => {
            let cond_ty = typecheck(cond, env)?;
            require(
                cond_ty,
                &[Ty::Bool],
                "三元表达式条件需要布尔值",
                *line,
                *col,
            )?;
            let then_ty = typecheck(then, env)?;
            let else_ty = typecheck(otherwise, env)?;
            if then_ty == else_ty {
                Ok(then_ty)
            } else {
                Ok(Ty::Unknown)
            }
        }
        Expr::Member {
            base, line, col, ..
        } => {
            let base_ty = typecheck(base, env)?;
            if allows(base_ty, &[Ty::Map, Ty::Null]) {
                Ok(Ty::Unknown)
            } else {
                Err(type_error(
                    format!("无法从 {} 读取字段", ty_name(base_ty)),
                    *line,
                    *col,
                ))
            }
        }
        Expr::Index {
            base,
            index,
            line,
            col,
            ..
        } => {
            let base_ty = typecheck(base, env)?;
            if !allows(base_ty, &[Ty::List, Ty::Map, Ty::String, Ty::Null]) {
                return Err(type_error(
                    format!("无法从 {} 读取下标", ty_name(base_ty)),
                    *line,
                    *col,
                ));
            }
            typecheck(index, env)?;
            Ok(Ty::Unknown)
        }
        Expr::Call {
            name,
            args,
            line,
            col,
        } => {
            let (min, max) =
                builtins::arity(name).ok_or_else(|| unknown_function(name, *line, *col))?;
            if args.len() < min || args.len() > max {
                return Err(type_error(format!("函数 {name} 参数个数不对"), *line, *col));
            }
            for arg in args {
                typecheck(arg, env)?;
            }
            Ok(builtin_return_ty(name))
        }
    }
}

fn builtin_return_ty(name: &str) -> Ty {
    match name {
        "contains" | "in" | "remoteFileExists" | "hasPrefix" | "hasSuffix" => Ty::Bool,
        "len" | "int" | "float" => Ty::Number,
        "lines" | "split" => Ty::List,
        "runRemote" | "upper" | "lower" | "trim" | "string" => Ty::String,
        _ => Ty::Unknown,
    }
}

fn ty_name(ty: Ty) -> &'static str {
    match ty {
        Ty::Bool => "bool",
        Ty::Number => "number",
        Ty::String => "string",
        Ty::List => "list",
        Ty::Map => "map",
        Ty::Null => "nil",
        Ty::Unknown => "unknown",
    }
}

fn require(actual: Ty, allowed: &[Ty], what: &str, line: u32, col: u32) -> Result<()> {
    if allows(actual, allowed) {
        Ok(())
    } else {
        Err(type_error(
            format!("{what}，得到 {}", ty_name(actual)),
            line,
            col,
        ))
    }
}

/// Check `expr`, retrying with `""` then `false` fills when `strict` is off.
///
/// Filled keys stay in `env` on success (the evaluator reads values from it),
/// and are removed again when every attempt fails.
pub fn typecheck_with_fill(
    expr: &Expr,
    env: &mut BTreeMap<String, Value>,
    strict: bool,
) -> Result<()> {
    match typecheck(expr, env) {
        Ok(_) => return Ok(()),
        Err(error) => {
            if strict {
                return Err(error);
            }
        }
    }

    let mut first_error: Option<EngineError> = None;
    for pass in 0..2 {
        let fill = if pass == 0 {
            Value::String(String::new())
        } else {
            Value::Bool(false)
        };
        match typecheck_filling(expr, env, &fill) {
            Ok(()) => return Ok(()),
            Err(error) => {
                if pass == 0 {
                    first_error = Some(error);
                }
            }
        }
    }
    Err(first_error.unwrap_or_else(|| EngineError::new("表达式编译失败")))
}

fn typecheck_filling(expr: &Expr, env: &mut BTreeMap<String, Value>, fill: &Value) -> Result<()> {
    let mut filled: Vec<String> = Vec::new();
    loop {
        if filled.len() >= MAX_UNDEFINED_FILLS {
            let error = typecheck(expr, env).err().unwrap_or_else(|| {
                EngineError::new(format!("表达式补全超过 {MAX_UNDEFINED_FILLS} 轮仍未通过"))
            });
            undo_fills(env, &filled);
            return Err(error);
        }
        match typecheck(expr, env) {
            Ok(_) => return Ok(()),
            Err(error) => {
                let Some(name) = unknown_name_of(&error.0) else {
                    undo_fills(env, &filled);
                    return Err(error);
                };
                if env.contains_key(name) {
                    undo_fills(env, &filled);
                    return Err(error);
                }
                let owned = name.to_owned();
                env.insert(owned.clone(), fill.clone());
                filled.push(owned);
            }
        }
    }
}

fn undo_fills(env: &mut BTreeMap<String, Value>, filled: &[String]) {
    for name in filled {
        env.remove(name);
    }
}

/// Evaluate a checked expression.
pub fn evaluate(expr: &Expr, env: &BTreeMap<String, Value>, host: &dyn ExprHost) -> Result<Value> {
    match expr {
        Expr::Literal(value, _, _) => Ok(value.clone()),
        Expr::Ident { name, line, col } => env
            .get(name)
            .cloned()
            .ok_or_else(|| unknown_name(name, *line, *col)),
        Expr::List(items, _, _) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(evaluate(item, env, host)?);
            }
            Ok(Value::List(out))
        }
        Expr::Map(entries, _, _) => {
            let mut out = BTreeMap::new();
            for (key, value) in entries {
                let key = evaluate(key, env, host)?;
                let value = evaluate(value, env, host)?;
                out.insert(key.to_template_string(), value);
            }
            Ok(Value::Map(out))
        }
        Expr::Unary {
            op,
            expr,
            line,
            col,
        } => {
            let value = evaluate(expr, env, host)?;
            apply_unary(*op, value, *line, *col)
        }
        Expr::Binary {
            op,
            left,
            right,
            line,
            col,
        } => apply_binary_node(*op, left, right, env, host, *line, *col),
        Expr::Ternary {
            cond,
            then,
            otherwise,
            ..
        } => {
            let condition = evaluate(cond, env, host)?;
            if condition.is_truthy() {
                evaluate(then, env, host)
            } else {
                evaluate(otherwise, env, host)
            }
        }
        Expr::Member {
            base,
            name,
            safe,
            line,
            col,
        } => {
            let base = evaluate(base, env, host)?;
            member_of(base, name, *safe, *line, *col)
        }
        Expr::Index {
            base,
            index,
            safe,
            line,
            col,
        } => {
            let base = evaluate(base, env, host)?;
            let index = evaluate(index, env, host)?;
            index_of(base, index, *safe, *line, *col)
        }
        Expr::Call {
            name,
            args,
            line,
            col,
        } => {
            let mut values = Vec::with_capacity(args.len());
            for arg in args {
                values.push(evaluate(arg, env, host)?);
            }
            builtins::call(name, values, host).map_err(|error| eval_error(error.0, *line, *col))
        }
    }
}

fn apply_binary_node(
    op: BinOp,
    left: &Expr,
    right: &Expr,
    env: &BTreeMap<String, Value>,
    host: &dyn ExprHost,
    line: u32,
    col: u32,
) -> Result<Value> {
    match op {
        BinOp::And => {
            let left = evaluate(left, env, host)?;
            if !left.is_truthy() {
                return Ok(Value::Bool(false));
            }
            let right = evaluate(right, env, host)?;
            Ok(Value::Bool(right.is_truthy()))
        }
        BinOp::Or => {
            let left = evaluate(left, env, host)?;
            if left.is_truthy() {
                return Ok(Value::Bool(true));
            }
            let right = evaluate(right, env, host)?;
            Ok(Value::Bool(right.is_truthy()))
        }
        BinOp::Coalesce => {
            let left = evaluate(left, env, host)?;
            if left.is_null() {
                evaluate(right, env, host)
            } else {
                Ok(left)
            }
        }
        _ => {
            let left = evaluate(left, env, host)?;
            let right = evaluate(right, env, host)?;
            apply_binary(op, left, right, line, col)
        }
    }
}

fn apply_unary(op: UnOp, value: Value, line: u32, col: u32) -> Result<Value> {
    match op {
        UnOp::Not => Ok(Value::Bool(!value.is_truthy())),
        UnOp::Pos => match value {
            Value::Int(_) | Value::Float(_) => Ok(value),
            other => Err(type_error(
                format!("一元 '+' 需要数字，得到 {}", other.type_name()),
                line,
                col,
            )),
        },
        UnOp::Neg => match value {
            Value::Int(value) => value
                .checked_neg()
                .map(Value::Int)
                .ok_or_else(|| eval_error("整数取负溢出", line, col)),
            Value::Float(value) => Ok(Value::Float(-value)),
            other => Err(type_error(
                format!("一元 '-' 需要数字，得到 {}", other.type_name()),
                line,
                col,
            )),
        },
    }
}

fn apply_binary(op: BinOp, left: Value, right: Value, line: u32, col: u32) -> Result<Value> {
    match op {
        BinOp::Eq => Ok(Value::Bool(values_equal(&left, &right))),
        BinOp::Ne => Ok(Value::Bool(!values_equal(&left, &right))),
        BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
            let ordering = compare_values(&left, &right).ok_or_else(|| {
                type_error(
                    format!("无法比较 {} 和 {}", left.type_name(), right.type_name()),
                    line,
                    col,
                )
            })?;
            let result = match op {
                BinOp::Lt => ordering == Ordering::Less,
                BinOp::Le => ordering != Ordering::Greater,
                BinOp::Gt => ordering == Ordering::Greater,
                BinOp::Ge => ordering != Ordering::Less,
                _ => unreachable!(),
            };
            Ok(Value::Bool(result))
        }
        BinOp::In => Ok(Value::Bool(in_operator(&left, &right, line, col)?)),
        BinOp::NotIn => Ok(Value::Bool(!in_operator(&left, &right, line, col)?)),
        BinOp::Contains => Ok(Value::Bool(contains_operator(&left, &right, line, col)?)),
        BinOp::StartsWith => Ok(Value::Bool(as_text(&left).starts_with(&as_text(&right)))),
        BinOp::EndsWith => Ok(Value::Bool(as_text(&left).ends_with(&as_text(&right)))),
        BinOp::Matches => {
            let regex = Regex::new(&as_text(&right))
                .map_err(|error| eval_error(format!("非法正则表达式: {error}"), line, col))?;
            Ok(Value::Bool(regex.is_match(&as_text(&left))))
        }
        BinOp::Add => add_values(left, right, line, col),
        BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod => arithmetic(op, left, right, line, col),
        BinOp::And | BinOp::Or | BinOp::Coalesce => {
            unreachable!("short-circuit operators are handled before apply_binary")
        }
    }
}

fn as_text(value: &Value) -> String {
    value.to_template_string()
}

fn in_operator(needle: &Value, haystack: &Value, line: u32, col: u32) -> Result<bool> {
    match haystack {
        Value::List(items) => Ok(items.iter().any(|item| values_equal(item, needle))),
        Value::String(text) => Ok(needle
            .as_str()
            .map(|needle| text.contains(needle))
            .unwrap_or(false)),
        Value::Map(map) => Ok(map.contains_key(&needle.to_template_string())),
        Value::Null => Ok(false),
        other => Err(type_error(
            format!("'in' 的右侧不能是 {}", other.type_name()),
            line,
            col,
        )),
    }
}

fn contains_operator(haystack: &Value, needle: &Value, line: u32, col: u32) -> Result<bool> {
    match haystack {
        Value::String(text) => Ok(text.contains(&as_text(needle))),
        Value::List(items) => Ok(items.iter().any(|item| values_equal(item, needle))),
        Value::Null => Ok(false),
        other => Err(type_error(
            format!("'contains' 的左侧不能是 {}", other.type_name()),
            line,
            col,
        )),
    }
}

fn add_values(left: Value, right: Value, line: u32, col: u32) -> Result<Value> {
    if left.as_str().is_some() || right.as_str().is_some() {
        return Ok(Value::String(format!(
            "{}{}",
            as_text(&left),
            as_text(&right)
        )));
    }
    match (left, right) {
        (Value::List(mut left), Value::List(right)) => {
            left.extend(right);
            Ok(Value::List(left))
        }
        (Value::Int(left), Value::Int(right)) => left
            .checked_add(right)
            .map(Value::Int)
            .ok_or_else(|| eval_error("整数加法溢出", line, col)),
        (Value::Float(left), Value::Float(right)) => Ok(Value::Float(left + right)),
        (Value::Int(left), Value::Float(right)) => Ok(Value::Float(left as f64 + right)),
        (Value::Float(left), Value::Int(right)) => Ok(Value::Float(left + right as f64)),
        (left, right) => Err(type_error(
            format!(
                "'+' 的操作数类型不兼容: {} 和 {}",
                left.type_name(),
                right.type_name()
            ),
            line,
            col,
        )),
    }
}

#[derive(Clone, Copy)]
enum Num {
    Int(i64),
    Float(f64),
}

impl Num {
    fn as_f64(self) -> f64 {
        match self {
            Num::Int(value) => value as f64,
            Num::Float(value) => value,
        }
    }
}

fn number_of(value: &Value) -> Option<Num> {
    match value {
        Value::Int(value) => Some(Num::Int(*value)),
        Value::Float(value) => Some(Num::Float(*value)),
        _ => None,
    }
}

fn arithmetic(op: BinOp, left: Value, right: Value, line: u32, col: u32) -> Result<Value> {
    let left_num = number_of(&left).ok_or_else(|| {
        type_error(
            format!("算术运算需要数字，得到 {}", left.type_name()),
            line,
            col,
        )
    })?;
    let right_num = number_of(&right).ok_or_else(|| {
        type_error(
            format!("算术运算需要数字，得到 {}", right.type_name()),
            line,
            col,
        )
    })?;

    if let (Num::Int(left), Num::Int(right)) = (left_num, right_num) {
        return match op {
            BinOp::Sub => left
                .checked_sub(right)
                .map(Value::Int)
                .ok_or_else(|| eval_error("整数减法溢出", line, col)),
            BinOp::Mul => left
                .checked_mul(right)
                .map(Value::Int)
                .ok_or_else(|| eval_error("整数乘法溢出", line, col)),
            BinOp::Div => {
                if right == 0 {
                    Err(eval_error("除数为零", line, col))
                } else {
                    Ok(Value::Int(left / right))
                }
            }
            BinOp::Mod => {
                if right == 0 {
                    Err(eval_error("取模的除数为零", line, col))
                } else {
                    Ok(Value::Int(left % right))
                }
            }
            _ => unreachable!("only arithmetic ops reach arithmetic()"),
        };
    }

    let left = left_num.as_f64();
    let right = right_num.as_f64();
    match op {
        BinOp::Sub => Ok(Value::Float(left - right)),
        BinOp::Mul => Ok(Value::Float(left * right)),
        BinOp::Div => {
            if right == 0.0 {
                Err(eval_error("除数为零", line, col))
            } else {
                Ok(Value::Float(left / right))
            }
        }
        BinOp::Mod => {
            if right == 0.0 {
                Err(eval_error("取模的除数为零", line, col))
            } else {
                Ok(Value::Float(left % right))
            }
        }
        _ => unreachable!("only arithmetic ops reach arithmetic()"),
    }
}

fn compare_values(left: &Value, right: &Value) -> Option<Ordering> {
    match (left, right) {
        (Value::String(left), Value::String(right)) => Some(left.cmp(right)),
        _ => {
            let left = number_of(left)?;
            let right = number_of(right)?;
            match (left, right) {
                (Num::Int(left), Num::Int(right)) => Some(left.cmp(&right)),
                (left, right) => left.as_f64().partial_cmp(&right.as_f64()),
            }
        }
    }
}

/// Equality with cross int/float numeric comparison and deep containers.
pub(crate) fn values_equal(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Null, Value::Null) => true,
        (Value::Bool(left), Value::Bool(right)) => left == right,
        (Value::Int(left), Value::Int(right)) => left == right,
        (Value::Float(left), Value::Float(right)) => left == right,
        (Value::Int(left), Value::Float(right)) => (*left as f64) == *right,
        (Value::Float(left), Value::Int(right)) => *left == (*right as f64),
        (Value::String(left), Value::String(right)) => left == right,
        (Value::List(left), Value::List(right)) => {
            left.len() == right.len()
                && left
                    .iter()
                    .zip(right.iter())
                    .all(|(left, right)| values_equal(left, right))
        }
        (Value::Map(left), Value::Map(right)) => {
            left.len() == right.len()
                && left.iter().all(|(key, value)| {
                    right
                        .get(key)
                        .map(|other| values_equal(value, other))
                        .unwrap_or(false)
                })
        }
        _ => false,
    }
}

fn member_of(base: Value, name: &str, safe: bool, line: u32, col: u32) -> Result<Value> {
    match base {
        Value::Map(map) => Ok(map.get(name).cloned().unwrap_or(Value::Null)),
        Value::Null => Ok(Value::Null),
        other => {
            if safe {
                Ok(Value::Null)
            } else {
                Err(type_error(
                    format!("无法从 {} 读取字段 {name}", other.type_name()),
                    line,
                    col,
                ))
            }
        }
    }
}

fn index_of(base: Value, index: Value, safe: bool, line: u32, col: u32) -> Result<Value> {
    match base {
        Value::List(items) => {
            let Some(index) = index.as_i64() else {
                return Err(type_error("列表下标必须是整数", line, col));
            };
            let index = if index < 0 {
                items.len() as i64 + index
            } else {
                index
            };
            if index < 0 || index as usize >= items.len() {
                Ok(Value::Null)
            } else {
                Ok(items[index as usize].clone())
            }
        }
        Value::Map(map) => Ok(map
            .get(&index.to_template_string())
            .cloned()
            .unwrap_or(Value::Null)),
        Value::String(text) => {
            let Some(index) = index.as_i64() else {
                return Err(type_error("字符串下标必须是整数", line, col));
            };
            let chars: Vec<char> = text.chars().collect();
            let index = if index < 0 {
                chars.len() as i64 + index
            } else {
                index
            };
            if index < 0 || index as usize >= chars.len() {
                Ok(Value::Null)
            } else {
                Ok(Value::String(chars[index as usize].to_string()))
            }
        }
        Value::Null => Ok(Value::Null),
        other => {
            if safe {
                Ok(Value::Null)
            } else {
                Err(type_error(
                    format!("无法从 {} 读取下标", other.type_name()),
                    line,
                    col,
                ))
            }
        }
    }
}
