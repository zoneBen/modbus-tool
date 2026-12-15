//! Go `text/template` compatible rendering for sshtool task scripts.
//!
//! Supports the dollar (`${ ... }`) and Go (`{{ ... }}`) delimiter modes,
//! control structures, pipelines, the sshtool FuncMap, and `missingkey=error`
//! semantics with empty-string filling in non-strict mode.

mod eval;
mod funcs;
mod lexer;
mod parser;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};

use crate::error::{EngineError, Result};
use crate::value::Value;

use eval::EvalError;
use parser::{Node, Pipe, Term};

const ESCAPE_SENTINEL: &str = "\u{0}SSHTOOL_ESC_DOLLAR\u{0}";
const MAX_ATTEMPTS: usize = 50;

/// Render `input` against `data`.
///
/// `strict` mirrors the sshtool flag: when true a missing map key is an error;
/// when false the key is filled with the empty string and rendering is retried.
/// An empty `left_delim` selects the default dollar delimiters.
pub fn render_template(
    input: &str,
    data: &BTreeMap<String, Value>,
    strict: bool,
    left_delim: &str,
    right_delim: &str,
) -> Result<String> {
    let (left, right) = if left_delim.is_empty() {
        ("${", "}")
    } else {
        (left_delim, right_delim)
    };
    let is_dollar = left == "${" && right == "}";

    let escaped = if is_dollar {
        input.replace("$${", ESCAPE_SENTINEL)
    } else {
        input.to_owned()
    };

    let tokens = lexer::tokenize(&escaped, left, right)
        .map_err(|error| EngineError::new(format!("模板语法错误 '{input}': {error}")))?;
    let nodes = parser::parse(tokens)
        .map_err(|error| EngineError::new(format!("模板语法错误 '{input}': {error}")))?;

    reject_composite_interpolation(&nodes, data)?;

    if strict {
        let rendered = render_nodes(&nodes, data)
            .map_err(|error| EngineError::new(format!("模板执行失败: {error}")))?;
        return Ok(unescape(rendered, is_dollar));
    }

    let mut vars = data.clone();
    for _ in 0..MAX_ATTEMPTS {
        match render_nodes(&nodes, &vars) {
            Ok(rendered) => return Ok(unescape(rendered, is_dollar)),
            Err(EvalError::MissingKey { path, .. }) => set_missing(&mut vars, &path),
            Err(EvalError::Message(message)) => {
                return Err(EngineError::new(format!("模板执行失败: {message}")));
            }
        }
    }
    Err(EngineError::new("模板执行失败: 超过最大尝试次数"))
}

/// Return every field path referenced by the template, first-seen order.
///
/// Parse errors yield an empty vector, matching the Go helper.
pub fn template_var_refs(input: &str, left_delim: &str, right_delim: &str) -> Vec<String> {
    let (left, right) = if left_delim.is_empty() {
        ("${", "}")
    } else {
        (left_delim, right_delim)
    };
    let Ok(tokens) = lexer::tokenize(input, left, right) else {
        return Vec::new();
    };
    let Ok(nodes) = parser::parse(tokens) else {
        return Vec::new();
    };
    let mut refs = Vec::new();
    let mut seen = BTreeSet::new();
    collect_refs(&nodes, &mut refs, &mut seen);
    refs
}

fn unescape(rendered: String, is_dollar: bool) -> String {
    if is_dollar {
        rendered.replace(ESCAPE_SENTINEL, "${")
    } else {
        rendered
    }
}

fn render_nodes(
    nodes: &[Node],
    data: &BTreeMap<String, Value>,
) -> std::result::Result<String, EvalError> {
    let root = Value::Map(data.clone());
    let mut output = String::new();
    eval::execute(nodes, &root, &mut output)?;
    Ok(output)
}

/// Insert an empty string for a missing key, descending into nested maps.
fn set_missing(map: &mut BTreeMap<String, Value>, path: &[String]) {
    let Some((key, rest)) = path.split_first() else {
        return;
    };
    if rest.is_empty() {
        map.insert(key.clone(), Value::String(String::new()));
        return;
    }
    let mut child = map
        .remove(key)
        .unwrap_or_else(|| Value::Map(BTreeMap::new()));
    if !matches!(child, Value::Map(_)) {
        child = Value::Map(BTreeMap::new());
    }
    if let Value::Map(inner) = &mut child {
        set_missing(inner, rest);
    }
    map.insert(key.clone(), child);
}

/// Reject `${.env}` style direct interpolation of maps and lists.
fn reject_composite_interpolation(nodes: &[Node], data: &BTreeMap<String, Value>) -> Result<()> {
    let mut paths = Vec::new();
    collect_bare_field_refs(nodes, &mut paths);
    let mut seen = BTreeSet::new();
    for path in paths {
        let joined = path.join(".");
        if !seen.insert(joined.clone()) {
            continue;
        }
        let Some(value) = resolve_data_path(data, &path) else {
            continue;
        };
        if !value.is_composite() {
            continue;
        }
        let kind = match value {
            Value::List(_) => "列表",
            _ => "映射",
        };
        return Err(EngineError::new(format!(
            "模板把 '{joined}' 整个插进了字符串，而它是{kind}（渲染出来是 {}）：\
             复合值只能取字段（.{joined}.<字段名>）或遍历（range .{joined}），\
             确实要这个形式请写成 printf \"%v\" .{joined}",
            value.to_go_string()
        )));
    }
    Ok(())
}

fn collect_bare_field_refs(nodes: &[Node], out: &mut Vec<Vec<String>>) {
    for node in nodes {
        match node {
            Node::Text(_) => {}
            Node::Action(pipe) => {
                if pipe.cmds.len() == 1
                    && pipe.cmds[0].args.len() == 1
                    && let Term::Field(path) = &pipe.cmds[0].args[0]
                    && !path.is_empty()
                {
                    out.push(path.clone());
                }
            }
            Node::If {
                list, else_list, ..
            }
            | Node::Range {
                list, else_list, ..
            }
            | Node::With {
                list, else_list, ..
            } => {
                collect_bare_field_refs(list, out);
                collect_bare_field_refs(else_list, out);
            }
        }
    }
}

fn resolve_data_path<'a>(data: &'a BTreeMap<String, Value>, path: &[String]) -> Option<&'a Value> {
    let (first, rest) = path.split_first()?;
    let mut current = data.get(first)?;
    for key in rest {
        current = current.get(key)?;
    }
    Some(current)
}

fn collect_refs(nodes: &[Node], out: &mut Vec<String>, seen: &mut BTreeSet<String>) {
    for node in nodes {
        match node {
            Node::Text(_) => {}
            Node::Action(pipe) => collect_pipe_refs(pipe, out, seen),
            Node::If {
                pipe,
                list,
                else_list,
            }
            | Node::Range {
                pipe,
                list,
                else_list,
            }
            | Node::With {
                pipe,
                list,
                else_list,
            } => {
                collect_pipe_refs(pipe, out, seen);
                collect_refs(list, out, seen);
                collect_refs(else_list, out, seen);
            }
        }
    }
}

fn collect_pipe_refs(pipe: &Pipe, out: &mut Vec<String>, seen: &mut BTreeSet<String>) {
    for command in &pipe.cmds {
        for term in &command.args {
            collect_term_refs(term, out, seen);
        }
    }
}

fn collect_term_refs(term: &Term, out: &mut Vec<String>, seen: &mut BTreeSet<String>) {
    match term {
        Term::Field(path) => {
            if !path.is_empty() {
                let joined = path.join(".");
                if seen.insert(joined.clone()) {
                    out.push(joined);
                }
            }
        }
        Term::Pipe(pipe) => collect_pipe_refs(pipe, out, seen),
        _ => {}
    }
}
