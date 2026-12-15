//! AST evaluation with Go `text/template` `missingkey=error` semantics.

use std::collections::BTreeMap;
use std::fmt;

use crate::value::Value;

use super::funcs;
use super::parser::{Command, Node, Pipe, Term};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EvalError {
    /// A map key was absent. `key` is the key that could not be resolved,
    /// matching Go's `map has no entry for key "x"`; `path` is the full field
    /// path relative to the value being resolved, used to fill nested keys in
    /// non-strict mode.
    MissingKey {
        key: String,
        path: Vec<String>,
    },
    Message(String),
}

impl EvalError {
    fn message(message: impl Into<String>) -> Self {
        EvalError::Message(message.into())
    }
}

impl fmt::Display for EvalError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EvalError::MissingKey { key, .. } => {
                write!(formatter, "map has no entry for key \"{key}\"")
            }
            EvalError::Message(message) => formatter.write_str(message),
        }
    }
}

/// Execute a parsed template against `root`, appending to `out`.
pub fn execute(nodes: &[Node], root: &Value, out: &mut String) -> Result<(), EvalError> {
    let vars = BTreeMap::new();
    exec_list(nodes, root, root, &vars, out)
}

fn exec_list(
    nodes: &[Node],
    root: &Value,
    dot: &Value,
    vars: &BTreeMap<String, Value>,
    out: &mut String,
) -> Result<(), EvalError> {
    for node in nodes {
        match node {
            Node::Text(text) => out.push_str(text),
            Node::Action(pipe) => {
                let value = eval_pipe(pipe, root, dot, vars)?;
                out.push_str(&value.to_template_string());
            }
            Node::If {
                pipe,
                list,
                else_list,
            } => {
                let value = eval_pipe(pipe, root, dot, vars)?;
                if value.is_truthy() {
                    exec_list(list, root, dot, vars, out)?;
                } else {
                    exec_list(else_list, root, dot, vars, out)?;
                }
            }
            Node::Range {
                pipe,
                list,
                else_list,
            } => {
                let value = eval_pipe(pipe, root, dot, vars)?;
                match value {
                    Value::List(items) if items.is_empty() => {
                        exec_list(else_list, root, dot, vars, out)?;
                    }
                    Value::List(items) => {
                        for item in items {
                            exec_list(list, root, &item, vars, out)?;
                        }
                    }
                    Value::Map(map) if map.is_empty() => {
                        exec_list(else_list, root, dot, vars, out)?;
                    }
                    Value::Map(map) => {
                        for item in map.values() {
                            exec_list(list, root, item, vars, out)?;
                        }
                    }
                    Value::Null => exec_list(else_list, root, dot, vars, out)?,
                    other => {
                        return Err(EvalError::message(format!(
                            "range can't iterate over {}",
                            other.to_go_string()
                        )));
                    }
                }
            }
            Node::With {
                pipe,
                list,
                else_list,
            } => {
                let value = eval_pipe(pipe, root, dot, vars)?;
                if value.is_truthy() {
                    exec_list(list, root, &value, vars, out)?;
                } else {
                    exec_list(else_list, root, dot, vars, out)?;
                }
            }
        }
    }
    Ok(())
}

fn eval_pipe(
    pipe: &Pipe,
    root: &Value,
    dot: &Value,
    vars: &BTreeMap<String, Value>,
) -> Result<Value, EvalError> {
    let mut piped: Option<Value> = None;
    for command in &pipe.cmds {
        piped = Some(eval_command(command, root, dot, vars, piped)?);
    }
    piped.ok_or_else(|| EvalError::message("empty pipeline"))
}

fn eval_command(
    command: &Command,
    root: &Value,
    dot: &Value,
    vars: &BTreeMap<String, Value>,
    piped: Option<Value>,
) -> Result<Value, EvalError> {
    match &command.args[0] {
        Term::Ident(name) if name == "and" || name == "or" => {
            // Go short-circuits `and`/`or`: evaluate left to right and return
            // as soon as the result is determined.
            let is_and = name == "and";
            let mut last: Option<Value> = None;
            for term in &command.args[1..] {
                let value = eval_term(term, root, dot, vars)?;
                if value.is_truthy() != is_and {
                    return Ok(value);
                }
                last = Some(value);
            }
            if let Some(value) = piped {
                if value.is_truthy() != is_and {
                    return Ok(value);
                }
                last = Some(value);
            }
            last.ok_or_else(|| {
                EvalError::message(format!(
                    "wrong number of args for {name}: want at least 1, got 0"
                ))
            })
        }
        Term::Ident(name) => {
            let mut args = Vec::with_capacity(command.args.len());
            for term in &command.args[1..] {
                args.push(eval_term(term, root, dot, vars)?);
            }
            if let Some(value) = piped {
                args.push(value);
            }
            funcs::call(name, &args).map_err(EvalError::Message)
        }
        term => {
            if command.args.len() != 1 {
                return Err(EvalError::message("can't give argument to non-function"));
            }
            if piped.is_some() {
                return Err(EvalError::message(
                    "can't give argument to non-function in pipeline",
                ));
            }
            eval_term(term, root, dot, vars)
        }
    }
}

fn eval_term(
    term: &Term,
    root: &Value,
    dot: &Value,
    vars: &BTreeMap<String, Value>,
) -> Result<Value, EvalError> {
    match term {
        Term::String(value) => Ok(Value::String(value.clone())),
        Term::Int(value) => Ok(Value::Int(*value)),
        Term::Float(value) => Ok(Value::Float(*value)),
        Term::Bool(value) => Ok(Value::Bool(*value)),
        Term::Nil => Ok(Value::Null),
        Term::Field(path) => resolve_from(dot, path),
        Term::Root(path) => resolve_from(root, path),
        Term::Var(name, path) => {
            let base = vars
                .get(name)
                .ok_or_else(|| EvalError::message(format!("undefined variable \"${name}\"")))?;
            resolve_from(base, path)
        }
        Term::Ident(name) => funcs::call(name, &[]).map_err(EvalError::Message),
        Term::Pipe(pipe) => eval_pipe(pipe, root, dot, vars),
    }
}

fn resolve_from(base: &Value, path: &[String]) -> Result<Value, EvalError> {
    if path.is_empty() {
        return Ok(base.clone());
    }
    let mut current = base;
    for key in path {
        match current {
            Value::Map(map) => match map.get(key) {
                Some(value) => current = value,
                None => {
                    return Err(EvalError::MissingKey {
                        key: key.clone(),
                        path: path.to_vec(),
                    });
                }
            },
            Value::Null => {
                return Err(EvalError::message(format!(
                    "nil pointer evaluating field \"{key}\""
                )));
            }
            other => {
                return Err(EvalError::message(format!(
                    "can't evaluate field \"{key}\" in type {}",
                    other.type_name()
                )));
            }
        }
    }
    Ok(current.clone())
}
