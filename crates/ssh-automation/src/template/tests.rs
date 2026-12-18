use std::collections::BTreeMap;

use crate::value::Value;

use super::{render_template, template_var_refs};

fn text(value: &str) -> Value {
    Value::String(value.to_owned())
}

fn data(pairs: &[(&str, Value)]) -> BTreeMap<String, Value> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), value.clone()))
        .collect()
}

fn render(input: &str, pairs: &[(&str, Value)]) -> String {
    render_template(input, &data(pairs), false, "", "").expect("render succeeds")
}

fn render_go(input: &str, pairs: &[(&str, Value)]) -> String {
    render_template(input, &data(pairs), false, "{{", "}}").expect("render succeeds")
}

fn render_strict(input: &str, pairs: &[(&str, Value)]) -> crate::error::Result<String> {
    render_template(input, &data(pairs), true, "", "")
}

#[test]
fn undefined_variable_is_empty_when_not_strict() {
    assert_eq!(render("hello ${.name}!", &[]), "hello !");
}

#[test]
fn undefined_variable_errors_in_strict_mode() {
    let error = render_strict("hello ${.name}!", &[]).expect_err("strict must fail");
    assert!(error.to_string().contains("name"), "error was {error}");
}

#[test]
fn defined_variable_renders() {
    assert_eq!(
        render("hello ${.name}!", &[("name", text("world"))]),
        "hello world!"
    );
}

#[test]
fn nested_fields_resolve() {
    let user = Value::Map(data(&[("name", text("alice")), ("id", Value::Int(7))]));
    let vars = [("user", user)];
    assert_eq!(render("${.user.name}/${.user.id}", &vars), "alice/7");
}

#[test]
fn dollar_escape_produces_literal() {
    let result = render("val=$${foo} real=${.foo}", &[("foo", text("BAR"))]);
    assert!(result.contains("val=${foo}"), "got {result}");
    assert!(result.contains("real=BAR"), "got {result}");
}

#[test]
fn escaped_action_is_not_parsed() {
    assert_eq!(render("echo $${VAR:-default}", &[]), "echo ${VAR:-default}");
}

#[test]
fn go_delimiters_work() {
    assert_eq!(
        render_go("hello {{.name}}!", &[("name", text("world"))]),
        "hello world!"
    );
    assert_eq!(render_go("hello {{.name}}!", &[]), "hello !");
}

#[test]
fn shaping_multi_line_register_values() {
    let vars = [("out", text("line1\nline2\nline3\n"))];
    assert_eq!(render("cd ${first .out}", &vars), "cd line1");
    assert_eq!(render("cd ${last .out}", &vars), "cd line3");
    assert_eq!(
        render("echo ${one_line .out}", &vars),
        "echo line1 line2 line3"
    );
    assert_eq!(
        render("${join \",\" (lines .out)}", &vars),
        "line1,line2,line3"
    );
    assert_eq!(render("cd ${.out}", &vars), "cd line1\nline2\nline3\n");
}

#[test]
fn shaping_edge_cases() {
    assert_eq!(render("${first .x}", &[("x", text(""))]), "");
    assert_eq!(render("${last .x}", &[("x", text(""))]), "");
    assert_eq!(render("${one_line .x}", &[("x", text(""))]), "");
    assert_eq!(render("${first .missing}", &[]), "");
    assert_eq!(render("[${first .x}]", &[("x", text("a\r\nb\r\n"))]), "[a]");
    assert_eq!(render("[${last .x}]", &[("x", text("a\r\nb\r\n"))]), "[b]");
    assert_eq!(
        render("${one_line .x}", &[("x", text("  a\t\t b  "))]),
        "a b"
    );
    assert_eq!(
        render("${join \"|\" (lines .x)}", &[("x", text("a\n\nb"))]),
        "a||b"
    );
    assert_eq!(render("${first .n}", &[("n", Value::Int(42))]), "42");
}

#[test]
fn composite_interpolation_is_rejected() {
    let app = Value::Map(data(&[("name", text("demo")), ("port", Value::Int(8080))]));
    assert!(
        render_template(
            "deploy ${.app}",
            &data(&[("app", app.clone())]),
            false,
            "${",
            "}"
        )
        .is_err()
    );
    assert!(render_template("deploy {{.app}}", &data(&[("app", app)]), false, "{{", "}}").is_err());
    let servers = Value::List(vec![text("a"), text("b")]);
    assert!(
        render_template(
            "hosts=${.servers}",
            &data(&[("servers", servers)]),
            false,
            "${",
            "}"
        )
        .is_err()
    );

    let nested = Value::Map(data(&[("inner", Value::Map(data(&[("k", text("v"))])))]));
    let error = render_template("x ${.app.inner}", &data(&[("app", nested)]), false, "", "")
        .expect_err("nested composite must fail");
    assert!(error.to_string().contains("app.inner"), "error was {error}");
}

#[test]
fn composite_error_names_the_variable() {
    let app = Value::Map(data(&[("name", text("demo"))]));
    let error = render_template("deploy ${.app}", &data(&[("app", app)]), false, "", "")
        .expect_err("must fail");
    assert!(error.to_string().contains("app"), "error was {error}");
}

#[test]
fn composite_reads_still_work() {
    let app = Value::Map(data(&[("name", text("demo")), ("port", Value::Int(8080))]));
    let servers = Value::List(vec![text("10.0.0.1"), text("10.0.0.2")]);
    let vars = [("app", app), ("servers", servers)];

    assert_eq!(render("name=${.app.name}", &vars), "name=demo");
    assert_eq!(render("port=${.app.port}", &vars), "port=8080");
    assert_eq!(
        render("ips:${range .servers} ${.}${end}", &vars),
        "ips: 10.0.0.1 10.0.0.2"
    );
    assert_eq!(render("n=${len .servers}", &vars), "n=2");
    assert_eq!(
        render("x=${string .app}", &vars),
        "x=map[name:demo port:8080]"
    );
    assert_eq!(
        render("x=${printf \"%v\" .app}", &vars),
        "x=map[name:demo port:8080]"
    );
    assert_eq!(render("first=${index .servers 0}", &vars), "first=10.0.0.1");
}

#[test]
fn range_over_variable_is_not_interpolation() {
    let vars = [("servers", Value::List(vec![text("a"), text("b")]))];
    assert_eq!(render("${range .servers}${.},${end}", &vars), "a,b,");
}

#[test]
fn composite_rejected_in_strict_mode_too() {
    let app = Value::Map(data(&[("name", text("demo"))]));
    assert!(render_strict("deploy ${.app}", &[("app", app)]).is_err());
}

#[test]
fn strict_missing_variable_names_the_key() {
    let error = render_strict("deploy ${.nope}", &[]).expect_err("must fail");
    assert!(error.to_string().contains("nope"), "error was {error}");
}

#[test]
fn nested_missing_key_is_filled() {
    let app = Value::Map(data(&[("inner", Value::Map(BTreeMap::new()))]));
    assert_eq!(render("n=${.app.inner.value}", &[("app", app)]), "n=");
}

#[test]
fn missing_intermediate_nested_key_is_filled() {
    assert_eq!(render("n=${.a.b}", &[]), "n=");
}

#[test]
fn func_string_helpers() {
    let vars = [("x", text("  Hello World  "))];
    assert_eq!(render("${upper .x}", &vars), "  HELLO WORLD  ");
    assert_eq!(render("${lower .x}", &vars), "  hello world  ");
    assert_eq!(render("${trim .x}", &vars), "Hello World");
    assert_eq!(render("${title .x}", &vars), "  Hello World  ");
    assert_eq!(render("${title \"hello_world\"}", &[]), "Hello_World");
    assert_eq!(render("${contains .x \"World\"}", &vars), "true");
    assert_eq!(render("${contains .x \"nope\"}", &vars), "false");
}

#[test]
fn func_split_and_join_use_go_argument_order() {
    let vars = [("tags", text("a,b,c"))];
    assert_eq!(render("${join \",\" (split .tags \",\")}", &vars), "a,b,c");
    assert_eq!(render("${len (split .tags \",\")}", &vars), "3");
    assert_eq!(render("${index (split .tags \",\") 1}", &vars), "b");
    // Separator-first form from the docs is accepted as well.
    assert_eq!(
        render("${join \",\" (split \",\" \"a,b,c\")}", &[]),
        "a,b,c"
    );
}

#[test]
fn func_shellquote_escapes_single_quotes() {
    assert_eq!(
        render("${shellquote .x}", &[("x", text("it's"))]),
        "'it'\\''s'"
    );
}

#[test]
fn func_first_last_one_line_lines() {
    let vars = [("out", text("a\nb\nc\n"))];
    assert_eq!(render("${first .out}", &vars), "a");
    assert_eq!(render("${last .out}", &vars), "c");
    assert_eq!(render("${one_line .out}", &vars), "a b c");
    assert_eq!(render("${len (lines .out)}", &vars), "3");
}

#[test]
fn func_paths() {
    assert_eq!(
        render("${basename .p}", &[("p", text("/a/b.txt"))]),
        "b.txt"
    );
    assert_eq!(render("${dirname .p}", &[("p", text("/a/b.txt"))]), "/a");
    assert_eq!(render("${basename .p}", &[("p", text("a\\b"))]), "b");
}

#[test]
fn func_conversions() {
    assert_eq!(render("${int \"42\"}", &[]), "42");
    assert_eq!(render("${int 3.9}", &[]), "3");
    assert_eq!(render("${float \"1.5\"}", &[]), "1.5");
    assert_eq!(render("${string 42}", &[]), "42");
    assert_eq!(render("${bool \"true\"}", &[]), "true");
    assert_eq!(render("${bool 0}", &[]), "false");
    assert_eq!(render("${int true}", &[]), "1");
}

#[test]
fn func_math() {
    assert_eq!(render("${add 1 2}", &[]), "3");
    assert_eq!(render("${sub 5 2}", &[]), "3");
    assert_eq!(render("${mul 2 3}", &[]), "6");
    assert_eq!(render("${div 7 2}", &[]), "3.5");
    assert_eq!(render("${div 1 0}", &[]), "0");
}

#[test]
fn func_default_and_empty() {
    assert_eq!(render("${default .missing \"d\"}", &[]), "d");
    assert_eq!(render("${default .x \"d\"}", &[("x", text(""))]), "d");
    assert_eq!(render("${default .x \"d\"}", &[("x", text("v"))]), "v");
    assert_eq!(render("${empty .x}", &[("x", text(""))]), "true");
    assert_eq!(
        render("${empty .l}", &[("l", Value::List(Vec::new()))]),
        "true"
    );
    assert_eq!(render("${empty .x}", &[("x", text("v"))]), "false");
}

#[test]
fn func_repeat_and_random_bytes() {
    assert_eq!(render("${repeat \"ab\" 3}", &[]), "ababab");
    assert_eq!(render("${repeat \"x\" 0}", &[]), "");
    let uuid = render("${uuid}", &[]);
    assert_eq!(uuid.len(), 36);
    assert_eq!(uuid.matches('-').count(), 4);
    assert_eq!(&uuid[14..15], "4");
    assert_eq!(render("${uuidv4}", &[]).len(), 36);
}

#[test]
fn func_time_helpers() {
    let now = render("${now}", &[]);
    assert_eq!(now.len(), 19, "now was {now}");
    let unix: i64 = render("${timestamp}", &[]).parse().unwrap();
    assert!(unix > 1_600_000_000);
    let plus_one: i64 = render("${timestamp_add 1}", &[]).parse().unwrap();
    assert!((plus_one - unix - 86_400).abs() <= 2);

    let iso = render("${datetime \"iso\"}", &[]);
    assert!(iso.contains('T'), "iso was {iso}");
    let unix_text = render("${datetime \"unix\"}", &[]);
    assert!(unix_text.parse::<i64>().is_ok(), "unix was {unix_text}");
    let custom = render("${datetime \"2006-01-02 15:04:05\"}", &[]);
    assert_eq!(custom.len(), 19, "custom was {custom}");
    assert_eq!(&custom[4..5], "-");
}

#[test]
fn builtin_printf_variants() {
    let vars = [("s", text("x")), ("n", Value::Int(7))];
    assert_eq!(render("${printf \"%s=%d\" .s .n}", &vars), "x=7");
    assert_eq!(render("${printf \"%05d\" 42}", &[]), "00042");
    assert_eq!(render("${printf \"%.2f\" 3.14159}", &[]), "3.14");
    assert_eq!(render("${printf \"%q\" \"a b\"}", &[]), "\"a b\"");
    assert_eq!(render("${printf \"%x\" \"AB\"}", &[]), "4142");
    assert_eq!(render("${printf \"%X\" \"AB\"}", &[]), "4142");
    assert_eq!(render("${printf \"%o\" 8}", &[]), "10");
    assert_eq!(render("${printf \"%t\" true}", &[]), "true");
    assert_eq!(render("${printf \"100%%\"}", &[]), "100%");
    assert_eq!(render("${printf \"%v\" 3.5}", &[]), "3.5");
    assert_eq!(render("${printf \"%e\" 1500}", &[]), "1.500000e+03");
    assert_eq!(render("${printf \"%s\" .missing}", &[]), "");
}

#[test]
fn builtin_print_and_println() {
    assert_eq!(render("${print 1 \"a\" 2}", &[]), "1a2");
    assert_eq!(render("${print 1 2}", &[]), "1 2");
    assert_eq!(render("${println \"a\" 1}", &[]), "a 1\n");
}

#[test]
fn builtin_len_and_index() {
    let vars = [
        ("s", text("abcd")),
        ("l", Value::List(vec![text("a"), text("b")])),
        ("m", Value::Map(data(&[("k", text("v"))]))),
    ];
    assert_eq!(render("${len .s}", &vars), "4");
    assert_eq!(render("${len .l}", &vars), "2");
    assert_eq!(render("${len .m}", &vars), "1");
    assert_eq!(render("${index .l 1}", &vars), "b");
    assert_eq!(render("${index .m \"k\"}", &vars), "v");
}

#[test]
fn builtin_comparisons_and_logic() {
    assert_eq!(
        render(
            "${eq .a .b}",
            &[("a", Value::Int(1)), ("b", Value::Float(1.0))]
        ),
        "true"
    );
    assert_eq!(render("${ne 1 2}", &[]), "true");
    assert_eq!(render("${lt 1 2}", &[]), "true");
    assert_eq!(render("${le 2 2}", &[]), "true");
    assert_eq!(render("${gt \"b\" \"a\"}", &[]), "true");
    assert_eq!(render("${ge 2.5 2}", &[]), "true");
    assert_eq!(render("${and 1 2}", &[]), "2");
    assert_eq!(render("${or \"\" \"x\"}", &[]), "x");
    assert_eq!(render("${not \"\"}", &[]), "true");
}

#[test]
fn builtin_call_by_name() {
    assert_eq!(render("${call \"upper\" \"ab\"}", &[]), "AB");
}

#[test]
fn and_or_short_circuit() {
    // The missing `.b.c` must not be evaluated once the result is known.
    assert_eq!(
        render("${and .a .b.c}", &[("a", Value::Bool(false))]),
        "false"
    );
    assert_eq!(render("${or .a .b.c}", &[("a", text("ok"))]), "ok");
    // `and` returns the first empty value, not just a boolean.
    assert_eq!(render("${and .a \"x\"}", &[("a", text(""))]), "");
}

#[test]
fn pipelines_append_piped_value_last() {
    assert_eq!(render("${.x | upper}", &[("x", text("ab"))]), "AB");
    assert_eq!(
        render("${.x | printf \"[%s]\"}", &[("x", text("v"))]),
        "[v]"
    );
    // Pipeline values are appended as the last argument, as in Go.
    assert_eq!(
        render(
            "${split .tags \",\" | join \"-\"}",
            &[("tags", text("a,b"))]
        ),
        "a-b"
    );
}

#[test]
fn control_if_else() {
    assert_eq!(
        render("${if .x}yes${else}no${end}", &[("x", text("v"))]),
        "yes"
    );
    assert_eq!(
        render("${if .x}yes${else}no${end}", &[("x", text(""))]),
        "no"
    );
    assert_eq!(render("${if .missing}yes${else}no${end}", &[]), "no");
    assert_eq!(
        render(
            "${if .a}A${else if .b}B${else}C${end}",
            &[("a", text("")), ("b", text("v"))]
        ),
        "B"
    );
}

#[test]
fn control_with_else() {
    let app = Value::Map(data(&[("name", text("demo"))]));
    assert_eq!(
        render("${with .app}${.name}${else}none${end}", &[("app", app)]),
        "demo"
    );
    assert_eq!(render("${with .missing}${.}${else}none${end}", &[]), "none");
}

#[test]
fn control_range_over_list_and_map() {
    let vars = [
        ("l", Value::List(vec![text("a"), text("b")])),
        (
            "m",
            Value::Map(data(&[("x", Value::Int(1)), ("y", Value::Int(2))])),
        ),
        ("empty", Value::List(Vec::new())),
    ];
    assert_eq!(render("${range .l}${.},${end}", &vars), "a,b,");
    assert_eq!(render("${range .m}${.},${end}", &vars), "1,2,");
    assert_eq!(render("${range .empty}x${else}none${end}", &vars), "none");
}

#[test]
fn root_dollar_survives_range() {
    let vars = [
        ("name", text("root")),
        ("servers", Value::List(vec![text("a"), text("b")])),
    ];
    assert_eq!(
        render("${range .servers}${$.name},${end}", &vars),
        "root,root,"
    );
}

#[test]
fn comments_and_trim_markers() {
    assert_eq!(render("a${/* note */}b", &[]), "ab");
    assert_eq!(render("a  ${- .x -}  b", &[("x", text("X"))]), "aXb");
    assert_eq!(render_go("a  {{- .x -}}  b", &[("x", text("X"))]), "aXb");
    assert_eq!(render_go("a{{/* note */}}b", &[]), "ab");
}

#[test]
fn string_escapes_and_raw_strings() {
    assert_eq!(render("${printf \"%s\" \"a\\nb\"}", &[]), "a\nb");
    assert_eq!(render("${printf \"%s\" `x y`}", &[]), "x y");
    assert_eq!(render(r#"${printf "%s" "你好"}"#, &[]), "你好");
    assert_eq!(render("${printf \"%s\" \"}\"}", &[]), "}");
    assert_eq!(render("${/* } comment */}", &[]), "");
}

#[test]
fn template_var_refs_collects_paths_in_order() {
    let refs = template_var_refs(
        "${upper .app.name} ${range .servers}${.host}${end} ${.app.name}",
        "",
        "",
    );
    assert_eq!(refs, vec!["app.name", "servers", "host"]);
}

#[test]
fn template_var_refs_in_go_mode_and_errors() {
    let refs = template_var_refs("{{.a.b}} {{if .c}}{{.d}}{{end}}", "{{", "}}");
    assert_eq!(refs, vec!["a.b", "c", "d"]);
    assert!(template_var_refs("${.x", "", "").is_empty());
}

#[test]
fn unknown_function_and_parse_errors_are_readable() {
    let error = render_template("${nope .x}", &data(&[]), false, "", "")
        .expect_err("unknown function must fail");
    assert!(error.to_string().contains("nope"), "error was {error}");

    let error =
        render_template("${.x", &data(&[]), false, "", "").expect_err("unclosed action must fail");
    assert!(error.to_string().contains("unclosed"), "error was {error}");
}

#[test]
fn delimiters_are_configurable() {
    assert_eq!(
        render_template(
            "hello <% .name %>",
            &data(&[("name", text("world"))]),
            false,
            "<%",
            "%>"
        )
        .unwrap(),
        "hello world"
    );
}

#[test]
fn missing_leading_dot_hints_variable_syntax() {
    let error = render_template("x ${bundle_dir}", &data(&[]), false, "", "")
        .expect_err("bare identifier is not a function");
    let text = error.to_string();
    assert!(text.contains("not defined"), "error was {text}");
    assert!(text.contains("\".bundle_dir\""), "error was {text}");
    assert!(text.contains("${.bundle_dir}"), "error was {text}");
}
