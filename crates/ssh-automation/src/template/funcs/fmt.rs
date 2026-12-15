//! Practical subset of Go's `fmt` used by `printf`, `print` and `println`.

use crate::value::Value;

/// `fmt.Sprint`: spaces between operands when neither is a string.
pub(super) fn sprint(args: &[Value]) -> String {
    let mut out = String::new();
    for (index, value) in args.iter().enumerate() {
        if index > 0 {
            let prev = &args[index - 1];
            if !is_string(prev) && !is_string(value) {
                out.push(' ');
            }
        }
        out.push_str(&value.to_go_string());
    }
    out
}

/// `fmt.Sprintln`: always space separated with a trailing newline.
pub(super) fn sprintln(args: &[Value]) -> String {
    let parts: Vec<String> = args.iter().map(Value::to_go_string).collect();
    format!("{}\n", parts.join(" "))
}

fn is_string(value: &Value) -> bool {
    matches!(value, Value::String(_))
}

/// `fmt.Printf` subset: `%s %v %d %f %q %t %x %X %o %g %e %%` with optional
/// flags (`+ - 0 # space`), width and precision.
pub(super) fn printf(format: &str, args: &[Value]) -> String {
    let mut out = String::new();
    let mut arg_index = 0;
    let mut i = 0;
    while i < format.len() {
        let ch = format[i..].chars().next().expect("in bounds");
        if ch != '%' {
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }

        let mut j = i + 1;
        let mut plus = false;
        let mut minus = false;
        let mut zero = false;
        let mut space = false;
        loop {
            match format[j..].chars().next() {
                Some('+') => plus = true,
                Some('-') => minus = true,
                Some('0') => zero = true,
                Some(' ') => space = true,
                Some('#') => {}
                _ => break,
            }
            j += 1;
        }

        let mut width: Option<usize> = None;
        let mut digits = String::new();
        while let Some(d) = format[j..].chars().next() {
            if !d.is_ascii_digit() {
                break;
            }
            digits.push(d);
            j += 1;
        }
        if !digits.is_empty() {
            width = digits.parse().ok();
        }

        let mut precision: Option<usize> = None;
        if format[j..].starts_with('.') {
            j += 1;
            let mut p = String::new();
            while let Some(d) = format[j..].chars().next() {
                if !d.is_ascii_digit() {
                    break;
                }
                p.push(d);
                j += 1;
            }
            precision = Some(p.parse().unwrap_or(0));
        }

        let Some(verb) = format[j..].chars().next() else {
            // Trailing '%' with nothing after it.
            out.push('%');
            break;
        };

        if verb == '%' {
            out.push('%');
            i = j + 1;
            continue;
        }

        let Some(arg) = args.get(arg_index) else {
            out.push_str(&format!("%!{verb}(MISSING)"));
            i = j + verb.len_utf8();
            continue;
        };
        arg_index += 1;

        let body = match verb {
            's' => truncate(&arg.to_template_string(), precision),
            'v' => arg.to_go_string(),
            'd' => {
                let text = arg.as_i64().unwrap_or(0).to_string();
                digits_precision(&text, precision)
            }
            'f' => format!("{:.*}", precision.unwrap_or(6), arg.as_f64().unwrap_or(0.0)),
            'e' => format_exp(arg.as_f64().unwrap_or(0.0), precision.unwrap_or(6)),
            'g' => match precision {
                Some(p) => format!("{:.*}", p, arg.as_f64().unwrap_or(0.0)),
                None => arg.as_f64().unwrap_or(0.0).to_string(),
            },
            'q' => go_quote(&arg.to_template_string()),
            't' => arg.is_truthy().to_string(),
            'x' => to_hex(arg, false),
            'X' => to_hex(arg, true),
            'o' => format!("{:o}", arg.as_i64().unwrap_or(0)),
            other => {
                let rendered = format!("%!{}({}={})", other, arg.type_name(), arg.to_go_string());
                out.push_str(&rendered);
                i = j + other.len_utf8();
                continue;
            }
        };

        let signed = matches!(verb, 'd' | 'f' | 'e' | 'g' | 'o' | 'x' | 'X')
            && plus
            && !body.starts_with('-');
        let body = if signed { format!("+{body}") } else { body };
        let body = if space
            && matches!(verb, 'd' | 'f' | 'e' | 'g')
            && !body.starts_with('-')
            && !body.starts_with('+')
        {
            format!(" {body}")
        } else {
            body
        };

        let numeric = matches!(verb, 'd' | 'f' | 'e' | 'g' | 'o' | 'x' | 'X');
        out.push_str(&pad(&body, width, minus, zero, numeric));
        i = j + verb.len_utf8();
    }

    if arg_index < args.len() {
        let extra: Vec<String> = args[arg_index..]
            .iter()
            .map(|value| format!("{}={}", value.type_name(), value.to_go_string()))
            .collect();
        out.push_str("%!(EXTRA ");
        out.push_str(&extra.join(", "));
        out.push(')');
    }

    out
}

fn truncate(text: &str, precision: Option<usize>) -> String {
    match precision {
        Some(limit) => text.chars().take(limit).collect(),
        None => text.to_owned(),
    }
}

fn digits_precision(text: &str, precision: Option<usize>) -> String {
    match precision {
        Some(min) => {
            let digits = text.trim_start_matches('-');
            if digits.len() >= min {
                text.to_owned()
            } else if let Some(stripped) = text.strip_prefix('-') {
                format!("-{}{}", "0".repeat(min - digits.len()), stripped)
            } else {
                format!("{}{}", "0".repeat(min - digits.len()), text)
            }
        }
        None => text.to_owned(),
    }
}

fn pad(text: &str, width: Option<usize>, left: bool, zero: bool, numeric: bool) -> String {
    let Some(width) = width else {
        return text.to_owned();
    };
    let len = text.chars().count();
    if len >= width {
        return text.to_owned();
    }
    let fill = width - len;
    if left {
        return format!("{text}{}", " ".repeat(fill));
    }
    if zero && numeric {
        if let Some(rest) = text.strip_prefix('-') {
            return format!("-{}{}", "0".repeat(fill), rest);
        }
        if let Some(rest) = text.strip_prefix('+') {
            return format!("+{}{}", "0".repeat(fill), rest);
        }
        if let Some(rest) = text.strip_prefix(' ') {
            return format!(" {}{}", "0".repeat(fill), rest);
        }
        return format!("{}{}", "0".repeat(fill), text);
    }
    format!("{}{}", " ".repeat(fill), text)
}

fn format_exp(value: f64, precision: usize) -> String {
    let rendered = format!("{:.*e}", precision, value);
    let Some((mantissa, exponent)) = rendered.split_once('e') else {
        return rendered;
    };
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let sign = if exponent < 0 { '-' } else { '+' };
    format!("{mantissa}e{sign}{:02}", exponent.abs())
}

fn to_hex(value: &Value, upper: bool) -> String {
    match value {
        Value::String(text) => {
            let mut out = String::with_capacity(text.len() * 2);
            for byte in text.as_bytes() {
                if upper {
                    out.push_str(&format!("{byte:02X}"));
                } else {
                    out.push_str(&format!("{byte:02x}"));
                }
            }
            out
        }
        other => {
            let number = other.as_i64().unwrap_or(0);
            if number < 0 {
                if upper {
                    format!("{:X}", number as u64)
                } else {
                    format!("{:x}", number as u64)
                }
            } else if upper {
                format!("{number:X}")
            } else {
                format!("{number:x}")
            }
        }
    }
}

/// `strconv.Quote`-ish string literal.
fn go_quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{07}' => out.push_str("\\a"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            '\u{0b}' => out.push_str("\\v"),
            '\u{7f}' => out.push_str("\\x7f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\x{:02x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
