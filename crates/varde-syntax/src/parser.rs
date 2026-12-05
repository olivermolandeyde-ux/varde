// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Recursive-descent parser for the grammar in docs/spec.md, section 3.
//! Stops at the first error; recovery comes in V2.

use crate::lexer::{StrPiece, Token, TokenKind, lex_all, lex_range};
use crate::*;

type R<T> = Result<T, Diagnostic>;

/// Nesting limit for expressions, types, patterns and blocks (spec §15).
const MAX_DEPTH: u32 = 100;

use crate::lexer::MAX_ERRORS;

/// Limit on the height of an expression tree. Chains like `a + b + c` or
/// `a.b.c` nest to the left without using parser stack, so they need their
/// own limit to keep later recursive passes (and `Drop`) safe.
const MAX_HEIGHT: u32 = 1000;

/// Parses a whole source file.
pub fn parse(src: &str) -> R<File> {
    let (file, mut errors) = parse_all(src);
    if errors.is_empty() {
        Ok(file)
    } else {
        Err(errors.swap_remove(0))
    }
}

/// Byte offsets of tokens whose spacing depends on what they mean. The
/// formatter needs them; nothing else does.
#[derive(Debug, Default, Clone)]
pub(crate) struct Marks {
    /// `<` and `>` that delimit generic arguments or parameters.
    pub angles: Vec<usize>,
    /// Prefix `-`, `!` and `~`.
    pub prefix: Vec<usize>,
    /// `.` that starts an implicit member or a case pattern (`.m`, `.ok(x)`).
    pub leading_dots: Vec<usize>,
    /// The `in` (or Norwegian `i`) of a `for` loop.
    pub for_in: Vec<usize>,
    /// `?` and `??` that make a type optional (they must touch the type).
    pub type_marks: Vec<usize>,
}

impl Marks {
    fn lens(&self) -> [usize; 5] {
        [
            self.angles.len(),
            self.prefix.len(),
            self.leading_dots.len(),
            self.for_in.len(),
            self.type_marks.len(),
        ]
    }

    fn truncate(&mut self, lens: [usize; 5]) {
        self.angles.truncate(lens[0]);
        self.prefix.truncate(lens[1]);
        self.leading_dots.truncate(lens[2]);
        self.for_in.truncate(lens[3]);
        self.type_marks.truncate(lens[4]);
    }
}

/// Parses a whole source file and keeps going after errors. Returns the
/// tree of everything that could be read and every error in source order.
pub fn parse_all(src: &str) -> (File, Vec<Diagnostic>) {
    let (file, errors, _, _) = parse_marked(src);
    (file, errors)
}

/// `parse_all` plus the lexer's output and the formatter's marks.
pub(crate) fn parse_marked(src: &str) -> (File, Vec<Diagnostic>, crate::Lexed, Marks) {
    let (lexed, lex_errors) = lex_all(src);
    let mut p = Parser {
        src,
        tokens: lexed.tokens.clone(),
        pos: 0,
        norwegian: lexed.norwegian,
        depth: 0,
        height: 0,
        ctx: Ctx::BLOCK,
        errors: Vec::new(),
        gave_up: false,
        marks: Marks::default(),
    };
    let file = p.file();
    // A parse error on the same line as a character the lexer had to skip
    // is almost always caused by it, so only the lexer's error is kept.
    let lines: Vec<usize> = lex_errors
        .iter()
        .map(|d| line_col(src, d.span.start).0)
        .collect();
    let mut errors = lex_errors;
    errors.extend(
        p.errors
            .into_iter()
            .filter(|d| !lines.contains(&line_col(src, d.span.start).0)),
    );
    errors.sort_by_key(|d| d.span.start);
    if errors.len() > MAX_ERRORS {
        let at = errors[MAX_ERRORS].span;
        errors.truncate(MAX_ERRORS);
        errors.push(Diagnostic::new(at, "too many errors; stopping after 50"));
    }
    (file, errors, lexed, p.marks)
}

/// What the surrounding syntax allows an expression to do.
#[derive(Clone, Copy)]
struct Ctx {
    /// A `{` starts a body here, not a trailing closure (conditions).
    no_closure: bool,
    /// A line starting with `.` does not continue the expression (match arms).
    no_dot: bool,
    /// Line breaks do not end the expression (inside parentheses).
    ignore_nl: bool,
}

impl Ctx {
    const BLOCK: Ctx = Ctx {
        no_closure: false,
        no_dot: false,
        ignore_nl: false,
    };
    const PAREN: Ctx = Ctx {
        no_closure: false,
        no_dot: false,
        ignore_nl: true,
    };
    const ARM: Ctx = Ctx {
        no_closure: false,
        no_dot: true,
        ignore_nl: false,
    };
}

/// Which members a `{ ... }` body may contain.
#[derive(Clone, Copy, PartialEq)]
enum Body {
    Data,
    Enum,
    App,
    Component,
    Service,
    Compiler,
}

struct Parser<'a> {
    src: &'a str,
    tokens: Vec<Token>,
    pos: usize,
    norwegian: bool,
    depth: u32,
    /// Height of the tallest expression finished at the current level.
    height: u32,
    ctx: Ctx,
    errors: Vec<Diagnostic>,
    /// Set when the error limit is reached; the rest of the file is skipped.
    gave_up: bool,
    marks: Marks,
}

impl Parser<'_> {
    // ----- token helpers -----

    fn peek(&self) -> &Token {
        // The token list always ends with Eof and `bump` never passes it.
        &self.tokens[self.pos]
    }

    fn peek_at(&self, n: usize) -> &Token {
        &self.tokens[(self.pos + n).min(self.tokens.len() - 1)]
    }

    fn is_sym(token: &Token, sym: &str) -> bool {
        matches!(token.kind, TokenKind::Sym(s) if s == sym)
    }

    fn at(&self, sym: &str) -> bool {
        Self::is_sym(self.peek(), sym)
    }

    /// The token `n` ahead is a name or a reserved word (both may follow `.`).
    fn word_at(&self, n: usize) -> bool {
        let token = self.peek_at(n);
        match token.kind {
            TokenKind::Ident(_) => true,
            TokenKind::Sym(_) => {
                self.src[token.span.start..token.span.end].starts_with(|c: char| c.is_alphabetic())
            }
            _ => false,
        }
    }

    fn at_ident(&self) -> bool {
        matches!(self.peek().kind, TokenKind::Ident(_))
    }

    /// The next token is the contextual word `word`.
    fn at_word(&self, word: &str) -> bool {
        matches!(&self.peek().kind, TokenKind::Ident(w) if w == word)
    }

    fn at_eof(&self) -> bool {
        self.peek().kind == TokenKind::Eof
    }

    /// A line break before the next token ends the current expression.
    fn nl(&self) -> bool {
        self.peek().nl_before && !self.ctx.ignore_nl
    }

    fn bump(&mut self) -> Token {
        let token = self.tokens[self.pos].clone();
        if token.kind != TokenKind::Eof {
            self.pos += 1;
        }
        token
    }

    fn eat(&mut self, sym: &str) -> bool {
        let hit = self.at(sym);
        if hit {
            self.pos += 1;
        }
        hit
    }

    fn error<T>(&self, message: impl Into<String>) -> R<T> {
        Err(Diagnostic::new(self.here(), message))
    }

    /// Where an error at the cursor is reported. At the end of the file
    /// that is just after the last token, not on an empty line below it.
    fn here(&self) -> Span {
        let token = self.peek();
        if token.kind == TokenKind::Eof && self.pos > 0 {
            let end = self.tokens[self.pos - 1].span.end;
            return Span { start: end, end };
        }
        token.span
    }

    fn expect(&mut self, sym: &str, what: &str) -> R<Span> {
        if self.at(sym) {
            Ok(self.bump().span)
        } else {
            self.error(format!("expected {what}"))
        }
    }

    fn ident(&mut self, what: &str) -> R<Ident> {
        match &self.peek().kind {
            TokenKind::Ident(name) => {
                let ident = Ident {
                    name: name.clone(),
                    span: self.peek().span,
                };
                self.pos += 1;
                Ok(ident)
            }
            _ => self.error(format!("expected {what}")),
        }
    }

    fn start(&self) -> usize {
        self.peek().span.start
    }

    /// Span from `start` to the end of the last consumed token.
    fn span_from(&self, start: usize) -> Span {
        let end = if self.pos == 0 {
            start
        } else {
            self.tokens[self.pos - 1].span.end
        };
        Span {
            start,
            end: end.max(start),
        }
    }

    /// Start offset of the token just consumed.
    fn last_start(&self) -> usize {
        self.tokens[self.pos.saturating_sub(1)].span.start
    }

    // ----- error recovery -----

    fn record(&mut self, d: Diagnostic) {
        if self.gave_up
            || self
                .errors
                .last()
                .is_some_and(|e| e.span.start == d.span.start)
        {
            return;
        }
        self.errors.push(d);
        if self.errors.len() > MAX_ERRORS {
            self.gave_up = true;
            self.pos = self.tokens.len() - 1;
        }
    }

    /// After an error in a statement or member that began at token `from`:
    /// skips to the next line at the same bracket level, a `;`, or the `}`
    /// that ends the block. Always moves past the token at `from`, so the
    /// caller cannot loop on the same error.
    fn skip_statement(&mut self, from: usize) {
        let mut open = Vec::new();
        while !self.at_eof() {
            let token = self.peek();
            if open.is_empty() && self.pos > from && token.nl_before {
                return;
            }
            match &token.kind {
                // A `}` with no `{` of ours open ends the enclosing block.
                TokenKind::Sym("}") if !open.contains(&"{") => return,
                TokenKind::Sym(";") if open.is_empty() => {
                    self.bump();
                    return;
                }
                kind => track_bracket(&mut open, kind),
            }
            self.bump();
        }
    }

    /// After an error in a declaration that began at token `from`: skips to
    /// the next line that starts a declaration at the outermost level.
    fn skip_item(&mut self, from: usize) {
        let mut open = Vec::new();
        while !self.at_eof() {
            // A `(` or `[` left open on an earlier line does not hide a line
            // that starts a declaration; only an open `{` does.
            if !open.contains(&"{")
                && self.pos > from
                && self.peek().nl_before
                && (self.at_item_start() || self.at_mistyped_declaration())
            {
                return;
            }
            let kind = self.peek().kind.clone();
            track_bracket(&mut open, &kind);
            self.bump();
        }
    }

    /// `enmu E {`: a word one typo away from a declaration keyword.
    fn at_mistyped_declaration(&self) -> bool {
        const DECLARATIONS: &[&str] = &[
            "fn", "struct", "class", "enum", "protocol", "extend", "const", "import",
        ];
        let token = self.peek();
        let TokenKind::Ident(word) = &token.kind else {
            return false;
        };
        self.keyword_hint(word, token.span)
            .and_then(|d| d.suggestion)
            .is_some_and(|s| DECLARATIONS.contains(&s.replacement.as_str()))
    }

    fn at_item_start(&self) -> bool {
        const WORDS: &[&str] = &[
            "struct", "class", "enum", "protocol", "extend", "const", "import", "pub", "@",
        ];
        self.at_fn()
            || WORDS.iter().any(|w| self.at(w))
            || self.at_unit(&[
                "app",
                "component",
                "komponent",
                "service",
                "tjeneste",
                "kompilator",
                "compiler",
            ])
    }

    /// Requires the end of a statement or declaration. In a block
    /// (`statement` is true) a missing `;` between two complete statements
    /// gets a suggestion; elsewhere a `;` would not be the fix.
    fn sep(&mut self, statement: bool) -> R<()> {
        if self.eat(";") || self.at("}") || self.at_eof() || self.peek().nl_before {
            return Ok(());
        }
        // `retrun x` or `hvis x { }` read as a name followed by more code.
        let prev = self.tokens[self.pos.saturating_sub(1)].clone();
        if let TokenKind::Ident(word) = &prev.kind
            && let Some(hint) = self.keyword_hint(word, prev.span)
        {
            return Err(hint);
        }
        let d = Diagnostic::new(self.peek().span, "expected a line break or ';' before this");
        let ends = matches!(
            prev.kind,
            TokenKind::Ident(_)
                | TokenKind::Int(_)
                | TokenKind::Float(_)
                | TokenKind::Str(_)
                | TokenKind::Sym(")" | "]" | "}" | "self" | "true" | "false" | "nil")
        );
        let starts = matches!(
            self.peek().kind,
            TokenKind::Ident(_)
                | TokenKind::Int(_)
                | TokenKind::Float(_)
                | TokenKind::Str(_)
                | TokenKind::Sym(
                    "let"
                        | "var"
                        | "return"
                        | "break"
                        | "continue"
                        | "throw"
                        | "while"
                        | "for"
                        | "guard"
                        | "defer"
                        | "if"
                        | "match"
                        | "do"
                        | "self"
                        | "await"
                        | "try"
                )
        );
        if statement && ends && starts {
            let at = Span {
                start: prev.span.end,
                end: prev.span.end,
            };
            return Err(d.suggest(at, ";"));
        }
        Err(d)
    }

    /// The error came from a name that looks like a keyword, so the rest of
    /// the line was probably meant as part of that keyword's construct.
    fn is_keyword_hint(d: &Diagnostic) -> bool {
        d.message.starts_with("unknown word") || d.message.contains("is a Norwegian keyword")
    }

    /// A declaration starts here: `fn` (after any modifiers), `struct`, ...
    fn at_declaration(&self) -> bool {
        let mut i = 0;
        while matches!(
            self.peek_at(i).kind,
            TokenKind::Sym("async" | "blocking" | "mut" | "static" | "comptime")
        ) {
            i += 1;
        }
        if Self::is_sym(self.peek_at(i), "fn") {
            return true;
        }
        const WORDS: &[&str] = &[
            "struct", "class", "enum", "protocol", "extend", "import", "pub", "@",
        ];
        WORDS.iter().any(|w| self.at(w))
            || self.at_unit(&[
                "app",
                "component",
                "komponent",
                "service",
                "tjeneste",
                "kompilator",
                "compiler",
            ])
    }

    /// `var a Int`: a type name right after the name means a missing `:`.
    fn missing_colon(&self, name_end: usize) -> R<()> {
        let next = self.peek();
        if matches!(next.kind, TokenKind::Ident(_)) && !next.nl_before {
            let at = Span {
                start: name_end,
                end: name_end,
            };
            let d = Diagnostic::new(next.span, "expected ':' between the name and its type");
            return Err(d.suggest(at, ":"));
        }
        Ok(())
    }

    /// An error for a name that looks like a mistyped or Norwegian keyword.
    fn keyword_hint(&self, word: &str, span: Span) -> Option<Diagnostic> {
        if !self.norwegian
            && let Some((_, english)) = crate::lexer::NORWEGIAN.iter().find(|(no, _)| *no == word)
        {
            let message =
                format!("'{word}' is a Norwegian keyword, but this file is in English mode");
            return Some(Diagnostic::new(span, message).suggest(span, *english));
        }
        // Contextual words are real words, just in the wrong place.
        const CONTEXTUAL: &[&str] = &[
            "app",
            "vis",
            "view",
            "component",
            "komponent",
            "service",
            "tjeneste",
            "message",
            "melding",
            "uses",
            "restart",
            "case",
        ];
        // Very short names are one edit away from many keywords; no guess.
        let len = word.chars().count();
        if len < 3 || CONTEXTUAL.contains(&word) {
            return None;
        }
        let limit = if len <= 4 { 1 } else { 2 };
        let (best, distance) = crate::lexer::KEYWORDS
            .iter()
            .map(|k| (*k, edit_distance(word, k)))
            .min_by_key(|(_, d)| *d)?;
        (distance > 0 && distance <= limit).then(|| {
            let message = format!("unknown word '{word}'; did you mean '{best}'?");
            Diagnostic::new(span, message).suggest(span, best)
        })
    }

    fn nested<T>(&mut self, f: impl FnOnce(&mut Self) -> R<T>) -> R<T> {
        if self.depth >= MAX_DEPTH {
            return self.error("code is nested too deeply (limit 100)");
        }
        self.depth += 1;
        let result = f(self);
        self.depth -= 1;
        result
    }

    fn with<T>(&mut self, ctx: Ctx, f: impl FnOnce(&mut Self) -> R<T>) -> R<T> {
        let saved = std::mem::replace(&mut self.ctx, ctx);
        let result = f(self);
        self.ctx = saved;
        result
    }

    /// Comma-separated list up to `close`, which is consumed. A trailing
    /// comma is allowed.
    fn list<T>(&mut self, close: &str, mut item: impl FnMut(&mut Self) -> R<T>) -> R<Vec<T>> {
        self.with(Ctx::PAREN, |p| {
            let mut items = Vec::new();
            while !p.at(close) {
                items.push(item(p)?);
                if !p.eat(",") {
                    break;
                }
            }
            if !p.eat(close) {
                // Same line: probably a missing comma. New line or another
                // closer: probably a missing closing bracket.
                let next = p.peek();
                let closer = matches!(next.kind, TokenKind::Sym(")" | "]" | "}" | ">"));
                if Self::is_sym(next, "=") {
                    let span = next.span;
                    let d = Diagnostic::new(span, "'=' assigns; to compare two values use '=='");
                    return Err(d.suggest(span, "=="));
                }
                let value_follows = matches!(
                    next.kind,
                    TokenKind::Ident(_)
                        | TokenKind::Int(_)
                        | TokenKind::Float(_)
                        | TokenKind::Str(_)
                        | TokenKind::Sym(
                            "(" | "[" | "." | "-" | "!" | "self" | "true" | "false" | "nil"
                        )
                );
                let fix = if next.nl_before || closer || p.at_eof() {
                    Some(close)
                } else if value_follows {
                    Some(",")
                } else {
                    None
                };
                let at = p.tokens[p.pos.saturating_sub(1)].span.end;
                let message = format!("expected ',' or '{close}'");
                let d = Diagnostic::new(next.span, message);
                return Err(match fix {
                    Some(fix) => d.suggest(Span { start: at, end: at }, fix),
                    None => d,
                });
            }
            Ok(items)
        })
    }

    // ----- files and items -----

    fn file(&mut self) -> File {
        let mut imports = Vec::new();
        while self.at("import") {
            let from = self.pos;
            match self.import() {
                Ok(import) => imports.push(import),
                Err(d) => {
                    self.record(d);
                    self.skip_item(from);
                    continue;
                }
            }
            if let Err(d) = self.sep(false) {
                let hint = Self::is_keyword_hint(&d);
                self.record(d);
                if hint {
                    self.skip_item(self.pos);
                }
            }
        }
        let mut items = Vec::new();
        while !self.at_eof() {
            let from = self.pos;
            match self.item() {
                Ok(item) => items.push(item),
                Err(d) => {
                    self.record(d);
                    self.skip_item(from);
                    continue;
                }
            }
            if let Err(d) = self.sep(false) {
                let hint = Self::is_keyword_hint(&d);
                self.record(d);
                if hint {
                    self.skip_item(self.pos);
                }
            }
        }
        File {
            norwegian: self.norwegian,
            imports,
            items,
        }
    }

    fn import(&mut self) -> R<Import> {
        self.bump();
        let mut path = vec![self.ident("a module name after 'import'")?];
        while self.eat(".") {
            path.push(self.member_name("a name after '.'")?);
        }
        let alias = if self.eat("as") {
            Some(self.ident("a name after 'as'")?)
        } else {
            None
        };
        Ok(Import { path, alias })
    }

    fn attrs(&mut self) -> R<Vec<Attr>> {
        let mut attrs = Vec::new();
        while self.eat("@") {
            let name = self.ident("an attribute name after '@'")?;
            let args = if self.at("(") && !self.peek().space_before {
                self.call_args()?
            } else {
                vec![]
            };
            attrs.push(Attr { name, args });
        }
        Ok(attrs)
    }

    fn at_fn(&self) -> bool {
        ["fn", "async", "blocking", "mut", "static", "comptime"]
            .iter()
            .any(|s| self.at(s))
    }

    /// A contextual declaration word followed by a name, like `app Teller`.
    fn at_unit(&self, words: &[&str]) -> bool {
        words.iter().any(|w| self.at_word(w)) && matches!(self.peek_at(1).kind, TokenKind::Ident(_))
    }

    fn item(&mut self) -> R<Item> {
        let start = self.start();
        let attrs = self.attrs()?;
        let public = self.eat("pub");
        let kind = if self.at_fn() {
            ItemKind::Fn(self.fn_decl(true)?)
        } else if self.eat("struct") {
            ItemKind::Type(self.type_decl(TypeKind::Struct)?)
        } else if self.eat("class") {
            ItemKind::Type(self.type_decl(TypeKind::Class)?)
        } else if self.eat("enum") {
            ItemKind::Type(self.type_decl(TypeKind::Enum)?)
        } else if self.eat("protocol") {
            let name = self.ident("a protocol name")?;
            let generics = self.generics()?;
            let conforms = self.conforms()?;
            self.expect("{", "'{' to start the protocol body")?;
            let mut fns = Vec::new();
            let mut fn_attrs = Vec::new();
            while !self.at("}") {
                fn_attrs.push(self.attrs()?);
                if !self.at_fn() {
                    return self.error("expected a function requirement ('fn ...') or '}'");
                }
                fns.push(self.fn_decl(false)?);
                self.sep(false)?;
            }
            self.bump();
            ItemKind::Protocol(ProtocolDecl {
                name,
                generics,
                conforms,
                fns,
                fn_attrs,
            })
        } else if self.eat("extend") {
            let target = self.ty()?;
            let conforms = self.conforms()?;
            let (_, members) = self.members(Body::Data)?;
            ItemKind::Extend(ExtendDecl {
                target,
                conforms,
                members,
            })
        } else if self.at("const") {
            ItemKind::Const(self.const_decl()?)
        } else if self.at_unit(&["app"]) {
            ItemKind::App(self.unit(Body::App)?)
        } else if self.at_unit(&["component", "komponent"]) {
            ItemKind::Component(self.unit(Body::Component)?)
        } else if self.at_unit(&["service", "tjeneste"]) {
            ItemKind::Service(self.unit(Body::Service)?)
        } else if self.at_unit(&["kompilator", "compiler"]) {
            ItemKind::Compiler(self.unit(Body::Compiler)?)
        } else {
            let token = self.peek().clone();
            if let TokenKind::Ident(word) = &token.kind
                && let Some(hint) = self.keyword_hint(word, token.span)
            {
                return Err(hint);
            }
            return self.error(
                "expected a declaration: fn, struct, class, enum, protocol, extend, const, app, component, service or kompilator",
            );
        };
        Ok(Item {
            attrs,
            public,
            kind,
            span: self.span_from(start),
        })
    }

    fn unit(&mut self, body: Body) -> R<UnitDecl> {
        self.bump();
        let name = self.ident("a name")?;
        let (mut generics, mut params) = (Vec::new(), Vec::new());
        if body == Body::Component {
            generics = self.generics()?;
            self.expect("(", "'(' to start the component's parameters")?;
            params = self.list(")", Self::param)?;
        }
        let (_, members) = self.members(body)?;
        Ok(UnitDecl {
            name,
            generics,
            params,
            members,
        })
    }

    fn const_decl(&mut self) -> R<ConstDecl> {
        self.bump();
        let name = self.ident("a constant name after 'const'")?;
        let ty = if self.eat(":") {
            Some(self.ty()?)
        } else {
            None
        };
        self.expect("=", "'=' and a value; a constant must have a value")?;
        Ok(ConstDecl {
            name,
            ty,
            value: self.expr()?,
        })
    }

    fn fn_decl(&mut self, body_required: bool) -> R<FnDecl> {
        let mut mods = FnMods::default();
        loop {
            let slot = match self.peek().kind {
                TokenKind::Sym("async") => &mut mods.is_async,
                TokenKind::Sym("blocking") => &mut mods.blocking,
                TokenKind::Sym("mut") => &mut mods.mutating,
                TokenKind::Sym("static") => &mut mods.is_static,
                TokenKind::Sym("comptime") => &mut mods.comptime,
                _ => break,
            };
            if std::mem::replace(slot, true) {
                return self.error("this modifier is written twice");
            }
            self.bump();
        }
        self.expect("fn", "'fn'")?;
        let name = self.ident("a function name after 'fn'")?;
        self.signature(mods, name, body_required)
    }

    /// Everything after the name: generics, parameters, result and body.
    fn signature(&mut self, mods: FnMods, name: Ident, body_required: bool) -> R<FnDecl> {
        let generics = self.generics()?;
        self.expect("(", "'(' after the function name")?;
        let params = self.list(")", Self::param)?;
        let throws = self.eat("throws");
        let ret = if self.eat("->") {
            Some(self.ty()?)
        } else {
            None
        };
        let body = if self.at("{") {
            Some(self.block()?)
        } else if body_required {
            return self.error("expected '{' to start the function body");
        } else {
            None
        };
        Ok(FnDecl {
            mods,
            name,
            generics,
            params,
            throws,
            ret,
            body,
        })
    }

    fn param(&mut self) -> R<Param> {
        let name = self.ident("a parameter name")?;
        self.expect(":", "':' and a type after the parameter name")?;
        let ty = self.ty()?;
        let default = if self.eat("=") {
            Some(self.expr()?)
        } else {
            None
        };
        Ok(Param { name, ty, default })
    }

    fn generics(&mut self) -> R<Vec<GenericParam>> {
        if !self.eat("<") {
            return Ok(Vec::new());
        }
        self.marks.angles.push(self.last_start());
        if self.at(">") {
            return self.error("expected a type parameter name between '<' and '>'");
        }
        let params = self.list(">", |p| {
            let name = p.ident("a type parameter name")?;
            let mut bounds = Vec::new();
            if p.eat(":") {
                bounds.push(p.ty()?);
                while p.eat("&") {
                    bounds.push(p.ty()?);
                }
            }
            Ok(GenericParam { name, bounds })
        })?;
        self.marks.angles.push(self.last_start());
        Ok(params)
    }

    fn conforms(&mut self) -> R<Vec<Type>> {
        let mut types = Vec::new();
        if self.eat(":") {
            types.push(self.ty()?);
            while self.eat(",") {
                types.push(self.ty()?);
            }
        }
        Ok(types)
    }

    fn type_decl(&mut self, kind: TypeKind) -> R<TypeDecl> {
        let name = self.ident("a type name")?;
        let generics = self.generics()?;
        let conforms = self.conforms()?;
        let body = if kind == TypeKind::Enum {
            Body::Enum
        } else {
            Body::Data
        };
        let (cases, members) = self.members(body)?;
        Ok(TypeDecl {
            kind,
            name,
            generics,
            conforms,
            cases,
            members,
        })
    }

    fn members(&mut self, body: Body) -> R<(Vec<Case>, Vec<Member>)> {
        self.expect("{", "'{' to start the body")?;
        self.with(Ctx::BLOCK, |p| {
            let (mut cases, mut members) = (Vec::new(), Vec::new());
            while !p.at("}") {
                if p.at_eof() {
                    return p.error("expected a member (let, var, fn, const, ...) or '}'");
                }
                let from = p.pos;
                match p.member(body, &mut cases) {
                    Ok(Some(member)) => members.push(member),
                    Ok(None) => {}
                    Err(d) => {
                        p.record(d);
                        p.skip_statement(from);
                        continue;
                    }
                }
                if let Err(d) = p.sep(false) {
                    let hint = Self::is_keyword_hint(&d);
                    p.record(d);
                    if hint {
                        p.skip_statement(p.pos);
                    }
                }
            }
            p.bump();
            Ok((cases, members))
        })
    }

    /// Parses one member, or one line of enum cases (which go into `cases`).
    fn member(&mut self, body: Body, cases: &mut Vec<Case>) -> R<Option<Member>> {
        let attrs = self.attrs()?;
        let public = self.eat("pub");
        let next_ident = matches!(self.peek_at(1).kind, TokenKind::Ident(_));
        let app_or_service = body == Body::App || body == Body::Service;
        let kind = if self.at_fn() {
            MemberKind::Fn(self.fn_decl(true)?)
        } else if self.at("let") || self.at("var") || self.at("weak") {
            let weak = self.eat("weak");
            let mutable = self.at("var");
            if !self.eat("var") && !self.eat("let") {
                return self.error("expected 'var' or 'let' after 'weak'");
            }
            let name = self.ident("a field name")?;
            self.missing_colon(name.span.end)?;
            let ty = if self.eat(":") {
                Some(self.ty()?)
            } else {
                None
            };
            let init = if self.eat("=") {
                Some(self.expr()?)
            } else {
                None
            };
            MemberKind::Field(Field {
                weak,
                mutable,
                name,
                ty,
                init,
            })
        } else if self.at("const") {
            MemberKind::Const(self.const_decl()?)
        } else if app_or_service && self.at_word("uses") && next_ident {
            self.bump();
            let name = self.ident("a name")?;
            self.expect(":", "':' and a handle type after the name")?;
            MemberKind::Uses(name, self.ty()?)
        } else if (body == Body::App || body == Body::Component)
            && (self.at_word("vis") || self.at_word("view"))
            && Self::is_sym(self.peek_at(1), "{")
        {
            self.bump();
            MemberKind::View(self.block()?)
        } else if body == Body::Service
            && (self.at_word("melding") || self.at_word("message"))
            && next_ident
        {
            self.bump();
            let name = self.ident("a message name")?;
            MemberKind::Message(self.signature(FnMods::default(), name, true)?)
        } else if body == Body::Service && self.at_word("restart") {
            self.bump();
            MemberKind::Restart(self.expr()?)
        } else if body == Body::Enum && self.at_ident() && attrs.is_empty() && !public {
            if self.at_word("case") && matches!(self.peek_at(1).kind, TokenKind::Ident(_)) {
                let span = self.peek().span;
                let whole = Span {
                    start: span.start,
                    end: self.peek_at(1).span.start,
                };
                let message = "enum cases are written without 'case'";
                return Err(Diagnostic::new(span, message).suggest(whole, ""));
            }
            loop {
                let name = self.ident("a case name")?;
                let mut fields = Vec::new();
                if self.at("(") && !self.peek().space_before {
                    self.bump();
                    fields = self.list(")", |p| {
                        let named = p.at_ident() && Self::is_sym(p.peek_at(1), ":");
                        let name = if named {
                            Some(p.ident("a name")?)
                        } else {
                            None
                        };
                        if named {
                            p.bump();
                        }
                        Ok(CaseField { name, ty: p.ty()? })
                    })?;
                }
                cases.push(Case { name, fields });
                if !self.eat(",") {
                    return Ok(None);
                }
            }
        } else {
            let token = self.peek().clone();
            if let TokenKind::Ident(word) = &token.kind
                && let Some(hint) = self.keyword_hint(word, token.span)
            {
                return Err(hint);
            }
            return self.error("expected a member (let, var, fn, const, ...) or '}'");
        };
        Ok(Some(Member {
            attrs,
            public,
            kind,
        }))
    }

    // ----- types -----

    fn ty(&mut self) -> R<Type> {
        self.nested(|p| {
            let start = p.start();
            let mut ty = p.type_atom()?;
            // `?` must touch the type, so that `x as? Int ?? 0` still works.
            let mut optionals = 0;
            while (p.at("?") || p.at("??")) && !p.peek().space_before {
                p.marks.type_marks.push(p.start());
                optionals += if p.bump().kind == TokenKind::Sym("??") {
                    2
                } else {
                    1
                };
                if optionals > 8 {
                    let at = p.tokens[p.pos - 1].span;
                    return Err(Diagnostic::new(at, "too many '?' on one type (limit 8)"));
                }
            }
            for _ in 0..optionals {
                ty = Type {
                    kind: TypeExpr::Optional(Box::new(ty)),
                    span: p.span_from(start),
                };
            }
            Ok(ty)
        })
    }

    fn type_atom(&mut self) -> R<Type> {
        let start = self.start();
        let kind = if self.eat("[") {
            let first = self.ty()?;
            let kind = if self.eat(":") {
                TypeExpr::Dict(Box::new(first), Box::new(self.ty()?))
            } else {
                TypeExpr::Array(Box::new(first))
            };
            self.expect("]", "']'")?;
            kind
        } else if self.at("(") || self.at("async") || self.at("blocking") {
            let is_async = self.eat("async");
            let blocking = !is_async && self.eat("blocking");
            self.expect("(", "'(' to start the parameter types of a function type")?;
            let mut params = self.list(")", Self::ty)?;
            let throws = self.eat("throws");
            if self.eat("->") {
                TypeExpr::Fn {
                    is_async,
                    blocking,
                    params,
                    throws,
                    ret: Box::new(self.ty()?),
                }
            } else if is_async || blocking || throws {
                return self.error("expected '->' and a result type");
            } else if params.len() == 1 {
                return Ok(params.remove(0));
            } else {
                TypeExpr::Tuple(params)
            }
        } else if self.at_ident() {
            let mut path = vec![self.ident("a type")?];
            while self.at(".") && self.word_at(1) {
                self.bump();
                path.push(self.member_name("a type name")?);
            }
            let args = if self.eat("<") {
                self.marks.angles.push(self.last_start());
                let args = self.list(">", Self::ty)?;
                self.marks.angles.push(self.last_start());
                args
            } else {
                Vec::new()
            };
            TypeExpr::Named { path, args }
        } else {
            return self.error("expected a type");
        };
        Ok(Type {
            kind,
            span: self.span_from(start),
        })
    }

    // ----- statements -----

    fn block(&mut self) -> R<Block> {
        self.nested(|p| {
            let start = p.start();
            let open = p.expect("{", "'{'")?;
            let stmts = p.stmts(open)?;
            Ok(Block {
                stmts,
                span: p.span_from(start),
            })
        })
    }

    /// Statements up to and including the closing `}`.
    fn stmts(&mut self, open: Span) -> R<Vec<Stmt>> {
        let (stmts, built) = self.measured(|p| {
            let stmts = p.stmts_inner(open)?;
            p.grow(2)?;
            Ok(stmts)
        })?;
        self.keep(built);
        Ok(stmts)
    }

    fn stmts_inner(&mut self, open: Span) -> R<Vec<Stmt>> {
        self.with(Ctx::BLOCK, |p| {
            let mut stmts = Vec::new();
            while !p.at("}") {
                // A declaration cannot appear in a block: the `}` that should
                // have ended this block is missing. One error, and the block
                // ends here so the declaration is read normally.
                if p.peek().nl_before && p.at_declaration() {
                    let line_start = p.peek().span.start;
                    let message = "this '{' is never closed; add '}' before the next declaration";
                    let fix = Span {
                        start: line_start,
                        end: line_start,
                    };
                    p.record(Diagnostic::new(open, message).suggest(fix, "}\n"));
                    return Ok(stmts);
                }
                if p.at_eof() {
                    // Reported after the last token; the brace goes at the
                    // very end of the file.
                    let end = p.peek().span;
                    let missing = Diagnostic::new(p.here(), "expected a statement or '}'");
                    return Err(missing.suggest(
                        Span {
                            start: end.start,
                            end: end.start,
                        },
                        "}",
                    ));
                }
                let from = p.pos;
                match p.stmt() {
                    Ok(stmt) => stmts.push(stmt),
                    Err(d) => {
                        p.record(d);
                        p.skip_statement(from);
                        continue;
                    }
                }
                if let Err(d) = p.sep(true) {
                    let hint = Self::is_keyword_hint(&d);
                    p.record(d);
                    if hint {
                        p.skip_statement(p.pos);
                    }
                }
            }
            p.bump();
            Ok(stmts)
        })
    }

    fn stmt(&mut self) -> R<Stmt> {
        let span = self.peek().span;
        if self.at("let") || self.at("var") {
            let mutable = self.bump().kind == TokenKind::Sym("var");
            let pattern = self.pattern()?;
            self.missing_colon(pattern.span.end)?;
            let ty = if self.eat(":") {
                Some(self.ty()?)
            } else {
                None
            };
            let init = if self.eat("=") {
                Some(self.expr()?)
            } else {
                None
            };
            Ok(Stmt::Let {
                mutable,
                pattern,
                ty,
                init,
            })
        } else if self.eat("return") {
            let done = self.peek().nl_before || self.at("}") || self.at(";") || self.at_eof();
            Ok(Stmt::Return(
                if done { None } else { Some(self.expr()?) },
                span,
            ))
        } else if self.eat("break") {
            Ok(Stmt::Break(span))
        } else if self.eat("continue") {
            Ok(Stmt::Continue(span))
        } else if self.eat("throw") {
            Ok(Stmt::Throw(self.expr()?))
        } else if self.eat("while") {
            Ok(Stmt::While {
                conds: self.conds()?,
                body: self.block()?,
            })
        } else if self.eat("for") {
            let pattern = self.pattern()?;
            self.marks.for_in.push(self.start());
            if !self.eat("in") {
                if self.norwegian && self.at_word("i") {
                    self.bump();
                } else {
                    return self.error("expected 'in' after the loop variable");
                }
            }
            let seq = self.cond_expr()?;
            Ok(Stmt::For {
                pattern,
                seq,
                body: self.block()?,
            })
        } else if self.eat("guard") {
            let conds = self.conds()?;
            self.expect("else", "'else' after the guard condition")?;
            Ok(Stmt::Guard {
                conds,
                body: self.block()?,
            })
        } else if self.eat("defer") {
            Ok(Stmt::Defer(self.block()?))
        } else {
            let target = self.expr()?;
            let op = match self.peek().kind {
                _ if self.nl() => return Ok(Stmt::Expr(target)),
                TokenKind::Sym("=") => AssignOp::Set,
                TokenKind::Sym("+=") => AssignOp::Add,
                TokenKind::Sym("-=") => AssignOp::Sub,
                TokenKind::Sym("*=") => AssignOp::Mul,
                TokenKind::Sym("/=") => AssignOp::Div,
                TokenKind::Sym("%=") => AssignOp::Rem,
                _ => return Ok(Stmt::Expr(target)),
            };
            self.bump();
            Ok(Stmt::Assign {
                target,
                op,
                value: self.expr()?,
            })
        }
    }

    /// An expression where `{` starts the body that follows.
    fn cond_expr(&mut self) -> R<Expr> {
        self.with(
            Ctx {
                no_closure: true,
                ..Ctx::BLOCK
            },
            Self::expr,
        )
    }

    fn conds(&mut self) -> R<Vec<Cond>> {
        let mut conds = Vec::new();
        loop {
            conds.push(if self.eat("let") {
                let pattern = self.pattern()?;
                self.expect("=", "'=' after the pattern in 'let'")?;
                Cond::Let(pattern, self.cond_expr()?)
            } else {
                let cond = self.cond_expr()?;
                if self.at("=") && !self.nl() {
                    let span = self.peek().span;
                    let d = Diagnostic::new(span, "'=' assigns; to compare two values use '=='");
                    return Err(d.suggest(span, "=="));
                }
                Cond::Expr(cond)
            });
            if !self.eat(",") {
                return Ok(conds);
            }
        }
    }

    // ----- expressions -----

    fn expr(&mut self) -> R<Expr> {
        self.nested(|p| p.binary(1))
    }

    /// The binary operator at the cursor: precedence, operator, token count.
    fn binop(&self) -> Option<(u8, BinOp, usize)> {
        let TokenKind::Sym(sym) = self.peek().kind else {
            return None;
        };
        let next = self.peek_at(1);
        Some(match sym {
            "??" => (1, BinOp::Coalesce, 1),
            "||" => (2, BinOp::Or, 1),
            "&&" => (3, BinOp::And, 1),
            "==" => (4, BinOp::Eq, 1),
            "!=" => (4, BinOp::Ne, 1),
            "<" => (4, BinOp::Lt, 1),
            "<=" => (4, BinOp::Le, 1),
            // `>>` is lexed as two `>` so that `[[Int]>>` style types work.
            ">" if Self::is_sym(next, ">") && !next.space_before => (8, BinOp::Shr, 2),
            ">" => (4, BinOp::Gt, 1),
            ">=" => (4, BinOp::Ge, 1),
            "..<" => (5, BinOp::RangeExcl, 1),
            "..." => (5, BinOp::RangeIncl, 1),
            "|" => (6, BinOp::BitOr, 1),
            "^" => (6, BinOp::BitXor, 1),
            "&" => (7, BinOp::BitAnd, 1),
            "<<" => (8, BinOp::Shl, 1),
            "+" => (9, BinOp::Add, 1),
            "-" => (9, BinOp::Sub, 1),
            "*" => (10, BinOp::Mul, 1),
            "/" => (10, BinOp::Div, 1),
            "%" => (10, BinOp::Rem, 1),
            _ => return None,
        })
    }

    /// Adds `levels` to the height of the expression being built and
    /// refuses trees too tall for the recursive passes that follow.
    fn grow(&mut self, levels: u32) -> R<()> {
        self.height += levels;
        if self.height > MAX_HEIGHT {
            return self
                .error("expression is too long or too deeply nested (limit 1000); split it up");
        }
        Ok(())
    }

    /// Runs `f` with a fresh height and returns the height it built.
    fn measured<T>(&mut self, f: impl FnOnce(&mut Self) -> R<T>) -> R<(T, u32)> {
        let outer = std::mem::replace(&mut self.height, 0);
        let result = f(self);
        let built = std::mem::replace(&mut self.height, outer);
        Ok((result?, built))
    }

    /// Records a finished subtree of height `built` next to its siblings.
    fn keep(&mut self, built: u32) {
        self.height = self.height.max(built);
    }

    fn binary(&mut self, min: u8) -> R<Expr> {
        let (expr, built) = self.measured(|p| p.binary_chain(min))?;
        self.keep(built);
        Ok(expr)
    }

    fn binary_chain(&mut self, min: u8) -> R<Expr> {
        let start = self.start();
        let mut lhs = self.unary()?;
        // Precedence of the comparison or range just parsed; these do not chain.
        let mut unchained = 0;
        let chain_error =
            "comparison and range operators cannot be chained; use '&&' or parentheses";
        while !self.nl() {
            if self.at("as") {
                if min > 11 {
                    break;
                }
                self.bump();
                let optional = self.at("?") && !self.peek().space_before && self.eat("?");
                let ty = self.ty()?;
                self.grow(1)?;
                lhs = Expr {
                    kind: ExprKind::Cast {
                        expr: Box::new(lhs),
                        ty,
                        optional,
                    },
                    span: self.span_from(start),
                };
                continue;
            }
            if self.at("is") {
                if min > 4 {
                    break;
                }
                if unchained == 4 {
                    return self.error(chain_error);
                }
                self.bump();
                let ty = self.ty()?;
                self.grow(1)?;
                lhs = Expr {
                    kind: ExprKind::Is(Box::new(lhs), ty),
                    span: self.span_from(start),
                };
                unchained = 4;
                continue;
            }
            let Some((prec, op, tokens)) = self.binop() else {
                break;
            };
            if prec < min {
                break;
            }
            if prec == unchained {
                return self.error(chain_error);
            }
            self.pos += tokens;
            // `??` groups to the right, everything else to the left.
            let next_min = if op == BinOp::Coalesce {
                prec
            } else {
                prec + 1
            };
            let (rhs, rhs_height) = self.measured(|p| p.nested(|p| p.binary_chain(next_min)))?;
            self.keep(rhs_height);
            self.grow(1)?;
            lhs = Expr {
                kind: ExprKind::Binary(op, Box::new(lhs), Box::new(rhs)),
                span: self.span_from(start),
            };
            unchained = if prec == 4 || prec == 5 { prec } else { 0 };
        }
        Ok(lhs)
    }

    fn unary(&mut self) -> R<Expr> {
        let start = self.start();
        let op = match self.peek().kind {
            TokenKind::Sym("-") => UnOp::Neg,
            TokenKind::Sym("!") => UnOp::Not,
            TokenKind::Sym("~") => UnOp::BitNot,
            TokenKind::Sym("await") => UnOp::Await,
            TokenKind::Sym("comptime") => UnOp::Comptime,
            TokenKind::Sym("try") => {
                let next = self.peek_at(1);
                if next.space_before {
                    UnOp::Try
                } else if Self::is_sym(next, "?") {
                    self.bump();
                    UnOp::TryOpt
                } else if Self::is_sym(next, "!") {
                    self.bump();
                    UnOp::TryForce
                } else {
                    UnOp::Try
                }
            }
            _ => return self.postfix(),
        };
        if matches!(op, UnOp::Neg | UnOp::Not | UnOp::BitNot) {
            self.marks.prefix.push(self.start());
        }
        self.bump();
        let operand = self.nested(Self::unary)?;
        self.grow(1)?;
        Ok(Expr {
            kind: ExprKind::Unary(op, Box::new(operand)),
            span: self.span_from(start),
        })
    }

    /// The name after `.` or `?.`. Reserved words are fine here (`a.is`,
    /// and in Norwegian mode `klokke.vent`), so the source text is used.
    fn member_name(&mut self, what: &str) -> R<Ident> {
        let token = self.peek().clone();
        let text = &self.src[token.span.start..token.span.end];
        match token.kind {
            TokenKind::Sym(_) if text.starts_with(|c: char| c.is_alphabetic()) => {
                self.bump();
                Ok(Ident {
                    name: text.to_string(),
                    span: token.span,
                })
            }
            _ => self.ident(what),
        }
    }

    fn postfix(&mut self) -> R<Expr> {
        let start = self.start();
        let mut expr = self.primary()?;
        loop {
            let nl = self.nl();
            let closure_ok = !nl && !self.ctx.no_closure && self.at("{");
            // Arguments and indexes are siblings of the expression so far.
            let base = std::mem::replace(&mut self.height, 0);
            let step = self.postfix_step(&mut expr, nl, closure_ok);
            self.keep(base);
            match step? {
                Some(kind) => {
                    self.grow(1)?;
                    let callee = std::mem::replace(&mut expr.kind, ExprKind::Nil);
                    let inner = Expr {
                        kind: callee,
                        span: expr.span,
                    };
                    expr = Expr {
                        kind: kind(Box::new(inner)),
                        span: self.span_from(start),
                    };
                }
                None => return Ok(expr),
            }
        }
    }

    /// Parses one postfix operator, returning how to wrap the expression.
    #[allow(clippy::type_complexity)]
    fn postfix_step(
        &mut self,
        expr: &mut Expr,
        nl: bool,
        closure_ok: bool,
    ) -> R<Option<Box<dyn FnOnce(Box<Expr>) -> ExprKind>>> {
        Ok(Some(if self.at("(") && !nl {
            let args = self.call_args()?;
            let trailing = if self.at("{") && !self.nl() && !self.ctx.no_closure {
                Some(Box::new(self.closure()?))
            } else {
                None
            };
            Box::new(move |callee| ExprKind::Call {
                callee,
                args,
                trailing,
            })
        } else if closure_ok
            && matches!(
                expr.kind,
                ExprKind::Ident(_)
                    | ExprKind::Member(..)
                    | ExprKind::OptMember(..)
                    | ExprKind::ImplicitMember(_)
            )
        {
            let trailing = Some(Box::new(self.closure()?));
            Box::new(move |callee| ExprKind::Call {
                callee,
                args: Vec::new(),
                trailing,
            })
        } else if self.at("[") && !nl {
            self.bump();
            let index = self.with(Ctx::PAREN, Self::expr)?;
            self.expect("]", "']'")?;
            Box::new(move |base| ExprKind::Index(base, Box::new(index)))
        } else if (self.at(".") || self.at("?.")) && (!self.peek().nl_before || !self.ctx.no_dot) {
            let optional = self.bump().kind == TokenKind::Sym("?.");
            let name = match self.peek().kind {
                TokenKind::Int(n) if !optional => Ident {
                    name: n.to_string(),
                    span: self.bump().span,
                },
                _ => self.member_name("a name after '.'")?,
            };
            if optional {
                Box::new(move |base| ExprKind::OptMember(base, name))
            } else {
                Box::new(move |base| ExprKind::Member(base, name))
            }
        } else if self.at("!") && !self.peek().space_before {
            self.bump();
            Box::new(ExprKind::Force)
        } else {
            return Ok(None);
        }))
    }

    fn call_args(&mut self) -> R<Vec<Arg>> {
        self.expect("(", "'('")?;
        self.list(")", |p| {
            let named = p.at_ident() && Self::is_sym(p.peek_at(1), ":");
            let name = if named {
                Some(p.ident("a name")?)
            } else {
                None
            };
            if named {
                p.bump();
            }
            Ok(Arg {
                name,
                value: p.expr()?,
            })
        })
    }

    fn primary(&mut self) -> R<Expr> {
        let (expr, built) = self.measured(|p| {
            let expr = p.primary_inner()?;
            p.grow(1)?;
            Ok(expr)
        })?;
        self.keep(built);
        Ok(expr)
    }

    fn primary_inner(&mut self) -> R<Expr> {
        let start = self.start();
        let kind = match self.peek().kind.clone() {
            TokenKind::Int(n) => {
                self.bump();
                ExprKind::Int(n)
            }
            TokenKind::Float(x) => {
                self.bump();
                ExprKind::Float(x)
            }
            TokenKind::Str(pieces) => {
                self.bump();
                let mut parts = Vec::new();
                for piece in pieces {
                    parts.push(match piece {
                        StrPiece::Text(text) => StrPart::Text(text),
                        StrPiece::Interp(span) => StrPart::Expr(self.interpolation(span)?),
                    });
                }
                ExprKind::Str(parts)
            }
            TokenKind::Ident(name) => {
                self.bump();
                ExprKind::Ident(name)
            }
            TokenKind::Sym("true") | TokenKind::Sym("false") => {
                ExprKind::Bool(self.bump().kind == TokenKind::Sym("true"))
            }
            TokenKind::Error => {
                self.bump();
                ExprKind::Error
            }
            TokenKind::Sym("nil") => {
                self.bump();
                ExprKind::Nil
            }
            TokenKind::Sym("self") => {
                self.bump();
                ExprKind::SelfRef
            }
            TokenKind::Sym("(") => {
                self.bump();
                let mut items = self.list(")", Self::expr)?;
                // `(a)` is grouping; `()`, `(a,)` and `(a, b)` are tuples.
                let grouping = items.len() == 1 && !Self::is_sym(&self.tokens[self.pos - 2], ",");
                if grouping {
                    ExprKind::Paren(Box::new(items.remove(0)))
                } else {
                    ExprKind::Tuple(items)
                }
            }
            TokenKind::Sym("[") => {
                self.bump();
                if self.at(":") && Self::is_sym(self.peek_at(1), "]") {
                    self.pos += 2;
                    ExprKind::Dict(Vec::new())
                } else {
                    self.array_or_dict()?
                }
            }
            TokenKind::Sym(".") => {
                self.marks.leading_dots.push(self.start());
                self.bump();
                ExprKind::ImplicitMember(self.member_name("a name after '.'")?)
            }
            TokenKind::Sym("if") => return self.if_expr(),
            TokenKind::Sym("match") => self.match_expr()?,
            TokenKind::Sym("do") => {
                self.bump();
                let body = self.block()?;
                let mut catches = Vec::new();
                while self.eat("catch") {
                    let pattern = if self.at("{") {
                        None
                    } else {
                        Some(self.pattern()?)
                    };
                    catches.push((pattern, self.block()?));
                }
                ExprKind::Do { body, catches }
            }
            TokenKind::Sym("{") => ExprKind::Closure(Box::new(self.closure()?)),
            _ => return self.error("expected an expression"),
        };
        Ok(Expr {
            kind,
            span: self.span_from(start),
        })
    }

    fn array_or_dict(&mut self) -> R<ExprKind> {
        self.with(Ctx::PAREN, |p| {
            if p.eat("]") {
                return Ok(ExprKind::Array(Vec::new()));
            }
            let first = p.expr()?;
            if !p.eat(":") {
                let mut items = vec![first];
                if p.eat(",") {
                    items.extend(p.list("]", Self::expr)?);
                } else {
                    p.expect("]", "',' or ']'")?;
                }
                return Ok(ExprKind::Array(items));
            }
            let mut pairs = vec![(first, p.expr()?)];
            if p.eat(",") {
                pairs.extend(p.list("]", |p| {
                    let key = p.expr()?;
                    p.expect(":", "':' between key and value")?;
                    Ok((key, p.expr()?))
                })?);
            } else {
                p.expect("]", "',' or ']'")?;
            }
            Ok(ExprKind::Dict(pairs))
        })
    }

    /// Parses the expression inside `\( ... )` from its source range.
    fn interpolation(&mut self, range: Span) -> R<Expr> {
        let lexed = lex_range(self.src, range, self.norwegian)?;
        let tokens = std::mem::replace(&mut self.tokens, lexed.tokens);
        let pos = std::mem::replace(&mut self.pos, 0);
        let result = self.with(Ctx::PAREN, |p| {
            let expr = p.expr()?;
            if p.at_eof() {
                Ok(expr)
            } else {
                p.error("expected ')' to end the interpolation")
            }
        });
        self.tokens = tokens;
        self.pos = pos;
        result
    }

    fn if_expr(&mut self) -> R<Expr> {
        // `else if` chains are read in a loop and linked up afterwards, so a
        // long chain costs height but no parser stack.
        let mut links = Vec::new();
        let mut last = None;
        loop {
            let start = self.start();
            self.bump();
            let conds = self.conds()?;
            links.push((start, conds, self.block()?));
            self.grow(1)?;
            if !self.eat("else") {
                break;
            }
            if !self.at("if") {
                let block = self.block()?;
                last = Some(Box::new(Expr {
                    span: block.span,
                    kind: ExprKind::Block(block),
                }));
                break;
            }
        }
        let end = self.span_from(0).end;
        while let Some((start, conds, then)) = links.pop() {
            let kind = ExprKind::If {
                conds,
                then,
                els: last,
            };
            last = Some(Box::new(Expr {
                kind,
                span: Span { start, end },
            }));
        }
        match last {
            Some(expr) => Ok(*expr),
            None => self.error("expected 'if'"),
        }
    }

    fn match_expr(&mut self) -> R<ExprKind> {
        self.bump();
        let subject = Box::new(self.cond_expr()?);
        self.expect("{", "'{' after the value to match on")?;
        let arms = self.with(Ctx::BLOCK, |p| {
            let mut arms = Vec::new();
            while !p.at("}") {
                let mut patterns = vec![p.pattern()?];
                while p.eat("|") {
                    patterns.push(p.pattern()?);
                }
                let guard = if p.eat("if") {
                    Some(p.cond_expr()?)
                } else {
                    None
                };
                p.expect("=>", "'=>' after the pattern")?;
                let body = if p.at("{") {
                    let block = p.block()?;
                    Expr {
                        span: block.span,
                        kind: ExprKind::Block(block),
                    }
                } else {
                    p.with(Ctx::ARM, Self::expr)?
                };
                arms.push(Arm {
                    patterns,
                    guard,
                    body,
                });
                if !p.eat(",") {
                    p.sep(false)?;
                }
            }
            p.bump();
            Ok(arms)
        })?;
        Ok(ExprKind::Match { subject, arms })
    }

    fn closure(&mut self) -> R<Closure> {
        self.nested(|p| {
            p.expect("{", "'{'")?;
            let save = p.pos;
            let marks = p.marks.lens();
            let (params, ret) = match p.closure_head() {
                Ok(Some(head)) => head,
                // Not a parameter list after all: it is the first statement.
                _ => {
                    p.pos = save;
                    p.marks.truncate(marks);
                    (Vec::new(), None)
                }
            };
            let open = p.tokens[save - 1].span;
            let start = open.start;
            let stmts = p.stmts(open)?;
            Ok(Closure {
                params,
                ret,
                body: Block {
                    stmts,
                    span: p.span_from(start),
                },
            })
        })
    }

    /// `a, b in` or `(a: Int, b: Int) -> Int in`, if that is what follows.
    #[allow(clippy::type_complexity)]
    fn closure_head(&mut self) -> R<Option<(Vec<ClosureParam>, Option<Type>)>> {
        let mut params = Vec::new();
        let mut ret = None;
        if self.eat("(") {
            params = self.list(")", |p| {
                let name = p.ident("a parameter name")?;
                let ty = if p.eat(":") { Some(p.ty()?) } else { None };
                Ok(ClosureParam { name, ty })
            })?;
            if self.eat("->") {
                ret = Some(self.ty()?);
            }
        } else if self.at_ident() {
            params.push(ClosureParam {
                name: self.ident("a name")?,
                ty: None,
            });
            while self.eat(",") {
                params.push(ClosureParam {
                    name: self.ident("a name")?,
                    ty: None,
                });
            }
        } else {
            return Ok(None);
        }
        Ok(if self.eat("in") {
            Some((params, ret))
        } else {
            None
        })
    }

    // ----- patterns -----

    fn pattern(&mut self) -> R<Pattern> {
        self.nested(|p| {
            let start = p.start();
            let kind = p.pattern_kind()?;
            Ok(Pattern {
                kind,
                span: p.span_from(start),
            })
        })
    }

    fn pattern_number(&mut self) -> R<Expr> {
        let start = self.start();
        let negative = self.eat("-");
        if negative {
            self.marks.prefix.push(self.last_start());
        }
        if !matches!(self.peek().kind, TokenKind::Int(_) | TokenKind::Float(_)) {
            return self.error("expected a number");
        }
        let number = self.primary()?;
        Ok(if negative {
            Expr {
                kind: ExprKind::Unary(UnOp::Neg, Box::new(number)),
                span: self.span_from(start),
            }
        } else {
            number
        })
    }

    fn pattern_kind(&mut self) -> R<PatternKind> {
        match self.peek().kind.clone() {
            TokenKind::Ident(name) if name == "_" => {
                self.bump();
                Ok(PatternKind::Wildcard)
            }
            TokenKind::Sym("-") | TokenKind::Int(_) | TokenKind::Float(_) => {
                let low = Box::new(self.pattern_number()?);
                let inclusive = self.at("...");
                if self.eat("..<") || self.eat("...") {
                    Ok(PatternKind::Range {
                        low,
                        high: Box::new(self.pattern_number()?),
                        inclusive,
                    })
                } else {
                    Ok(PatternKind::Literal(low))
                }
            }
            TokenKind::Str(_) | TokenKind::Sym("true" | "false" | "nil") => {
                Ok(PatternKind::Literal(Box::new(self.primary()?)))
            }
            TokenKind::Ident(name) => {
                let first = self.ident("a name")?;
                if !self.at(".") || self.peek().nl_before {
                    return Ok(PatternKind::Bind(name));
                }
                let mut path = vec![first];
                while self.eat(".") {
                    path.push(self.member_name("a case name after '.'")?);
                }
                let name = path.pop().unwrap_or_else(|| Ident {
                    name,
                    span: self.peek().span,
                });
                Ok(PatternKind::Case {
                    path,
                    name,
                    args: self.pattern_args()?,
                })
            }
            TokenKind::Sym(".") => {
                self.marks.leading_dots.push(self.start());
                self.bump();
                let name = self.member_name("a case name after '.'")?;
                Ok(PatternKind::Case {
                    path: Vec::new(),
                    name,
                    args: self.pattern_args()?,
                })
            }
            TokenKind::Sym("(") => {
                self.bump();
                let mut items = self.list(")", Self::pattern)?;
                if items.len() == 1 {
                    Ok(items.remove(0).kind)
                } else {
                    Ok(PatternKind::Tuple(items))
                }
            }
            TokenKind::Sym("is") => {
                self.bump();
                Ok(PatternKind::Is(self.ty()?))
            }
            _ => self.error("expected a pattern"),
        }
    }

    fn pattern_args(&mut self) -> R<Vec<PatArg>> {
        if !self.at("(") || self.peek().space_before {
            return Ok(Vec::new());
        }
        self.bump();
        self.list(")", |p| {
            let labelled = p.at_ident() && Self::is_sym(p.peek_at(1), ":");
            let label = if labelled {
                Some(p.ident("a name")?)
            } else {
                None
            };
            if labelled {
                p.bump();
            }
            Ok(PatArg {
                label,
                pattern: p.pattern()?,
            })
        })
    }
}

/// Edit distance between two short words, counted in characters, where
/// swapping two neighbouring letters (`whiel`, `enmu`) costs one edit.
pub fn edit_distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = best;
        }
    }
    d[a.len()][b.len()]
}

/// Keeps a stack of open brackets while skipping after an error. A `}`
/// closes the nearest `{` and abandons any `(` or `[` left open inside it,
/// so a missing `)` cannot swallow the rest of the file.
fn track_bracket(open: &mut Vec<&'static str>, kind: &TokenKind) {
    match kind {
        TokenKind::Sym(sym @ ("{" | "(" | "[")) => open.push(sym),
        TokenKind::Sym("}") => {
            if open.contains(&"{") {
                while open.pop().is_some_and(|b| b != "{") {}
            }
        }
        TokenKind::Sym(")") if open.last() == Some(&"(") => drop(open.pop()),
        TokenKind::Sym("]") if open.last() == Some(&"[") => drop(open.pop()),
        _ => {}
    }
}
