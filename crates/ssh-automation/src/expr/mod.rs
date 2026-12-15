//! expr-lang-compatible expression sub-engine.
//!
//! Expressions are used by sshtool for task `condition`, `until`,
//! `changed_when`, `failed_when`, `assert.that` and `loop` sources.

mod builtins;
mod eval;
mod lexer;
mod parser;

use std::collections::BTreeMap;

use crate::error::{EngineError, Result};
use crate::value::Value;

/// Host callbacks used by expressions (`runRemote`, `remoteFileExists`).
pub trait ExprHost {
    fn remote_file_exists(&self, path: &str) -> bool;
    fn run_remote(&self, command: &str) -> String;
}

pub struct NoopHost;

impl ExprHost for NoopHost {
    fn remote_file_exists(&self, _path: &str) -> bool {
        false
    }

    fn run_remote(&self, _command: &str) -> String {
        String::new()
    }
}

/// Compile and evaluate a boolean expression.
///
/// When `strict` is false, unknown names are filled with `""` (matching the
/// `${.x}` template semantics) and, if that fails for boolean positions, with
/// `false`. Failed fills are removed from `env` again.
pub fn eval_bool(
    source: &str,
    env: &mut BTreeMap<String, Value>,
    strict: bool,
    host: &dyn ExprHost,
) -> Result<bool> {
    let expr = parser::parse(source)?;
    eval::typecheck_with_fill(&expr, env, strict)?;
    let value = eval::evaluate(&expr, env, host)?;
    match value {
        Value::Bool(value) => Ok(value),
        other => Err(EngineError::new(format!(
            "求值为 {}({})，不是布尔值 (not boolean)；条件要写成比较式，例如 '某变量 == \"yes\"'",
            other.type_name(),
            other.to_go_string()
        ))),
    }
}

/// Compile and evaluate a general expression (used by `loop`).
pub fn eval_any(
    source: &str,
    env: &mut BTreeMap<String, Value>,
    strict: bool,
    host: &dyn ExprHost,
) -> Result<Value> {
    let expr = parser::parse(source)?;
    eval::typecheck_with_fill(&expr, env, strict)?;
    eval::evaluate(&expr, env, host)
}

/// Parse-only validation: catches syntax errors without requiring a env.
pub fn validate_syntax(source: &str) -> Result<()> {
    parser::parse(source).map(|_| ())
}

/// Identifiers referenced by the expression, in first-seen order, deduplicated.
///
/// Returns an empty list when the expression cannot be parsed; callers use this
/// only for diagnostics.
pub fn names(source: &str) -> Vec<String> {
    match parser::parse(source) {
        Ok(expr) => parser::collect_names(&expr),
        Err(_) => Vec::new(),
    }
}

const MAX_SNAPSHOT: usize = 6;

/// Render up to six referenced variables as `name="value" name2=42`.
///
/// Non-scalar values are skipped (a list/map dump rarely explains a condition)
/// and undefined names are marked `<未定义>`.
pub fn snapshot(env: &BTreeMap<String, Value>, names: &[String]) -> String {
    let mut parts: Vec<String> = Vec::new();
    for name in names {
        if parts.len() >= MAX_SNAPSHOT {
            parts.push("…".to_owned());
            break;
        }
        match env.get(name) {
            None => parts.push(format!("{name}=<未定义>")),
            Some(value) => {
                if let Some(text) = format_scalar(value) {
                    parts.push(format!("{name}={text}"));
                }
            }
        }
    }
    parts.join(" ")
}

fn format_scalar(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(go_quote(text)),
        Value::Bool(value) => Some(value.to_string()),
        Value::Int(value) => Some(value.to_string()),
        Value::Float(value) => Some(Value::Float(*value).to_template_string()),
        Value::Null => Some("<nil>".to_owned()),
        Value::List(_) | Value::Map(_) => None,
    }
}

fn go_quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\0' => out.push_str("\\0"),
            ch if ch.is_control() => out.push_str(&format!("\\u{:04x}", ch as u32)),
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeHost {
        files: Vec<String>,
        commands: BTreeMap<String, String>,
    }

    impl FakeHost {
        fn new() -> Self {
            let mut commands = BTreeMap::new();
            commands.insert(
                "systemctl is-active nginx".to_owned(),
                "active\n".to_owned(),
            );
            commands.insert("uname -m".to_owned(), "aarch64\n".to_owned());
            Self {
                files: vec!["/root/ttt2333.txt".to_owned()],
                commands,
            }
        }
    }

    impl ExprHost for FakeHost {
        fn remote_file_exists(&self, path: &str) -> bool {
            self.files.iter().any(|file| file == path)
        }

        fn run_remote(&self, command: &str) -> String {
            self.commands.get(command).cloned().unwrap_or_default()
        }
    }

    fn empty_env() -> BTreeMap<String, Value> {
        BTreeMap::new()
    }

    fn env(pairs: &[(&str, Value)]) -> BTreeMap<String, Value> {
        let mut map = BTreeMap::new();
        for (key, value) in pairs {
            map.insert((*key).to_owned(), value.clone());
        }
        map
    }

    fn eval_with(source: &str, pairs: &[(&str, Value)]) -> Result<bool> {
        let mut env = env(pairs);
        eval_bool(source, &mut env, false, &NoopHost)
    }

    fn eval_any_with(source: &str, pairs: &[(&str, Value)]) -> Result<Value> {
        let mut env = env(pairs);
        eval_any(source, &mut env, false, &NoopHost)
    }

    // --- ported from sshtool/expr/eval_test.go -----------------------------

    #[test]
    fn eval_bool_undefined_variable_is_empty_string() {
        assert!(!eval_with("confirm == 'yes'", &[]).unwrap());
        assert!(eval_with("confirm != 'yes'", &[]).unwrap());
        assert!(eval_with("mode == ''", &[]).unwrap());
        assert!(!eval_with("a && b", &[]).unwrap());
        assert!(
            eval_with(
                "confirm == 'yes'",
                &[("confirm", Value::String("yes".to_owned()))]
            )
            .unwrap()
        );
        assert!(
            !eval_with(
                "confirm == 'yes'",
                &[("other", Value::String("x".to_owned()))]
            )
            .unwrap()
        );
    }

    #[test]
    fn eval_bool_fills_env_so_run_can_read_it() {
        let mut env = empty_env();
        eval_bool("later == ''", &mut env, false, &NoopHost).unwrap();
        assert_eq!(env.get("later"), Some(&Value::String(String::new())));
    }

    #[test]
    fn eval_bool_undefined_bool_operands() {
        assert!(!eval_with("a && b", &[]).unwrap());
        assert!(!eval_with("a || b", &[]).unwrap());
        assert!(eval_with("!a", &[]).unwrap());
        assert!(!eval_with("a && b", &[]).unwrap());

        // Boolean positions must fall back to the `false` fill.
        let mut env = empty_env();
        eval_bool("a && b", &mut env, false, &NoopHost).unwrap();
        assert_eq!(env.get("a"), Some(&Value::Bool(false)));
        assert_eq!(env.get("b"), Some(&Value::Bool(false)));
    }

    #[test]
    fn eval_bool_failed_compile_leaves_no_phantom_vars() {
        let mut env = env(&[("mem_percent", Value::Float(74.0))]);
        assert!(eval_bool("typo_name()", &mut env, false, &NoopHost).is_err());
        assert!(!env.contains_key("typo_name"), "env = {env:?}");
    }

    #[test]
    fn eval_bool_strict_undefined_variable_error() {
        let mut env = empty_env();
        let error = eval_bool("confirm == 'yes'", &mut env, true, &NoopHost).unwrap_err();
        assert!(error.0.contains("confirm"), "{error}");
        assert!(env.is_empty());
    }

    #[test]
    fn eval_bool_non_boolean_result_error() {
        for (source, pairs) in [
            ("mem_percent", vec![("mem_percent", Value::Float(74.0))]),
            (
                "hostname",
                vec![("hostname", Value::String("web01".to_owned()))],
            ),
            ("is_installed", vec![]),
        ] {
            let mut env = env(&pairs);
            let error = eval_bool(source, &mut env, false, &NoopHost).unwrap_err();
            assert!(error.0.contains("不是布尔值"), "source {source:?}: {error}");
        }
    }

    #[test]
    fn eval_bool_undefined_function_error() {
        let mut env = empty_env();
        assert!(eval_bool("noSuchFunc(1)", &mut env, false, &NoopHost).is_err());
        assert!(env.is_empty());
    }

    #[test]
    fn eval_bool_typed_comparisons() {
        let env = env(&[
            ("disk_percent", Value::Float(74.0)),
            ("host_code", Value::String("888888".to_owned())),
        ]);
        for (source, want) in [
            ("disk_percent > 80", false),
            ("disk_percent > 50 && host_code == \"888888\"", true),
            ("host_code in [\"888888\", \"999999\"]", true),
            ("result contains \"ok\"", false),
        ] {
            let mut local = env.clone();
            let got = eval_bool(source, &mut local, false, &NoopHost).unwrap();
            assert_eq!(got, want, "source {source:?}");
        }
    }

    #[test]
    fn names_ordered_and_deduped() {
        let got = names("run_mode == \"install\" && host_code == \"x\" && run_mode != \"\"");
        assert_eq!(got, vec!["run_mode", "host_code"]);
    }

    #[test]
    fn names_unparseable_returns_empty() {
        assert!(names("&&&").is_empty());
    }

    #[test]
    fn names_skips_function_callees() {
        assert!(names("runRemote('x') == 'y'").is_empty());
        assert_eq!(names("runRemote(cmd) == 'y'"), vec!["cmd"]);
    }

    #[test]
    fn snapshot_renders_scalars_and_skips_composites() {
        let env = env(&[
            ("run_mode", Value::String("uninstall".to_owned())),
            ("disk", Value::Float(74.0)),
            ("stale", Value::Bool(true)),
            ("nothing", Value::Null),
            (
                "remoteList",
                Value::List(vec![Value::String("a".to_owned())]),
            ),
        ]);
        let got = snapshot(
            &env,
            &[
                "run_mode".to_owned(),
                "disk".to_owned(),
                "stale".to_owned(),
                "nothing".to_owned(),
                "remoteList".to_owned(),
            ],
        );
        for want in [
            r#"run_mode="uninstall""#,
            "disk=74",
            "stale=true",
            "nothing=<nil>",
        ] {
            assert!(got.contains(want), "snapshot {got:?} missing {want:?}");
        }
        assert!(!got.contains("remoteList"), "{got}");
    }

    #[test]
    fn snapshot_undefined_and_capped() {
        let got = snapshot(&empty_env(), &["missing".to_owned()]);
        assert!(got.contains("missing=<未定义>"), "{got}");

        let names: Vec<String> = ["a", "b", "c", "d", "e", "f", "g", "h"]
            .iter()
            .map(|name| (*name).to_owned())
            .collect();
        let mut env = BTreeMap::new();
        for name in &names {
            env.insert(name.clone(), Value::String("x".to_owned()));
        }
        let got = snapshot(&env, &names);
        assert!(got.matches('=').count() <= MAX_SNAPSHOT, "{got}");
    }

    // --- additional coverage ----------------------------------------------

    #[test]
    fn arithmetic_and_comparison() {
        assert_eq!(eval_any_with("1 + 2 * 3", &[]).unwrap(), Value::Int(7));
        assert_eq!(eval_any_with("(1 + 2) * 3", &[]).unwrap(), Value::Int(9));
        assert_eq!(eval_any_with("10 % 3", &[]).unwrap(), Value::Int(1));
        assert_eq!(eval_any_with("-3 + 5", &[]).unwrap(), Value::Int(2));
        assert_eq!(eval_any_with("1.5 + 2", &[]).unwrap(), Value::Float(3.5));
        assert_eq!(eval_any_with("1 + 2.5", &[]).unwrap(), Value::Float(3.5));

        assert!(eval_with("2 < 3", &[]).unwrap());
        assert!(eval_with("2.5 > 2", &[]).unwrap());
        assert!(eval_with("'abc' < 'abd'", &[]).unwrap());
        assert!(eval_with("1 == 1.0", &[]).unwrap());
        assert!(eval_with("'a' == \"a\"", &[]).unwrap());
        assert!(eval_with("nil == nil", &[]).unwrap());
        assert!(eval_with("nil != 0", &[]).unwrap());
    }

    #[test]
    fn and_or_not() {
        assert!(!eval_with("true and false", &[]).unwrap());
        assert!(eval_with("true or false", &[]).unwrap());
        assert!(eval_with("!false", &[]).unwrap());
        assert!(!eval_with("not true", &[]).unwrap());
        assert!(eval_with("true && !false", &[]).unwrap());
        assert!(eval_with("false || true", &[]).unwrap());
    }

    #[test]
    fn contains_in_and_matches() {
        assert!(eval_with("\"hello\" contains \"ell\"", &[]).unwrap());
        assert!(!eval_with("\"hello\" contains \"xyz\"", &[]).unwrap());
        assert!(eval_with("\"hello\" startsWith \"he\"", &[]).unwrap());
        assert!(eval_with("\"hello\" endsWith \"lo\"", &[]).unwrap());
        assert!(eval_with("2 in [1, 2, 3]", &[]).unwrap());
        assert!(eval_with("4 not in [1, 2, 3]", &[]).unwrap());
        assert!(eval_with("\"a\" in {\"a\": 1}", &[]).unwrap());
        assert!(eval_with("\"abc123\" matches \"^[a-z]+[0-9]+$\"", &[]).unwrap());
        assert!(!eval_with("\"abc\" matches \"^[0-9]+$\"", &[]).unwrap());
    }

    #[test]
    fn len_lines_and_split() {
        assert_eq!(eval_any_with("len('hello')", &[]).unwrap(), Value::Int(5));
        assert_eq!(eval_any_with("len([1, 2, 3])", &[]).unwrap(), Value::Int(3));
        assert_eq!(eval_any_with("len(42)", &[]).unwrap(), Value::Int(0));

        let lines = eval_any_with("lines('a\\nb\\n')", &[]).unwrap();
        assert_eq!(
            lines,
            Value::List(vec![
                Value::String("a".to_owned()),
                Value::String("b".to_owned())
            ])
        );
        assert_eq!(
            eval_any_with("lines('')", &[]).unwrap(),
            Value::List(Vec::new())
        );
        let crlf = eval_any_with("lines('a\\r\\nb')", &[]).unwrap();
        assert_eq!(
            crlf,
            Value::List(vec![
                Value::String("a".to_owned()),
                Value::String("b".to_owned())
            ])
        );

        let parts = eval_any_with("split(',', 'a,b,c')", &[]).unwrap();
        assert_eq!(
            parts,
            Value::List(vec![
                Value::String("a".to_owned()),
                Value::String("b".to_owned()),
                Value::String("c".to_owned())
            ])
        );
        assert_eq!(
            eval_any_with("split(',', '')", &[]).unwrap(),
            Value::List(Vec::new())
        );
    }

    #[test]
    fn remote_host_functions() {
        let host = FakeHost::new();
        let mut env = empty_env();
        assert!(
            eval_bool(
                "remoteFileExists('/root/ttt2333.txt')",
                &mut env,
                false,
                &host
            )
            .unwrap()
        );
        assert!(!eval_bool("remoteFileExists('/nope')", &mut env, false, &host).unwrap());
        assert!(
            eval_bool(
                "runRemote('systemctl is-active nginx') == 'active'",
                &mut env,
                false,
                &host
            )
            .unwrap()
        );
        assert_eq!(
            eval_any("runRemote('uname -m')", &mut env, false, &host).unwrap(),
            Value::String("aarch64".to_owned())
        );
    }

    #[test]
    fn undefined_fill_uses_false_for_boolean_positions() {
        let mut env = empty_env();
        assert!(eval_bool("!a", &mut env, false, &NoopHost).unwrap());
        assert_eq!(env.get("a"), Some(&Value::Bool(false)));

        let mut env = empty_env();
        assert_eq!(
            eval_any("missing", &mut env, false, &NoopHost).unwrap(),
            Value::String(String::new())
        );
        assert_eq!(env.get("missing"), Some(&Value::String(String::new())));
    }

    #[test]
    fn literals_member_index_ternary_coalesce() {
        assert_eq!(
            eval_any_with("{a: 1, \"b\": 2}.a", &[]).unwrap(),
            Value::Int(1)
        );
        assert_eq!(eval_any_with("[10, 20][1]", &[]).unwrap(), Value::Int(20));
        assert_eq!(
            eval_any_with("{a: [1, 2]}.a[1]", &[]).unwrap(),
            Value::Int(2)
        );
        assert_eq!(
            eval_any_with("'abc'[1]", &[]).unwrap(),
            Value::String("b".to_owned())
        );
        assert_eq!(
            eval_any_with("true ? 'a' : 'b'", &[]).unwrap(),
            Value::String("a".to_owned())
        );
        assert_eq!(eval_any_with("nil ?? 5", &[]).unwrap(), Value::Int(5));
        assert_eq!(eval_any_with("nil?.foo", &[]).unwrap(), Value::Null);
    }

    #[test]
    fn common_builtin_functions() {
        assert_eq!(eval_any_with("max(3, 7, 5)", &[]).unwrap(), Value::Int(7));
        assert_eq!(eval_any_with("min([4, 2, 9])", &[]).unwrap(), Value::Int(2));
        assert_eq!(eval_any_with("first([1, 2])", &[]).unwrap(), Value::Int(1));
        assert_eq!(eval_any_with("last([1, 2])", &[]).unwrap(), Value::Int(2));
        assert_eq!(eval_any_with("int('42')", &[]).unwrap(), Value::Int(42));
        assert_eq!(
            eval_any_with("float('1.5')", &[]).unwrap(),
            Value::Float(1.5)
        );
        assert_eq!(
            eval_any_with("upper('ab')", &[]).unwrap(),
            Value::String("AB".to_owned())
        );
        assert_eq!(
            eval_any_with("lower('AB')", &[]).unwrap(),
            Value::String("ab".to_owned())
        );
        assert_eq!(
            eval_any_with("trim('  x  ')", &[]).unwrap(),
            Value::String("x".to_owned())
        );
        assert_eq!(
            eval_any_with("string(42)", &[]).unwrap(),
            Value::String("42".to_owned())
        );
        assert!(eval_with("hasPrefix('hello', 'he')", &[]).unwrap());
        assert!(eval_with("hasSuffix('hello', 'lo')", &[]).unwrap());
    }

    #[test]
    fn validates_example_expressions() {
        let examples = [
            "env == 'dev2'",
            "runRemote('systemctl is-active nginx') == 'active'",
            "runRemote(\"uname -m\") == \"aarch64\"",
            "remoteFileExists('/root/ttt2333.txt')",
            "disk_percent > 80",
            "result contains \"already\"",
            "exit_code != 0 and !(result contains \"already exists\")",
            "mem_percent",
        ];
        for source in examples {
            assert!(
                validate_syntax(source).is_ok(),
                "example {source:?} should validate"
            );
        }
        for bad in ["mem_percent < (80", "&&&", "result contains ("] {
            assert!(
                validate_syntax(bad).is_err(),
                "broken {bad:?} should be rejected"
            );
        }
    }

    #[test]
    fn example_expressions_evaluate() {
        let host = FakeHost::new();
        let mut env = env(&[
            ("env", Value::String("dev2".to_owned())),
            ("disk_percent", Value::Float(85.0)),
            ("exit_code", Value::Int(0)),
            ("result", Value::String("package already exists".to_owned())),
        ]);
        assert!(eval_bool("env == 'dev2'", &mut env, false, &host).unwrap());
        assert!(
            eval_bool(
                "runRemote('systemctl is-active nginx') == 'active'",
                &mut env,
                false,
                &host
            )
            .unwrap()
        );
        assert!(
            eval_bool(
                "runRemote(\"uname -m\") == \"aarch64\"",
                &mut env,
                false,
                &host
            )
            .unwrap()
        );
        assert!(
            eval_bool(
                "remoteFileExists('/root/ttt2333.txt')",
                &mut env,
                false,
                &host
            )
            .unwrap()
        );
        assert!(eval_bool("disk_percent > 80", &mut env, false, &host).unwrap());
        assert!(eval_bool("result contains \"already\"", &mut env, false, &host).unwrap());
        assert!(
            !eval_bool(
                "exit_code != 0 and !(result contains \"already exists\")",
                &mut env,
                false,
                &host
            )
            .unwrap()
        );
    }
}
