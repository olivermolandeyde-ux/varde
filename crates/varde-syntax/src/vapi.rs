// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Parser for `.vapi` files, the machine-readable host contract
//! (docs/tindr-api.md). The format:
//!
//! ```text
//! contract 0.2
//! module tindr
//! handle Log
//! fn log_write(log: Log, ptr: i32, len: i32)
//! async fn file_read(file: File, ptr: i32, len: i32, offset: i64) -> i32
//! event resume(op: i32, status: i32, value: i64)
//! ```
//!
//! `fn` is a function the host provides; its first parameter must be a
//! handle. `event` is a function the app exports and the host calls.

use crate::lexer::{Token, TokenKind, lex};
use crate::{Diagnostic, Span};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Api {
    pub version: String,
    pub module: String,
    pub handles: Vec<String>,
    pub fns: Vec<ApiFn>,
    pub events: Vec<ApiFn>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Returns at once.
    Sync,
    /// Returns an operation id; the result arrives through `resume`.
    Async,
    /// May wait before returning; only callable from `blocking` code.
    Blocking,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiFn {
    pub name: String,
    pub mode: Mode,
    pub params: Vec<(String, ApiType)>,
    pub ret: Option<ApiType>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiType {
    I32,
    I64,
    F64,
    Handle(String),
}

type R<T> = Result<T, Diagnostic>;

struct Parser<'a> {
    src: &'a str,
    tokens: Vec<Token>,
    pos: usize,
    api: Api,
}

/// Parses and validates one `.vapi` file.
pub fn parse_vapi(src: &str) -> R<Api> {
    let api = Api {
        version: String::new(),
        module: String::new(),
        handles: Vec::new(),
        fns: Vec::new(),
        events: Vec::new(),
    };
    let mut p = Parser {
        src,
        tokens: lex(src)?.tokens,
        pos: 0,
        api,
    };
    p.file()?;
    Ok(p.api)
}

impl Parser<'_> {
    fn peek(&self) -> &Token {
        // The token list always ends with Eof and `bump` never passes it.
        &self.tokens[self.pos]
    }

    fn bump(&mut self) -> Token {
        let token = self.tokens[self.pos].clone();
        if token.kind != TokenKind::Eof {
            self.pos += 1;
        }
        token
    }

    fn error<T>(&self, message: impl Into<String>) -> R<T> {
        Err(Diagnostic::new(self.peek().span, message))
    }

    fn eat(&mut self, sym: &str) -> bool {
        let hit = matches!(self.peek().kind, TokenKind::Sym(s) if s == sym);
        if hit {
            self.pos += 1;
        }
        hit
    }

    fn expect(&mut self, sym: &str) -> R<()> {
        if self.eat(sym) {
            Ok(())
        } else {
            self.error(format!("expected '{sym}'"))
        }
    }

    fn word(&mut self, what: &str) -> R<String> {
        match self.bump().kind {
            TokenKind::Ident(name) => Ok(name),
            _ => {
                self.pos = self.pos.saturating_sub(1);
                self.error(format!("expected {what}"))
            }
        }
    }

    fn keyword(&mut self, word: &str) -> R<()> {
        if matches!(&self.peek().kind, TokenKind::Ident(w) if w == word) {
            self.pos += 1;
            Ok(())
        } else {
            self.error(format!("expected '{word}'"))
        }
    }

    fn file(&mut self) -> R<()> {
        self.keyword("contract")?;
        let version = self.bump();
        if !matches!(version.kind, TokenKind::Float(_) | TokenKind::Int(_)) {
            return Err(Diagnostic::new(
                version.span,
                "expected a version number like 0.2",
            ));
        }
        self.api.version = self.src[version.span.start..version.span.end].to_string();
        self.keyword("module")?;
        self.api.module = self.word("a module name")?;
        while self.peek().kind != TokenKind::Eof {
            if !self.peek().nl_before {
                return self.error("expected a line break before this declaration");
            }
            self.decl()?;
        }
        Ok(())
    }

    fn decl(&mut self) -> R<()> {
        let span = self.peek().span;
        let is = |p: &Self, w: &str| matches!(&p.peek().kind, TokenKind::Ident(x) if x == w);
        if is(self, "handle") {
            self.bump();
            let name = self.word("a handle type name")?;
            if self.api.handles.contains(&name) {
                return Err(Diagnostic::new(
                    span,
                    format!("handle '{name}' is declared twice"),
                ));
            }
            self.api.handles.push(name);
            return Ok(());
        }
        let event = is(self, "event");
        let mode = if event {
            self.bump();
            Mode::Sync
        } else {
            let mode = if self.eat("async") {
                Mode::Async
            } else if self.eat("blocking") {
                Mode::Blocking
            } else {
                Mode::Sync
            };
            if !self.eat("fn") {
                return self.error("expected 'handle', 'fn', 'async fn', 'blocking fn' or 'event'");
            }
            mode
        };
        let name = self.word("a function name")?;
        self.expect("(")?;
        let mut params: Vec<(String, ApiType)> = Vec::new();
        while !self.eat(")") {
            if !params.is_empty() {
                self.expect(",")?;
            }
            let param = self.word("a parameter name")?;
            self.expect(":")?;
            params.push((param, self.ty()?));
        }
        let ret = if self.eat("->") {
            Some(self.ty()?)
        } else {
            None
        };
        let known = self
            .api
            .fns
            .iter()
            .chain(&self.api.events)
            .any(|f| f.name == name);
        if known {
            return Err(Diagnostic::new(span, format!("'{name}' is declared twice")));
        }
        let f = ApiFn {
            name,
            mode,
            params,
            ret,
            span,
        };
        if event {
            self.api.events.push(f);
        } else if !matches!(f.params.first(), Some((_, ApiType::Handle(_)))) {
            let message = format!(
                "host function '{}' must take a handle as its first parameter",
                f.name
            );
            return Err(Diagnostic::new(span, message));
        } else {
            self.api.fns.push(f);
        }
        Ok(())
    }

    fn ty(&mut self) -> R<ApiType> {
        let span = self.peek().span;
        let name = self.word("a type: i32, i64, f64 or a handle")?;
        Ok(match name.as_str() {
            "i32" => ApiType::I32,
            "i64" => ApiType::I64,
            "f64" => ApiType::F64,
            _ if self.api.handles.contains(&name) => ApiType::Handle(name),
            _ => {
                let message = format!("unknown type '{name}'; declare it with 'handle {name}'");
                return Err(Diagnostic::new(span, message));
            }
        })
    }
}
