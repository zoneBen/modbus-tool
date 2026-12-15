//! Splits template source into literal text and action bodies.
//!
//! Handles configurable delimiters, trim markers (`${- ... -}` / `{{- ... -}}`)
//! and comments, while ignoring delimiters that appear inside quoted strings.

use crate::error::{EngineError, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RawToken {
    Text(String),
    Action(String),
}

fn is_trim_space(ch: char) -> bool {
    matches!(ch, ' ' | '\t' | '\r' | '\n')
}

fn trim_space(text: &str) -> &str {
    text.trim_end_matches(is_trim_space)
}

pub fn tokenize(input: &str, left: &str, right: &str) -> Result<Vec<RawToken>> {
    if left.is_empty() || right.is_empty() {
        return Err(EngineError::new("template delimiters must not be empty"));
    }

    let mut tokens: Vec<RawToken> = Vec::new();
    let mut text = String::new();
    let mut cursor = 0usize;
    let mut trim_next = false;

    while let Some(relative) = input[cursor..].find(left) {
        let start = cursor + relative;
        push_text(&mut text, &input[cursor..start], &mut trim_next);

        let after = start + left.len();
        let (inner_start, left_trim) = match input[after..].strip_prefix('-') {
            Some(rest) if rest.chars().next().is_some_and(is_trim_space) => (after + 1, true),
            _ => (after, false),
        };

        let end = find_action_end(input, inner_start, right)?;
        let mut content = &input[inner_start..end];
        let right_trim = has_right_trim(content);
        if right_trim {
            content = &content[..content.len() - 1];
        }

        if left_trim {
            text = trim_space(&text).to_owned();
        }
        if !text.is_empty() {
            tokens.push(RawToken::Text(std::mem::take(&mut text)));
        }
        tokens.push(RawToken::Action(content.to_owned()));

        trim_next = right_trim;
        cursor = end + right.len();
    }

    push_text(&mut text, &input[cursor..], &mut trim_next);
    if !text.is_empty() {
        tokens.push(RawToken::Text(text));
    }
    Ok(tokens)
}

fn push_text(text: &mut String, chunk: &str, trim_next: &mut bool) {
    if *trim_next {
        text.push_str(chunk.trim_start_matches(is_trim_space));
        *trim_next = false;
    } else {
        text.push_str(chunk);
    }
}

/// Go treats a `-` as a right trim marker only when preceded by whitespace.
fn has_right_trim(content: &str) -> bool {
    if !content.ends_with('-') {
        return false;
    }
    let mut chars = content[..content.len() - 1].chars();
    chars.next_back().is_some_and(is_trim_space)
}

fn find_action_end(input: &str, from: usize, right: &str) -> Result<usize> {
    let mut pos = from;
    while pos < input.len() {
        let rest = &input[pos..];
        if rest.starts_with(right) {
            return Ok(pos);
        }
        if let Some(after_open) = rest.strip_prefix("/*") {
            let Some(close) = after_open.find("*/") else {
                return Err(EngineError::new("unclosed comment"));
            };
            pos += 2 + close + 2;
            continue;
        }
        let ch = rest.chars().next().expect("in bounds");
        match ch {
            '"' => pos = skip_quoted(input, pos)?,
            '`' => {
                let Some(close) = input[pos + 1..].find('`') else {
                    return Err(EngineError::new("unclosed raw string"));
                };
                pos += 1 + close + 1;
            }
            _ => pos += ch.len_utf8(),
        }
    }
    Err(EngineError::new("unclosed action"))
}

fn skip_quoted(input: &str, start: usize) -> Result<usize> {
    let mut pos = start + 1;
    while pos < input.len() {
        let ch = input[pos..].chars().next().expect("in bounds");
        match ch {
            '\\' => {
                pos += ch.len_utf8();
                if let Some(next) = input[pos..].chars().next() {
                    pos += next.len_utf8();
                }
            }
            '"' => return Ok(pos + 1),
            _ => pos += ch.len_utf8(),
        }
    }
    Err(EngineError::new("unclosed quoted string"))
}
