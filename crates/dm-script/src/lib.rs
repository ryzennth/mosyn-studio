//! Lightweight, sandboxed, pure-Rust expression evaluator for animated properties.
//!
//! Avoids heavy V8 runtime overhead while enforcing strict step and recursion budgets
//! so buggy or untrusted expressions can never freeze the desktop editor.

use std::collections::HashMap;

use thiserror::Error;

/// Structured errors returned by [`eval_expression`].
#[derive(Debug, Error, Clone, PartialEq)]
pub enum ScriptError {
    #[error("syntax error at position {pos}: {message}")]
    Syntax { pos: usize, message: String },

    #[error("unknown identifier: '{0}'")]
    UnknownIdentifier(String),

    #[error("unknown function: '{0}'")]
    UnknownFunction(String),

    #[error("function '{name}' expected {expected} args, got {got}")]
    ArityMismatch {
        name: String,
        expected: usize,
        got: usize,
    },

    #[error("expression exceeded safety step limit ({0})")]
    StepLimitExceeded(usize),

    #[error("expression exceeded maximum recursion depth ({0})")]
    RecursionLimitExceeded(usize),
}

/// Evaluation environment exposed to expressions.
#[derive(Debug, Clone)]
pub struct ScriptContext {
    pub time: f64,
    pub duration: f64,
    pub index: f64,
    pub value: f64,
    pub fps: f64,
    pub max_steps: usize,
    pub max_depth: usize,
    pub globals: HashMap<String, f64>,
}

impl Default for ScriptContext {
    fn default() -> Self {
        Self {
            time: 0.0,
            duration: 1.0,
            index: 0.0,
            value: 0.0,
            fps: 30.0,
            max_steps: 4096,
            max_depth: 64,
            globals: HashMap::new(),
        }
    }
}

impl ScriptContext {
    fn lookup(&self, name: &str) -> Option<f64> {
        match name {
            "time" | "t" => Some(self.time),
            "duration" | "dur" => Some(self.duration),
            "index" | "i" => Some(self.index),
            "value" | "v" => Some(self.value),
            "fps" => Some(self.fps),
            "pi" | "PI" => Some(std::f64::consts::PI),
            "tau" | "TAU" => Some(std::f64::consts::TAU),
            _ => self.globals.get(name).copied(),
        }
    }
}

/// Evaluates a numeric expression within the strict safety limits of `ctx`.
pub fn eval_expression(source: &str, ctx: &ScriptContext) -> Result<f64, ScriptError> {
    let tokens = tokenize(source)?;
    let mut parser = Parser {
        tokens: &tokens,
        pos: 0,
        ctx,
        steps: 0,
        depth: 0,
    };
    let val = parser.parse_ternary()?;
    if parser.pos < parser.tokens.len() {
        return Err(ScriptError::Syntax {
            pos: parser.tokens[parser.pos].pos,
            message: "unexpected trailing token".to_string(),
        });
    }
    Ok(if val.is_finite() { val } else { 0.0 })
}

#[derive(Debug, Clone)]
enum TokenKind {
    Number(f64),
    Ident(String),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    LParen,
    RParen,
    Comma,
    Question,
    Colon,
    Bang,
    EqEq,
    NotEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    AndAnd,
    OrOr,
}

#[derive(Debug, Clone)]
struct Token {
    kind: TokenKind,
    pos: usize,
}

fn tokenize(src: &str) -> Result<Vec<Token>, ScriptError> {
    let bytes = src.as_bytes();
    let mut i = 0_usize;
    let mut out = Vec::new();
    while i < bytes.len() {
        let ch = bytes[i] as char;
        if ch.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        let start = i;
        if ch.is_ascii_digit() || (ch == '.' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit())
        {
            while i < bytes.len()
                && (bytes[i].is_ascii_digit() || bytes[i] == b'.')
            {
                i += 1;
            }
            let num: f64 = src[start..i].parse().map_err(|_| ScriptError::Syntax {
                pos: start,
                message: "invalid number literal".to_string(),
            })?;
            out.push(Token {
                kind: TokenKind::Number(num),
                pos: start,
            });
            continue;
        }
        if ch.is_ascii_alphabetic() || ch == '_' {
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_')
            {
                i += 1;
            }
            out.push(Token {
                kind: TokenKind::Ident(src[start..i].to_string()),
                pos: start,
            });
            continue;
        }
        let two = if i + 1 < bytes.len() {
            Some(&src[i..i + 2])
        } else {
            None
        };
        let (kind, len) = match two {
            Some("==") => (TokenKind::EqEq, 2),
            Some("!=") => (TokenKind::NotEq, 2),
            Some("<=") => (TokenKind::LtEq, 2),
            Some(">=") => (TokenKind::GtEq, 2),
            Some("&&") => (TokenKind::AndAnd, 2),
            Some("||") => (TokenKind::OrOr, 2),
            _ => match ch {
                '+' => (TokenKind::Plus, 1),
                '-' => (TokenKind::Minus, 1),
                '*' => (TokenKind::Star, 1),
                '/' => (TokenKind::Slash, 1),
                '%' => (TokenKind::Percent, 1),
                '(' => (TokenKind::LParen, 1),
                ')' => (TokenKind::RParen, 1),
                ',' => (TokenKind::Comma, 1),
                '?' => (TokenKind::Question, 1),
                ':' => (TokenKind::Colon, 1),
                '!' => (TokenKind::Bang, 1),
                '<' => (TokenKind::Lt, 1),
                '>' => (TokenKind::Gt, 1),
                _ => {
                    return Err(ScriptError::Syntax {
                        pos: start,
                        message: format!("unexpected character '{ch}'"),
                    });
                }
            },
        };
        out.push(Token { kind, pos: start });
        i += len;
    }
    Ok(out)
}

struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
    ctx: &'a ScriptContext,
    steps: usize,
    depth: usize,
}

impl<'a> Parser<'a> {
    fn tick(&mut self) -> Result<(), ScriptError> {
        self.steps += 1;
        if self.steps > self.ctx.max_steps {
            return Err(ScriptError::StepLimitExceeded(self.ctx.max_steps));
        }
        Ok(())
    }

    fn enter(&mut self) -> Result<(), ScriptError> {
        self.depth += 1;
        if self.depth > self.ctx.max_depth {
            return Err(ScriptError::RecursionLimitExceeded(self.ctx.max_depth));
        }
        Ok(())
    }

    fn leave(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    fn peek(&self) -> Option<&TokenKind> {
        self.tokens.get(self.pos).map(|t| &t.kind)
    }

    fn cur_pos(&self) -> usize {
        self.tokens.get(self.pos).map(|t| t.pos).unwrap_or(0)
    }

    fn parse_ternary(&mut self) -> Result<f64, ScriptError> {
        self.tick()?;
        self.enter()?;
        let cond = self.parse_or()?;
        let out = if matches!(self.peek(), Some(TokenKind::Question)) {
            self.pos += 1;
            let a = self.parse_ternary()?;
            if !matches!(self.peek(), Some(TokenKind::Colon)) {
                return Err(ScriptError::Syntax {
                    pos: self.cur_pos(),
                    message: "expected ':' in ternary expression".to_string(),
                });
            }
            self.pos += 1;
            let b = self.parse_ternary()?;
            if cond != 0.0 { a } else { b }
        } else {
            cond
        };
        self.leave();
        Ok(out)
    }

    fn parse_or(&mut self) -> Result<f64, ScriptError> {
        let mut lhs = self.parse_and()?;
        while matches!(self.peek(), Some(TokenKind::OrOr)) {
            self.tick()?;
            self.pos += 1;
            let rhs = self.parse_and()?;
            lhs = if lhs != 0.0 || rhs != 0.0 { 1.0 } else { 0.0 };
        }
        Ok(lhs)
    }

    fn parse_and(&mut self) -> Result<f64, ScriptError> {
        let mut lhs = self.parse_cmp()?;
        while matches!(self.peek(), Some(TokenKind::AndAnd)) {
            self.tick()?;
            self.pos += 1;
            let rhs = self.parse_cmp()?;
            lhs = if lhs != 0.0 && rhs != 0.0 { 1.0 } else { 0.0 };
        }
        Ok(lhs)
    }

    fn parse_cmp(&mut self) -> Result<f64, ScriptError> {
        let mut lhs = self.parse_add()?;
        loop {
            let op = match self.peek() {
                Some(TokenKind::EqEq) => 0,
                Some(TokenKind::NotEq) => 1,
                Some(TokenKind::Lt) => 2,
                Some(TokenKind::LtEq) => 3,
                Some(TokenKind::Gt) => 4,
                Some(TokenKind::GtEq) => 5,
                _ => break,
            };
            self.tick()?;
            self.pos += 1;
            let rhs = self.parse_add()?;
            lhs = match op {
                0 => f64::from((lhs - rhs).abs() <= 1e-9),
                1 => f64::from((lhs - rhs).abs() > 1e-9),
                2 => f64::from(lhs < rhs),
                3 => f64::from(lhs <= rhs),
                4 => f64::from(lhs > rhs),
                _ => f64::from(lhs >= rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_add(&mut self) -> Result<f64, ScriptError> {
        let mut lhs = self.parse_mul()?;
        loop {
            match self.peek() {
                Some(TokenKind::Plus) => {
                    self.tick()?;
                    self.pos += 1;
                    lhs += self.parse_mul()?;
                }
                Some(TokenKind::Minus) => {
                    self.tick()?;
                    self.pos += 1;
                    lhs -= self.parse_mul()?;
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self) -> Result<f64, ScriptError> {
        let mut lhs = self.parse_unary()?;
        loop {
            match self.peek() {
                Some(TokenKind::Star) => {
                    self.tick()?;
                    self.pos += 1;
                    lhs *= self.parse_unary()?;
                }
                Some(TokenKind::Slash) => {
                    self.tick()?;
                    self.pos += 1;
                    let rhs = self.parse_unary()?;
                    lhs = if rhs.abs() <= 1e-12 { 0.0 } else { lhs / rhs };
                }
                Some(TokenKind::Percent) => {
                    self.tick()?;
                    self.pos += 1;
                    let rhs = self.parse_unary()?;
                    lhs = if rhs.abs() <= 1e-12 { 0.0 } else { lhs % rhs };
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<f64, ScriptError> {
        self.tick()?;
        self.enter()?;
        let out = match self.peek() {
            Some(TokenKind::Minus) => {
                self.pos += 1;
                -self.parse_unary()?
            }
            Some(TokenKind::Plus) => {
                self.pos += 1;
                self.parse_unary()?
            }
            Some(TokenKind::Bang) => {
                self.pos += 1;
                let v = self.parse_unary()?;
                if v == 0.0 { 1.0 } else { 0.0 }
            }
            _ => self.parse_primary()?,
        };
        self.leave();
        Ok(out)
    }

    fn parse_primary(&mut self) -> Result<f64, ScriptError> {
        let Some(tok) = self.tokens.get(self.pos).cloned() else {
            return Err(ScriptError::Syntax {
                pos: self.cur_pos(),
                message: "unexpected end of expression".to_string(),
            });
        };
        match tok.kind {
            TokenKind::Number(n) => {
                self.pos += 1;
                Ok(n)
            }
            TokenKind::LParen => {
                self.pos += 1;
                let val = self.parse_ternary()?;
                if !matches!(self.peek(), Some(TokenKind::RParen)) {
                    return Err(ScriptError::Syntax {
                        pos: self.cur_pos(),
                        message: "expected ')'".to_string(),
                    });
                }
                self.pos += 1;
                Ok(val)
            }
            TokenKind::Ident(name) => {
                self.pos += 1;
                if matches!(self.peek(), Some(TokenKind::LParen)) {
                    self.pos += 1;
                    let mut args = Vec::new();
                    if !matches!(self.peek(), Some(TokenKind::RParen)) {
                        loop {
                            args.push(self.parse_ternary()?);
                            if matches!(self.peek(), Some(TokenKind::Comma)) {
                                self.pos += 1;
                            } else {
                                break;
                            }
                        }
                    }
                    if !matches!(self.peek(), Some(TokenKind::RParen)) {
                        return Err(ScriptError::Syntax {
                            pos: self.cur_pos(),
                            message: "expected ')' after function args".to_string(),
                        });
                    }
                    self.pos += 1;
                    call_builtin(&name, &args)
                } else {
                    self.ctx
                        .lookup(&name)
                        .ok_or(ScriptError::UnknownIdentifier(name))
                }
            }
            _ => Err(ScriptError::Syntax {
                pos: tok.pos,
                message: "expected expression value".to_string(),
            }),
        }
    }
}

fn check_arity(name: &str, args: &[f64], expected: usize) -> Result<(), ScriptError> {
    if args.len() != expected {
        return Err(ScriptError::ArityMismatch {
            name: name.to_string(),
            expected,
            got: args.len(),
        });
    }
    Ok(())
}

fn call_builtin(name: &str, args: &[f64]) -> Result<f64, ScriptError> {
    match name {
        "sin" => { check_arity(name, args, 1)?; Ok(args[0].sin()) }
        "cos" => { check_arity(name, args, 1)?; Ok(args[0].cos()) }
        "tan" => { check_arity(name, args, 1)?; Ok(args[0].tan()) }
        "abs" => { check_arity(name, args, 1)?; Ok(args[0].abs()) }
        "sqrt" => { check_arity(name, args, 1)?; Ok(args[0].max(0.0).sqrt()) }
        "floor" => { check_arity(name, args, 1)?; Ok(args[0].floor()) }
        "ceil" => { check_arity(name, args, 1)?; Ok(args[0].ceil()) }
        "round" => { check_arity(name, args, 1)?; Ok(args[0].round()) }
        "pow" => { check_arity(name, args, 2)?; Ok(args[0].powf(args[1])) }
        "min" => { check_arity(name, args, 2)?; Ok(args[0].min(args[1])) }
        "max" => { check_arity(name, args, 2)?; Ok(args[0].max(args[1])) }
        "clamp" => { check_arity(name, args, 3)?; Ok(args[0].clamp(args[1], args[2])) }
        "lerp" => { check_arity(name, args, 3)?; Ok(args[0] + (args[1] - args[0]) * args[2]) }
        _ => Err(ScriptError::UnknownFunction(name.to_string())),
    }
}
