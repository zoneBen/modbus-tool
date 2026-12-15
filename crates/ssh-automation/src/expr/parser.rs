//! Recursive-descent parser for the expr-lang-compatible expression syntax.
//!
//! The AST intentionally mirrors the operations sshtool conditions rely on.
//! Unknown identifiers are *not* rejected here if they merely appear as the
//! callee of a call (the evaluator reports them as unknown functions).

use crate::error::{EngineError, Result};
use crate::value::Value;

use super::lexer::{Token, TokenKind, lex};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    Not,
    Neg,
    Pos,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
    In,
    NotIn,
    Contains,
    StartsWith,
    EndsWith,
    Matches,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Coalesce,
}

#[derive(Clone, Debug)]
#[allow(dead_code)] // positions are kept for diagnostics on every variant
pub enum Expr {
    Literal(Value, u32, u32),
    Ident {
        name: String,
        line: u32,
        col: u32,
    },
    List(Vec<Expr>, u32, u32),
    Map(Vec<(Expr, Expr)>, u32, u32),
    Unary {
        op: UnOp,
        expr: Box<Expr>,
        line: u32,
        col: u32,
    },
    Binary {
        op: BinOp,
        left: Box<Expr>,
        right: Box<Expr>,
        line: u32,
        col: u32,
    },
    Ternary {
        cond: Box<Expr>,
        then: Box<Expr>,
        otherwise: Box<Expr>,
        line: u32,
        col: u32,
    },
    Member {
        base: Box<Expr>,
        name: String,
        safe: bool,
        line: u32,
        col: u32,
    },
    Index {
        base: Box<Expr>,
        index: Box<Expr>,
        safe: bool,
        line: u32,
        col: u32,
    },
    Call {
        name: String,
        args: Vec<Expr>,
        line: u32,
        col: u32,
    },
}

/// Parse `source` into an expression tree.
pub fn parse(source: &str) -> Result<Expr> {
    let tokens = lex(source)?;
    let mut parser = Parser { tokens, pos: 0 };
    let expr = parser.parse_expr()?;
    if !matches!(parser.current().kind, TokenKind::Eof) {
        let token = parser.current();
        return Err(parser.error_at("表达式末尾有多余的内容", token.line, token.col));
    }
    Ok(expr)
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn current(&self) -> &Token {
        let index = self.pos.min(self.tokens.len().saturating_sub(1));
        &self.tokens[index]
    }

    fn peek_at(&self, offset: usize) -> &Token {
        let index = (self.pos + offset).min(self.tokens.len().saturating_sub(1));
        &self.tokens[index]
    }

    fn bump(&mut self) -> Token {
        let token = self.current().clone();
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        token
    }

    fn here(&self) -> (u32, u32) {
        let token = self.current();
        (token.line, token.col)
    }

    fn is(&self, kind: &TokenKind) -> bool {
        self.current().kind == *kind
    }

    fn eat(&mut self, kind: &TokenKind) -> bool {
        if self.is(kind) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn is_ident(&self, text: &str) -> bool {
        self.current().is_ident(text)
    }

    fn eat_ident(&mut self, text: &str) -> bool {
        if self.is_ident(text) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn error_at(&self, message: impl Into<String>, line: u32, col: u32) -> EngineError {
        EngineError::new(format!("语法错误: {} ({}:{})", message.into(), line, col))
    }

    fn expect(&mut self, kind: &TokenKind, what: &str) -> Result<Token> {
        if self.is(kind) {
            Ok(self.bump())
        } else {
            let token = self.current();
            Err(self.error_at(
                format!("期望 {what}，得到 {}", describe(&token.kind)),
                token.line,
                token.col,
            ))
        }
    }

    // expression := ternary
    fn parse_expr(&mut self) -> Result<Expr> {
        self.parse_ternary()
    }

    fn parse_ternary(&mut self) -> Result<Expr> {
        let (line, col) = self.here();
        let cond = self.parse_coalesce()?;
        if self.eat(&TokenKind::Question) {
            let then = self.parse_expr()?;
            self.expect(&TokenKind::Colon, "':'")?;
            let otherwise = self.parse_ternary()?;
            return Ok(Expr::Ternary {
                cond: Box::new(cond),
                then: Box::new(then),
                otherwise: Box::new(otherwise),
                line,
                col,
            });
        }
        Ok(cond)
    }

    fn parse_coalesce(&mut self) -> Result<Expr> {
        let mut left = self.parse_or()?;
        while self.eat(&TokenKind::Coalesce) {
            let (line, col) = self.here();
            let right = self.parse_or()?;
            left = Expr::Binary {
                op: BinOp::Coalesce,
                left: Box::new(left),
                right: Box::new(right),
                line,
                col,
            };
        }
        Ok(left)
    }

    fn parse_or(&mut self) -> Result<Expr> {
        let mut left = self.parse_and()?;
        loop {
            let (line, col) = self.here();
            let matched = self.eat(&TokenKind::OrOr) || self.eat_ident("or");
            if !matched {
                break;
            }
            let right = self.parse_and()?;
            left = Expr::Binary {
                op: BinOp::Or,
                left: Box::new(left),
                right: Box::new(right),
                line,
                col,
            };
        }
        Ok(left)
    }

    fn parse_and(&mut self) -> Result<Expr> {
        let mut left = self.parse_comparison()?;
        loop {
            let (line, col) = self.here();
            let matched = self.eat(&TokenKind::AndAnd) || self.eat_ident("and");
            if !matched {
                break;
            }
            let right = self.parse_comparison()?;
            left = Expr::Binary {
                op: BinOp::And,
                left: Box::new(left),
                right: Box::new(right),
                line,
                col,
            };
        }
        Ok(left)
    }

    fn parse_comparison(&mut self) -> Result<Expr> {
        let mut left = self.parse_additive()?;
        loop {
            let (line, col) = self.here();
            let op = if self.eat(&TokenKind::EqEq) {
                Some(BinOp::Eq)
            } else if self.eat(&TokenKind::NotEq) {
                Some(BinOp::Ne)
            } else if self.eat(&TokenKind::Le) {
                Some(BinOp::Le)
            } else if self.eat(&TokenKind::Lt) {
                Some(BinOp::Lt)
            } else if self.eat(&TokenKind::Ge) {
                Some(BinOp::Ge)
            } else if self.eat(&TokenKind::Gt) {
                Some(BinOp::Gt)
            } else if self.is_ident("not") && self.peek_at(1).is_ident("in") {
                self.bump();
                self.bump();
                Some(BinOp::NotIn)
            } else if self.eat_ident("in") {
                Some(BinOp::In)
            } else if self.eat_ident("contains") {
                Some(BinOp::Contains)
            } else if self.eat_ident("startsWith") {
                Some(BinOp::StartsWith)
            } else if self.eat_ident("endsWith") {
                Some(BinOp::EndsWith)
            } else if self.eat_ident("matches") {
                Some(BinOp::Matches)
            } else {
                None
            };
            let Some(op) = op else {
                break;
            };
            let right = self.parse_additive()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
                line,
                col,
            };
        }
        Ok(left)
    }

    fn parse_additive(&mut self) -> Result<Expr> {
        let mut left = self.parse_multiplicative()?;
        loop {
            let (line, col) = self.here();
            let op = if self.eat(&TokenKind::Plus) {
                Some(BinOp::Add)
            } else if self.eat(&TokenKind::Minus) {
                Some(BinOp::Sub)
            } else {
                None
            };
            let Some(op) = op else {
                break;
            };
            let right = self.parse_multiplicative()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
                line,
                col,
            };
        }
        Ok(left)
    }

    fn parse_multiplicative(&mut self) -> Result<Expr> {
        let mut left = self.parse_unary()?;
        loop {
            let (line, col) = self.here();
            let op = if self.eat(&TokenKind::Star) {
                Some(BinOp::Mul)
            } else if self.eat(&TokenKind::Slash) {
                Some(BinOp::Div)
            } else if self.eat(&TokenKind::Percent) {
                Some(BinOp::Mod)
            } else {
                None
            };
            let Some(op) = op else {
                break;
            };
            let right = self.parse_unary()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
                line,
                col,
            };
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Expr> {
        let (line, col) = self.here();
        if self.eat(&TokenKind::Not) || self.eat_ident("not") {
            let expr = self.parse_unary()?;
            return Ok(Expr::Unary {
                op: UnOp::Not,
                expr: Box::new(expr),
                line,
                col,
            });
        }
        if self.eat(&TokenKind::Minus) {
            let expr = self.parse_unary()?;
            return Ok(Expr::Unary {
                op: UnOp::Neg,
                expr: Box::new(expr),
                line,
                col,
            });
        }
        if self.eat(&TokenKind::Plus) {
            let expr = self.parse_unary()?;
            return Ok(Expr::Unary {
                op: UnOp::Pos,
                expr: Box::new(expr),
                line,
                col,
            });
        }
        self.parse_postfix()
    }

    fn parse_postfix(&mut self) -> Result<Expr> {
        let mut expr = self.parse_primary()?;
        loop {
            if self.is(&TokenKind::Dot) || self.is(&TokenKind::SafeDot) {
                let safe = self.is(&TokenKind::SafeDot);
                let (line, col) = self.here();
                self.bump();
                let name = match self.bump().kind {
                    TokenKind::Ident(name) => name,
                    other => {
                        return Err(self.error_at(
                            format!("期望字段名，得到 {}", describe(&other)),
                            line,
                            col,
                        ));
                    }
                };
                expr = Expr::Member {
                    base: Box::new(expr),
                    name,
                    safe,
                    line,
                    col,
                };
            } else if self.is(&TokenKind::LBracket) {
                let (line, col) = self.here();
                self.bump();
                let index = self.parse_expr()?;
                self.expect(&TokenKind::RBracket, "']'")?;
                expr = Expr::Index {
                    base: Box::new(expr),
                    index: Box::new(index),
                    safe: false,
                    line,
                    col,
                };
            } else {
                break;
            }
        }
        Ok(expr)
    }

    fn parse_primary(&mut self) -> Result<Expr> {
        let (line, col) = self.here();
        match self.current().kind.clone() {
            TokenKind::Int(value) => {
                self.bump();
                Ok(Expr::Literal(Value::Int(value), line, col))
            }
            TokenKind::Float(value) => {
                self.bump();
                Ok(Expr::Literal(Value::Float(value), line, col))
            }
            TokenKind::Str(value) => {
                self.bump();
                Ok(Expr::Literal(Value::String(value), line, col))
            }
            TokenKind::Ident(name) => {
                match name.as_str() {
                    "true" => {
                        self.bump();
                        return Ok(Expr::Literal(Value::Bool(true), line, col));
                    }
                    "false" => {
                        self.bump();
                        return Ok(Expr::Literal(Value::Bool(false), line, col));
                    }
                    "nil" | "null" => {
                        self.bump();
                        return Ok(Expr::Literal(Value::Null, line, col));
                    }
                    _ => {}
                }
                self.bump();
                if self.is(&TokenKind::LParen) {
                    self.bump();
                    let mut args = Vec::new();
                    if !self.is(&TokenKind::RParen) {
                        loop {
                            args.push(self.parse_expr()?);
                            if self.eat(&TokenKind::Comma) {
                                if self.is(&TokenKind::RParen) {
                                    break;
                                }
                                continue;
                            }
                            break;
                        }
                    }
                    self.expect(&TokenKind::RParen, "')'")?;
                    Ok(Expr::Call {
                        name,
                        args,
                        line,
                        col,
                    })
                } else {
                    Ok(Expr::Ident { name, line, col })
                }
            }
            TokenKind::LParen => {
                self.bump();
                let expr = self.parse_expr()?;
                self.expect(&TokenKind::RParen, "')'")?;
                Ok(expr)
            }
            TokenKind::LBracket => {
                self.bump();
                let mut items = Vec::new();
                if !self.is(&TokenKind::RBracket) {
                    loop {
                        items.push(self.parse_expr()?);
                        if self.eat(&TokenKind::Comma) {
                            if self.is(&TokenKind::RBracket) {
                                break;
                            }
                            continue;
                        }
                        break;
                    }
                }
                self.expect(&TokenKind::RBracket, "']'")?;
                Ok(Expr::List(items, line, col))
            }
            TokenKind::LBrace => self.parse_map(line, col),
            other => Err(self.error_at(format!("意外的 {}", describe(&other)), line, col)),
        }
    }

    fn parse_map(&mut self, line: u32, col: u32) -> Result<Expr> {
        self.expect(&TokenKind::LBrace, "'{'")?;
        let mut entries = Vec::new();
        if !self.is(&TokenKind::RBrace) {
            loop {
                let key = if matches!(self.current().kind, TokenKind::Ident(_))
                    && self.peek_at(1).kind == TokenKind::Colon
                {
                    let key_line = self.current().line;
                    let key_col = self.current().col;
                    let name = match self.bump().kind {
                        TokenKind::Ident(name) => name,
                        _ => unreachable!("checked identifier"),
                    };
                    self.bump(); // ':'
                    Expr::Literal(Value::String(name), key_line, key_col)
                } else {
                    let key = self.parse_expr()?;
                    self.expect(&TokenKind::Colon, "':'")?;
                    key
                };
                let value = self.parse_expr()?;
                entries.push((key, value));
                if self.eat(&TokenKind::Comma) {
                    if self.is(&TokenKind::RBrace) {
                        break;
                    }
                    continue;
                }
                break;
            }
        }
        self.expect(&TokenKind::RBrace, "'}'")?;
        Ok(Expr::Map(entries, line, col))
    }
}

fn describe(kind: &TokenKind) -> String {
    match kind {
        TokenKind::Ident(name) => format!("标识符 {name:?}"),
        TokenKind::Int(value) => format!("整数 {value}"),
        TokenKind::Float(value) => format!("浮点数 {value}"),
        TokenKind::Str(_) => "字符串".to_owned(),
        TokenKind::Eof => "表达式结尾".to_owned(),
        other => format!("{other:?}"),
    }
}

/// Collect identifiers referenced by `expr` in first-seen order, deduplicated.
///
/// Callee names of function calls are intentionally excluded: they name
/// builtins/host functions, not variables that could be reported by snapshot.
pub fn collect_names(expr: &Expr) -> Vec<String> {
    let mut collector = NameCollector { names: Vec::new() };
    collector.visit(expr);
    collector.names
}

struct NameCollector {
    names: Vec<String>,
}

impl NameCollector {
    fn visit(&mut self, expr: &Expr) {
        match expr {
            Expr::Literal(_, _, _) => {}
            Expr::Ident { name, .. } => {
                if !self.names.iter().any(|existing| existing == name) {
                    self.names.push(name.clone());
                }
            }
            Expr::List(items, _, _) => {
                for item in items {
                    self.visit(item);
                }
            }
            Expr::Map(entries, _, _) => {
                for (key, value) in entries {
                    self.visit(key);
                    self.visit(value);
                }
            }
            Expr::Unary { expr, .. } => self.visit(expr),
            Expr::Binary { left, right, .. } => {
                self.visit(left);
                self.visit(right);
            }
            Expr::Ternary {
                cond,
                then,
                otherwise,
                ..
            } => {
                self.visit(cond);
                self.visit(then);
                self.visit(otherwise);
            }
            Expr::Member { base, .. } => self.visit(base),
            Expr::Index { base, index, .. } => {
                self.visit(base);
                self.visit(index);
            }
            Expr::Call { args, .. } => {
                for arg in args {
                    self.visit(arg);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_precedence() {
        let expr = parse("1 + 2 * 3 == 7 and not false").unwrap();
        match expr {
            Expr::Binary { op: BinOp::And, .. } => {}
            other => panic!("unexpected AST: {other:?}"),
        }
    }

    #[test]
    fn rejects_trailing_tokens() {
        assert!(parse("1 2").is_err());
        assert!(parse("mem_percent < (80").is_err());
    }

    #[test]
    fn collects_names_in_order() {
        let expr = parse("a == 1 && b == a").unwrap();
        assert_eq!(collect_names(&expr), vec!["a", "b"]);
    }
}
