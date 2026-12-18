//! Expression lexer/parser and control-structure parser for the template
//! engine. Produces the AST consumed by [`super::eval`].

use super::funcs;
use super::lexer::RawToken;

#[derive(Debug, Clone, PartialEq)]
pub enum Term {
    String(String),
    Int(i64),
    Float(f64),
    Bool(bool),
    Nil,
    /// `.a.b`; an empty path is the current dot.
    Field(Vec<String>),
    /// `$` or `$.a.b`.
    Root(Vec<String>),
    /// `$name` or `$name.a`.
    Var(String, Vec<String>),
    Ident(String),
    Pipe(Box<Pipe>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Command {
    pub args: Vec<Term>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pipe {
    pub cmds: Vec<Command>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Text(String),
    Action(Pipe),
    If {
        pipe: Pipe,
        list: Vec<Node>,
        else_list: Vec<Node>,
    },
    Range {
        pipe: Pipe,
        list: Vec<Node>,
        else_list: Vec<Node>,
    },
    With {
        pipe: Pipe,
        list: Vec<Node>,
        else_list: Vec<Node>,
    },
}

/// Parse the raw lexer output into an AST.
pub fn parse(tokens: Vec<RawToken>) -> Result<Vec<Node>, String> {
    let mut parser = Parser { tokens, pos: 0 };
    let (nodes, stop) = parser.parse_list(&[])?;
    if let Some((keyword, _)) = stop {
        return Err(format!("unexpected {}{}{}", "{{", keyword, "}}"));
    }
    Ok(nodes)
}

struct Parser {
    tokens: Vec<RawToken>,
    pos: usize,
}

impl Parser {
    fn next(&mut self) -> Option<RawToken> {
        let token = self.tokens.get(self.pos).cloned();
        if token.is_some() {
            self.pos += 1;
        }
        token
    }

    #[allow(clippy::type_complexity)]
    fn parse_list(
        &mut self,
        stops: &[&str],
    ) -> Result<(Vec<Node>, Option<(String, String)>), String> {
        let mut nodes = Vec::new();
        while let Some(token) = self.next() {
            match token {
                RawToken::Text(text) => nodes.push(Node::Text(text)),
                RawToken::Action(content) => {
                    let trimmed = content.trim();
                    if trimmed.is_empty() {
                        return Err("empty action".to_owned());
                    }
                    if trimmed.starts_with("/*") {
                        if !trimmed.ends_with("*/") {
                            return Err("unclosed comment".to_owned());
                        }
                        continue;
                    }
                    let (keyword, rest) = split_keyword(trimmed);
                    if stops.contains(&keyword) {
                        return Ok((nodes, Some((keyword.to_owned(), rest.to_owned()))));
                    }
                    match keyword {
                        "if" => nodes.push(self.parse_if(rest)?),
                        "range" => nodes.push(self.parse_control(rest, true)?),
                        "with" => nodes.push(self.parse_control(rest, false)?),
                        "else" | "end" => {
                            return Err(format!("unexpected {}{}{}", "{{", keyword, "}}"));
                        }
                        _ => nodes.push(Node::Action(parse_pipe_str(trimmed)?)),
                    }
                }
            }
        }
        Ok((nodes, None))
    }

    fn parse_if(&mut self, rest: &str) -> Result<Node, String> {
        let pipe = parse_pipe_str(rest)?;
        let (list, stop) = self.parse_list(&["else", "end"])?;
        let Some((keyword, remainder)) = stop else {
            return Err("missing {{end}}".to_owned());
        };
        let else_list = if keyword == "end" {
            Vec::new()
        } else {
            let remainder = remainder.trim();
            if remainder.is_empty() {
                let (else_list, stop) = self.parse_list(&["end"])?;
                if !matches!(stop, Some((ref key, _)) if key == "end") {
                    return Err("missing {{end}}".to_owned());
                }
                else_list
            } else {
                let (nested_keyword, nested_rest) = split_keyword(remainder);
                if nested_keyword == "if" {
                    vec![self.parse_if(nested_rest)?]
                } else {
                    return Err("unexpected content after else".to_owned());
                }
            }
        };
        Ok(Node::If {
            pipe,
            list,
            else_list,
        })
    }

    fn parse_control(&mut self, rest: &str, is_range: bool) -> Result<Node, String> {
        let pipe = parse_pipe_str(rest)?;
        let (list, stop) = self.parse_list(&["else", "end"])?;
        let Some((keyword, remainder)) = stop else {
            return Err("missing {{end}}".to_owned());
        };
        let else_list = if keyword == "end" {
            Vec::new()
        } else {
            if !remainder.trim().is_empty() {
                return Err("unexpected content after else".to_owned());
            }
            let (else_list, stop) = self.parse_list(&["end"])?;
            if !matches!(stop, Some((ref key, _)) if key == "end") {
                return Err("missing {{end}}".to_owned());
            }
            else_list
        };
        Ok(if is_range {
            Node::Range {
                pipe,
                list,
                else_list,
            }
        } else {
            Node::With {
                pipe,
                list,
                else_list,
            }
        })
    }
}

fn split_keyword(source: &str) -> (&str, &str) {
    match source.find(char::is_whitespace) {
        Some(index) => (&source[..index], source[index..].trim_start()),
        None => (source, ""),
    }
}

fn parse_pipe_str(source: &str) -> Result<Pipe, String> {
    let tokens = lex_terms(source)?;
    let mut parser = PipeParser { tokens, pos: 0 };
    parser.parse_pipe(false)
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Pipe,
    LParen,
    RParen,
    Str(String),
    Int(i64),
    Float(f64),
    Bool(bool),
    Nil,
    Field(Vec<String>),
    Root(Vec<String>),
    Var(String, Vec<String>),
    Ident(String),
}

fn undefined_function_hint(name: &str) -> String {
    format!(
        "function \"{name}\" not defined（若为变量引用请写 \".{name}\"，例如 ${{.{name}}}；模板变量必须带前导点）"
    )
}

struct PipeParser {
    tokens: Vec<Tok>,
    pos: usize,
}

impl PipeParser {
    fn peek(&self) -> Option<&Tok> {
        self.tokens.get(self.pos)
    }

    fn next(&mut self) -> Option<Tok> {
        let token = self.tokens.get(self.pos).cloned();
        if token.is_some() {
            self.pos += 1;
        }
        token
    }

    fn parse_pipe(&mut self, nested: bool) -> Result<Pipe, String> {
        let mut cmds = Vec::new();
        loop {
            cmds.push(self.parse_command()?);
            if matches!(self.peek(), Some(Tok::Pipe)) {
                self.pos += 1;
                continue;
            }
            break;
        }
        if nested {
            if !matches!(self.next(), Some(Tok::RParen)) {
                return Err("unclosed left paren".to_owned());
            }
        } else if self.pos < self.tokens.len() {
            return Err("unexpected token after command".to_owned());
        }
        Ok(Pipe { cmds })
    }

    fn parse_command(&mut self) -> Result<Command, String> {
        let mut args = Vec::new();
        loop {
            match self.peek() {
                None | Some(Tok::Pipe) | Some(Tok::RParen) => break,
                Some(_) => args.push(self.parse_term()?),
            }
        }
        if args.is_empty() {
            return Err("empty command".to_owned());
        }
        if let Term::Ident(name) = &args[0]
            && !funcs::is_function(name)
        {
            return Err(undefined_function_hint(name));
        }
        Ok(Command { args })
    }

    fn parse_term(&mut self) -> Result<Term, String> {
        match self.next() {
            Some(Tok::LParen) => {
                let pipe = self.parse_pipe(true)?;
                Ok(Term::Pipe(Box::new(pipe)))
            }
            Some(Tok::RParen) => Err("unexpected right paren".to_owned()),
            Some(Tok::Pipe) => Err("unexpected pipe".to_owned()),
            Some(Tok::Str(value)) => Ok(Term::String(value)),
            Some(Tok::Int(value)) => Ok(Term::Int(value)),
            Some(Tok::Float(value)) => Ok(Term::Float(value)),
            Some(Tok::Bool(value)) => Ok(Term::Bool(value)),
            Some(Tok::Nil) => Ok(Term::Nil),
            Some(Tok::Field(path)) => Ok(Term::Field(path)),
            Some(Tok::Root(path)) => Ok(Term::Root(path)),
            Some(Tok::Var(name, path)) => Ok(Term::Var(name, path)),
            Some(Tok::Ident(name)) => {
                if !funcs::is_function(&name) {
                    return Err(undefined_function_hint(&name));
                }
                Ok(Term::Ident(name))
            }
            None => Err("unexpected end of action".to_owned()),
        }
    }
}

fn lex_terms(source: &str) -> Result<Vec<Tok>, String> {
    let mut tokens = Vec::new();
    let mut pos = 0;
    while pos < source.len() {
        let ch = char_at(source, pos).expect("in bounds");
        if ch.is_whitespace() {
            pos += ch.len_utf8();
            continue;
        }
        match ch {
            '|' => {
                tokens.push(Tok::Pipe);
                pos += 1;
            }
            '(' => {
                tokens.push(Tok::LParen);
                pos += 1;
            }
            ')' => {
                tokens.push(Tok::RParen);
                pos += 1;
            }
            '"' => {
                let (value, next) = parse_quoted(source, pos)?;
                tokens.push(Tok::Str(value));
                pos = next;
            }
            '`' => {
                let Some(close) = source[pos + 1..].find('`') else {
                    return Err("unclosed raw string".to_owned());
                };
                tokens.push(Tok::Str(source[pos + 1..pos + 1 + close].to_owned()));
                pos = pos + 1 + close + 1;
            }
            _ => {
                let start = pos;
                while pos < source.len() {
                    let current = char_at(source, pos).expect("in bounds");
                    if current.is_whitespace() || matches!(current, '|' | '(' | ')') {
                        break;
                    }
                    pos += current.len_utf8();
                }
                tokens.push(classify(&source[start..pos])?);
            }
        }
    }
    Ok(tokens)
}

fn char_at(source: &str, pos: usize) -> Option<char> {
    source[pos..].chars().next()
}

fn classify(token: &str) -> Result<Tok, String> {
    match token {
        "true" => return Ok(Tok::Bool(true)),
        "false" => return Ok(Tok::Bool(false)),
        "nil" => return Ok(Tok::Nil),
        _ => {}
    }
    if let Some(rest) = token.strip_prefix('.') {
        return Ok(Tok::Field(parse_field_path(rest)?));
    }
    if let Some(rest) = token.strip_prefix('$') {
        return parse_variable(rest);
    }
    if let Some(number) = parse_number(token) {
        return Ok(number);
    }
    if is_identifier(token) {
        return Ok(Tok::Ident(token.to_owned()));
    }
    Err(format!("unrecognized character in action: \"{token}\""))
}

fn parse_field_path(rest: &str) -> Result<Vec<String>, String> {
    if rest.is_empty() {
        return Ok(Vec::new());
    }
    let mut path = Vec::new();
    for segment in rest.split('.') {
        if segment.is_empty() || !segment.chars().all(|c| c.is_alphanumeric() || c == '_') {
            return Err(format!("bad field name \".{rest}\""));
        }
        path.push(segment.to_owned());
    }
    Ok(path)
}

fn parse_variable(rest: &str) -> Result<Tok, String> {
    if rest.is_empty() {
        return Ok(Tok::Root(Vec::new()));
    }
    if let Some(path) = rest.strip_prefix('.') {
        return Ok(Tok::Root(parse_field_path(path)?));
    }
    let (name, path) = match rest.find('.') {
        Some(index) => (&rest[..index], Some(&rest[index + 1..])),
        None => (rest, None),
    };
    if !is_identifier(name) {
        return Err(format!("bad variable name \"${rest}\""));
    }
    let path = match path {
        Some(path) => parse_field_path(path)?,
        None => Vec::new(),
    };
    Ok(Tok::Var(name.to_owned(), path))
}

fn is_identifier(token: &str) -> bool {
    let mut chars = token.chars();
    match chars.next() {
        Some(first) if first.is_alphabetic() || first == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_alphanumeric() || c == '_')
}

fn parse_number(token: &str) -> Option<Tok> {
    let (negative, body) = if let Some(rest) = token.strip_prefix('-') {
        (true, rest)
    } else if let Some(rest) = token.strip_prefix('+') {
        (false, rest)
    } else {
        (false, token)
    };
    if body.is_empty() {
        return None;
    }
    let body = body.replace('_', "");

    for (prefix, radix) in [
        ("0x", 16),
        ("0X", 16),
        ("0o", 8),
        ("0O", 8),
        ("0b", 2),
        ("0B", 2),
    ] {
        if let Some(digits) = body.strip_prefix(prefix) {
            if digits.is_empty() {
                return None;
            }
            let value = i64::from_str_radix(digits, radix).ok()?;
            return Some(Tok::Int(if negative { -value } else { value }));
        }
    }

    if !body.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        return None;
    }
    if body.contains(['.', 'e', 'E']) {
        let value: f64 = body.parse().ok()?;
        Some(Tok::Float(if negative { -value } else { value }))
    } else if body.len() > 1 && body.starts_with('0') && body.chars().all(|c| c.is_ascii_digit()) {
        let value = i64::from_str_radix(&body, 8).ok()?;
        Some(Tok::Int(if negative { -value } else { value }))
    } else {
        let value: i64 = body.parse().ok()?;
        Some(Tok::Int(if negative { -value } else { value }))
    }
}

fn parse_quoted(source: &str, start: usize) -> Result<(String, usize), String> {
    let mut out = String::new();
    let mut pos = start + 1;
    while pos < source.len() {
        let ch = char_at(source, pos).expect("in bounds");
        pos += ch.len_utf8();
        match ch {
            '"' => return Ok((out, pos)),
            '\\' => {
                let escape =
                    char_at(source, pos).ok_or_else(|| "unterminated escape".to_owned())?;
                pos += escape.len_utf8();
                match escape {
                    'a' => out.push('\u{07}'),
                    'b' => out.push('\u{08}'),
                    'f' => out.push('\u{0c}'),
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    'v' => out.push('\u{0b}'),
                    '\\' => out.push('\\'),
                    '\'' => out.push('\''),
                    '"' => out.push('"'),
                    'x' => {
                        let (value, next) = read_hex(source, pos, 2)?;
                        out.push(to_char(value)?);
                        pos = next;
                    }
                    'u' => {
                        let (value, next) = read_hex(source, pos, 4)?;
                        out.push(to_char(value)?);
                        pos = next;
                    }
                    'U' => {
                        let (value, next) = read_hex(source, pos, 8)?;
                        out.push(to_char(value)?);
                        pos = next;
                    }
                    digit @ '0'..='7' => {
                        let mut value = digit as u32 - '0' as u32;
                        let mut count = 1;
                        while count < 3 {
                            match char_at(source, pos) {
                                Some(next @ '0'..='7') => {
                                    value = value * 8 + (next as u32 - '0' as u32);
                                    pos += 1;
                                    count += 1;
                                }
                                _ => break,
                            }
                        }
                        out.push(to_char(value)?);
                    }
                    other => {
                        return Err(format!("invalid escape \"\\{other}\""));
                    }
                }
            }
            _ => out.push(ch),
        }
    }
    Err("unclosed quoted string".to_owned())
}

fn read_hex(source: &str, mut pos: usize, count: usize) -> Result<(u32, usize), String> {
    let mut value = 0u32;
    for _ in 0..count {
        let ch = char_at(source, pos).ok_or_else(|| "short hex escape".to_owned())?;
        let digit = ch
            .to_digit(16)
            .ok_or_else(|| format!("invalid hex digit \"{ch}\""))?;
        value = value * 16 + digit;
        pos += ch.len_utf8();
    }
    Ok((value, pos))
}

fn to_char(value: u32) -> Result<char, String> {
    char::from_u32(value).ok_or_else(|| format!("invalid unicode code point {value:#x}"))
}
