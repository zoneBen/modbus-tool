//! Tokenizer for the expr-lang-compatible expression syntax.
//!
//! The lexer is intentionally small: expressions are authored inside YAML
//! files and only need the literal, operator and punctuation forms that
//! `expr-lang` accepts for sshtool conditions, loops and assertions.

use crate::error::{EngineError, Result};

#[derive(Clone, Debug, PartialEq)]
pub enum TokenKind {
    Ident(String),
    Int(i64),
    Float(f64),
    Str(String),
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Comma,
    Colon,
    Question,
    Dot,
    SafeDot,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    EqEq,
    NotEq,
    Lt,
    Le,
    Gt,
    Ge,
    Not,
    AndAnd,
    OrOr,
    Coalesce,
    Eof,
}

#[derive(Clone, Debug)]
pub struct Token {
    pub kind: TokenKind,
    pub line: u32,
    pub col: u32,
}

impl Token {
    pub fn is_ident(&self, text: &str) -> bool {
        matches!(&self.kind, TokenKind::Ident(name) if name == text)
    }
}

/// Tokenize `source`, returning an error with line/column on malformed input.
pub fn lex(source: &str) -> Result<Vec<Token>> {
    Lexer::new(source).run()
}

struct Lexer {
    chars: Vec<char>,
    pos: usize,
    line: u32,
    col: u32,
}

impl Lexer {
    fn new(source: &str) -> Self {
        Self {
            chars: source.chars().collect(),
            pos: 0,
            line: 1,
            col: 1,
        }
    }

    fn peek(&self, offset: usize) -> Option<char> {
        self.chars.get(self.pos + offset).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let ch = self.chars.get(self.pos).copied()?;
        self.pos += 1;
        if ch == '\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(ch)
    }

    fn error_at(&self, message: impl Into<String>, line: u32, col: u32) -> EngineError {
        EngineError::new(format!("{} ({}:{})", message.into(), line, col))
    }

    fn run(mut self) -> Result<Vec<Token>> {
        let mut tokens = Vec::new();
        loop {
            self.skip_trivia()?;
            let line = self.line;
            let col = self.col;
            let Some(ch) = self.peek(0) else {
                tokens.push(Token {
                    kind: TokenKind::Eof,
                    line,
                    col,
                });
                break;
            };
            let kind = if ch.is_ascii_digit() {
                self.number()?
            } else if ch.is_alphabetic() || ch == '_' {
                self.identifier()
            } else if ch == '"' || ch == '\'' {
                self.string(ch)?
            } else if ch == '`' {
                self.raw_string()?
            } else {
                self.punct()?
            };
            tokens.push(Token { kind, line, col });
        }
        Ok(tokens)
    }

    fn skip_trivia(&mut self) -> Result<()> {
        loop {
            match self.peek(0) {
                Some(ch) if ch.is_whitespace() => {
                    self.bump();
                }
                Some('/') if self.peek(1) == Some('/') => {
                    while let Some(ch) = self.peek(0) {
                        if ch == '\n' {
                            break;
                        }
                        self.bump();
                    }
                }
                Some('/') if self.peek(1) == Some('*') => {
                    let line = self.line;
                    let col = self.col;
                    self.bump();
                    self.bump();
                    loop {
                        match self.bump() {
                            Some('*') if self.peek(0) == Some('/') => {
                                self.bump();
                                break;
                            }
                            Some(_) => {}
                            None => {
                                return Err(self.error_at("块注释未闭合", line, col));
                            }
                        }
                    }
                }
                _ => return Ok(()),
            }
        }
    }

    fn number(&mut self) -> Result<TokenKind> {
        let line = self.line;
        let col = self.col;

        if self.peek(0) == Some('0') && matches!(self.peek(1), Some('x') | Some('X')) {
            self.bump();
            self.bump();
            let mut digits = String::new();
            while let Some(ch) = self.peek(0) {
                if ch.is_ascii_hexdigit() {
                    digits.push(ch);
                    self.bump();
                } else {
                    break;
                }
            }
            if digits.is_empty() {
                return Err(self.error_at("十六进制整数缺少数字", line, col));
            }
            let value = i64::from_str_radix(&digits, 16)
                .map_err(|_| self.error_at(format!("整数 0x{digits} 超出范围"), line, col))?;
            return Ok(TokenKind::Int(value));
        }

        let mut text = String::new();
        while let Some(ch) = self.peek(0) {
            if ch.is_ascii_digit() {
                text.push(ch);
                self.bump();
            } else {
                break;
            }
        }

        let mut is_float = false;
        if self.peek(0) == Some('.') && matches!(self.peek(1), Some(ch) if ch.is_ascii_digit()) {
            is_float = true;
            text.push('.');
            self.bump();
            while let Some(ch) = self.peek(0) {
                if ch.is_ascii_digit() {
                    text.push(ch);
                    self.bump();
                } else {
                    break;
                }
            }
        }

        if matches!(self.peek(0), Some('e') | Some('E')) {
            let sign_offset = if matches!(self.peek(1), Some('+') | Some('-')) {
                2
            } else {
                1
            };
            if matches!(self.peek(sign_offset), Some(ch) if ch.is_ascii_digit()) {
                is_float = true;
                text.push('e');
                self.bump();
                if matches!(self.peek(0), Some('+') | Some('-'))
                    && let Some(sign) = self.bump()
                {
                    text.push(sign);
                }
                while let Some(ch) = self.peek(0) {
                    if ch.is_ascii_digit() {
                        text.push(ch);
                        self.bump();
                    } else {
                        break;
                    }
                }
            }
        }

        if is_float {
            let value: f64 = text
                .parse()
                .map_err(|_| self.error_at(format!("非法浮点数 {text}"), line, col))?;
            Ok(TokenKind::Float(value))
        } else {
            let value: i64 = text
                .parse()
                .map_err(|_| self.error_at(format!("非法整数 {text}"), line, col))?;
            Ok(TokenKind::Int(value))
        }
    }

    fn identifier(&mut self) -> TokenKind {
        let mut name = String::new();
        while let Some(ch) = self.peek(0) {
            if ch.is_alphanumeric() || ch == '_' {
                name.push(ch);
                self.bump();
            } else {
                break;
            }
        }
        TokenKind::Ident(name)
    }

    fn string(&mut self, quote: char) -> Result<TokenKind> {
        let line = self.line;
        let col = self.col;
        self.bump(); // opening quote
        let mut out = String::new();
        loop {
            let Some(ch) = self.peek(0) else {
                return Err(self.error_at("字符串未闭合", line, col));
            };
            if ch == quote {
                self.bump();
                break;
            }
            if ch == '\n' {
                return Err(self.error_at("字符串不能跨行", line, col));
            }
            if ch == '\\' {
                self.bump();
                out.push(self.escape(quote, line, col)?);
                continue;
            }
            out.push(ch);
            self.bump();
        }
        Ok(TokenKind::Str(out))
    }

    fn raw_string(&mut self) -> Result<TokenKind> {
        let line = self.line;
        let col = self.col;
        self.bump(); // opening backtick
        let mut out = String::new();
        loop {
            match self.bump() {
                Some('`') => break,
                Some(ch) => out.push(ch),
                None => return Err(self.error_at("原始字符串未闭合", line, col)),
            }
        }
        Ok(TokenKind::Str(out))
    }

    fn escape(&mut self, quote: char, line: u32, col: u32) -> Result<char> {
        let Some(ch) = self.bump() else {
            return Err(self.error_at("字符串未闭合", line, col));
        };
        let value = match ch {
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            '0' => '\0',
            'b' => '\u{0008}',
            'f' => '\u{000c}',
            'v' => '\u{000b}',
            'a' => '\u{0007}',
            '\\' => '\\',
            '\'' => '\'',
            '"' => '"',
            '`' => '`',
            'x' => {
                let code = self.read_hex(2, line, col)?;
                char::from_u32(code).ok_or_else(|| self.error_at("非法 \\x 转义", line, col))?
            }
            'u' => {
                let code = self.read_hex(4, line, col)?;
                char::from_u32(code).ok_or_else(|| self.error_at("非法 \\u 转义", line, col))?
            }
            'U' => {
                let code = self.read_hex(8, line, col)?;
                char::from_u32(code).ok_or_else(|| self.error_at("非法 \\U 转义", line, col))?
            }
            // Keep the escaped character itself for unknown escapes rather
            // than failing on regex fragments such as `\d`.
            other => other,
        };
        if value == quote {
            return Ok(value);
        }
        Ok(value)
    }

    fn read_hex(&mut self, count: usize, line: u32, col: u32) -> Result<u32> {
        let mut digits = String::new();
        for _ in 0..count {
            let Some(ch) = self.bump() else {
                return Err(self.error_at("转义序列不完整", line, col));
            };
            if !ch.is_ascii_hexdigit() {
                return Err(self.error_at("转义序列中的十六进制数字非法", line, col));
            }
            digits.push(ch);
        }
        u32::from_str_radix(&digits, 16)
            .map_err(|_| self.error_at("转义序列中的十六进制数字非法", line, col))
    }

    fn punct(&mut self) -> Result<TokenKind> {
        let line = self.line;
        let col = self.col;
        let ch = self.bump().expect("punct called at eof");
        Ok(match ch {
            '(' => TokenKind::LParen,
            ')' => TokenKind::RParen,
            '[' => TokenKind::LBracket,
            ']' => TokenKind::RBracket,
            '{' => TokenKind::LBrace,
            '}' => TokenKind::RBrace,
            ',' => TokenKind::Comma,
            ':' => TokenKind::Colon,
            '?' => {
                if self.peek(0) == Some('.') {
                    self.bump();
                    TokenKind::SafeDot
                } else if self.peek(0) == Some('?') {
                    self.bump();
                    TokenKind::Coalesce
                } else {
                    TokenKind::Question
                }
            }
            '.' => TokenKind::Dot,
            '+' => TokenKind::Plus,
            '-' => TokenKind::Minus,
            '*' => TokenKind::Star,
            '/' => TokenKind::Slash,
            '%' => TokenKind::Percent,
            '!' => {
                if self.peek(0) == Some('=') {
                    self.bump();
                    TokenKind::NotEq
                } else {
                    TokenKind::Not
                }
            }
            '=' => {
                if self.peek(0) == Some('=') {
                    self.bump();
                    TokenKind::EqEq
                } else {
                    return Err(self.error_at("单个 '=' 不是比较运算符，请用 '=='", line, col));
                }
            }
            '<' => {
                if self.peek(0) == Some('=') {
                    self.bump();
                    TokenKind::Le
                } else {
                    TokenKind::Lt
                }
            }
            '>' => {
                if self.peek(0) == Some('=') {
                    self.bump();
                    TokenKind::Ge
                } else {
                    TokenKind::Gt
                }
            }
            '&' => {
                if self.peek(0) == Some('&') {
                    self.bump();
                    TokenKind::AndAnd
                } else {
                    return Err(self.error_at("单个 '&' 不是运算符，请用 '&&'", line, col));
                }
            }
            '|' => {
                if self.peek(0) == Some('|') {
                    self.bump();
                    TokenKind::OrOr
                } else {
                    return Err(self.error_at("单个 '|' 不是运算符，请用 '||'", line, col));
                }
            }
            other => {
                return Err(self.error_at(format!("非法字符 {other:?}"), line, col));
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lexes_literals_and_operators() {
        let tokens = lex(r#"a == 'x' && b != 2.5 ? nil : [1, 2]"#).unwrap();
        assert!(tokens.iter().any(|t| t.is_ident("a")));
        assert!(tokens.iter().any(|t| matches!(t.kind, TokenKind::AndAnd)));
        assert!(
            tokens
                .iter()
                .any(|t| matches!(t.kind, TokenKind::Float(2.5)))
        );
        assert!(
            tokens
                .iter()
                .any(|t| matches!(&t.kind, TokenKind::Str(s) if s == "x"))
        );
    }

    #[test]
    fn reports_unterminated_strings() {
        assert!(lex("'abc").is_err());
    }
}
