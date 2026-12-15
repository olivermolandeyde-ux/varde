// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Turns source text into tokens (docs/spec.md, section 2).

use crate::{Diagnostic, Span};

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    Ident(String),
    Int(u64),
    Float(f64),
    Str(Vec<StrPiece>),
    /// A reserved word, operator or punctuation mark, by its English spelling.
    Sym(&'static str),
    /// Text the lexer could not read; its error is already reported.
    Error,
    Eof,
}

/// One part of a string literal.
#[derive(Debug, Clone, PartialEq)]
pub enum StrPiece {
    Text(String),
    /// Source range of the expression inside `\( ... )`.
    Interp(Span),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
    /// A line break separates this token from the previous one.
    pub nl_before: bool,
    /// Whitespace or a comment separates this token from the previous one.
    pub space_before: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Lexed {
    /// Always ends with `Eof`.
    pub tokens: Vec<Token>,
    /// The file asked for Norwegian keyword aliases (`#språk norsk`).
    pub norwegian: bool,
    /// Comments and the `#` directive, in source order. They are not tokens;
    /// the formatter puts them back where they were.
    pub comments: Vec<Span>,
}

/// Errors per file before reading stops (the parser uses the same limit).
pub(crate) const MAX_ERRORS: usize = 50;

pub(crate) const KEYWORDS: &[&str] = &[
    "as", "async", "await", "blocking", "break", "catch", "class", "comptime", "const", "continue",
    "defer", "do", "else", "enum", "extend", "false", "fn", "for", "guard", "if", "import", "in",
    "is", "let", "match", "mut", "nil", "protocol", "pub", "return", "self", "static", "struct",
    "throw", "throws", "true", "try", "var", "weak", "while",
];

/// Norwegian aliases (docs/spec.md, section 14). `i` for `in` is handled by
/// the parser because it is only a keyword inside `for`.
pub(crate) const NORWEGIAN: &[(&str, &str)] = &[
    ("funksjon", "fn"),
    ("la", "let"),
    ("hvis", "if"),
    ("ellers", "else"),
    ("mens", "while"),
    ("returner", "return"),
    ("bryt", "break"),
    ("fortsett", "continue"),
    ("velg", "match"),
    ("struktur", "struct"),
    ("klasse", "class"),
    ("protokoll", "protocol"),
    ("utvid", "extend"),
    ("importer", "import"),
    ("offentlig", "pub"),
    ("selv", "self"),
    ("sann", "true"),
    ("usann", "false"),
    ("ingen", "nil"),
    ("asynk", "async"),
    ("vent", "await"),
    ("kaster", "throws"),
    ("kast", "throw"),
    ("prøv", "try"),
    ("fang", "catch"),
    ("gjør", "do"),
    ("vokt", "guard"),
    ("utsett", "defer"),
    ("som", "as"),
    ("er", "is"),
    ("blokkerende", "blocking"),
    ("svak", "weak"),
    ("konstant", "const"),
    ("endrer", "mut"),
    ("statisk", "static"),
];

/// Every reserved word, English and Norwegian, for tools that colour code
/// (the VS Code grammar is checked against this list).
pub fn reserved_words() -> Vec<&'static str> {
    KEYWORDS
        .iter()
        .copied()
        .chain(NORWEGIAN.iter().map(|(no, _)| *no))
        .collect()
}

/// Longest first, so that `..<` wins over `..` and `.`.
const SYMBOLS: &[&str] = &[
    "..<", "...", "==", "!=", "<=", ">=", "&&", "||", "??", "?.", "..", "+=", "-=", "*=", "/=",
    "%=", "<<", "->", "=>", "+", "-", "*", "/", "%", "<", ">", "!", "?", ".", "=", "&", "|", "^",
    "~", "(", ")", "[", "]", "{", "}", ",", ":", ";", "@",
];

/// How deeply strings may nest inside interpolations inside strings.
const MAX_STRING_NESTING: u32 = 32;

/// The language version this compiler is made for; a `#versjon` directive
/// may name any version from 1 up to it (D166).
pub const LANGUAGE_VERSION: u32 = 11;

/// Splits a whole file into tokens.
pub fn lex(src: &str) -> Result<Lexed, Diagnostic> {
    let (lexed, mut errors) = lex_all(src);
    if errors.is_empty() {
        Ok(lexed)
    } else {
        Err(errors.swap_remove(0))
    }
}

/// Splits a whole file into tokens, skipping past errors. Every error is
/// returned, in source order.
pub fn lex_all(src: &str) -> (Lexed, Vec<Diagnostic>) {
    lex_range_all(
        src,
        Span {
            start: 0,
            end: src.len(),
        },
        false,
    )
}

/// Splits `src[range]` into tokens with spans relative to all of `src`.
/// Stops at the first error.
pub fn lex_range(src: &str, range: Span, norwegian: bool) -> Result<Lexed, Diagnostic> {
    let (lexed, mut errors) = lex_range_all(src, range, norwegian);
    if errors.is_empty() {
        Ok(lexed)
    } else {
        Err(errors.swap_remove(0))
    }
}

fn lex_range_all(src: &str, range: Span, norwegian: bool) -> (Lexed, Vec<Diagnostic>) {
    let mut lexer = Lexer {
        src,
        pos: range.start,
        end: range.end,
        norwegian,
        tokens: Vec::new(),
        nesting: 0,
        seen_directive: false,
        errors: Vec::new(),
        comments: Vec::new(),
    };
    lexer.run();
    (
        Lexed {
            tokens: lexer.tokens,
            norwegian: lexer.norwegian,
            comments: lexer.comments,
        },
        lexer.errors,
    )
}

struct Lexer<'a> {
    src: &'a str,
    pos: usize,
    end: usize,
    norwegian: bool,
    tokens: Vec<Token>,
    nesting: u32,
    seen_directive: bool,
    errors: Vec<Diagnostic>,
    comments: Vec<Span>,
}

fn is_ident_start(c: char) -> bool {
    c == '_' || c.is_alphabetic()
}

fn is_ident_continue(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

impl<'a> Lexer<'a> {
    fn rest(&self) -> &'a str {
        &self.src[self.pos..self.end]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn err<T>(&self, start: usize, end: usize, message: &str) -> Result<T, Diagnostic> {
        Err(Diagnostic::new(Span { start, end }, message))
    }

    fn run(&mut self) {
        if self.pos == 0 && self.rest().starts_with('\u{feff}') {
            self.pos += '\u{feff}'.len_utf8();
        }
        let (mut nl, mut space) = (false, false);
        while let Some(c) = self.peek() {
            // The parser reports at most 50 errors; reading on after that
            // only costs time on files that are not source code at all.
            if self.errors.len() > MAX_ERRORS {
                break;
            }
            let start = self.pos;
            if c.is_whitespace() {
                nl |= c == '\n';
                space = true;
                self.pos += c.len_utf8();
                continue;
            }
            if self.rest().starts_with("//") {
                self.pos += self.rest().find('\n').unwrap_or(self.rest().len());
                self.comments.push(Span {
                    start,
                    end: self.pos,
                });
                space = true;
                continue;
            }
            if self.rest().starts_with("/*") {
                match self.block_comment() {
                    Ok(had_nl) => {
                        nl |= had_nl;
                        self.comments.push(Span {
                            start,
                            end: self.pos,
                        });
                    }
                    Err(d) => self.errors.push(d),
                }
                space = true;
                continue;
            }
            if c == '#' {
                if let Err(d) = self.directive() {
                    self.errors.push(d);
                    self.pos += self.rest().find('\n').unwrap_or(self.rest().len());
                }
                continue;
            }
            let kind = match self.token(c, start) {
                Ok(kind) => kind,
                Err(d) => {
                    self.errors.push(d);
                    self.nesting = 0;
                    self.skip_after_error(c, start);
                    TokenKind::Error
                }
            };
            let span = Span {
                start,
                end: self.pos,
            };
            self.tokens.push(Token {
                kind,
                span,
                nl_before: nl,
                space_before: space,
            });
            (nl, space) = (false, false);
        }
        let span = Span {
            start: self.end,
            end: self.end,
        };
        self.tokens.push(Token {
            kind: TokenKind::Eof,
            span,
            nl_before: nl,
            space_before: space,
        });
    }

    /// Moves past the rest of a token that could not be read, so that one
    /// mistake gives one error.
    fn skip_after_error(&mut self, c: char, start: usize) {
        if c == '"' {
            // To the closing quote on this line, or the end of the line.
            self.pos = self.pos.max(start + 1);
            let mut chars = self.rest().char_indices();
            let mut end = self.rest().find('\n').unwrap_or(self.rest().len());
            while let Some((i, ch)) = chars.next() {
                match ch {
                    '\\' => drop(chars.next()),
                    '"' => {
                        end = i + 1;
                        break;
                    }
                    '\n' => break,
                    _ => {}
                }
            }
            self.pos += end;
        } else {
            self.pos = self.pos.max(start + c.len_utf8());
            let rest = self.rest();
            self.pos += rest.find(|ch| !is_ident_continue(ch)).unwrap_or(rest.len());
        }
    }

    /// Reads one token starting with `c`.
    fn token(&mut self, c: char, start: usize) -> Result<TokenKind, Diagnostic> {
        Ok(if is_ident_start(c) {
            self.word()
        } else if c.is_ascii_digit() {
            self.number()?
        } else if c == '"' {
            TokenKind::Str(self.string()?)
        } else if let Some(sym) = SYMBOLS.iter().find(|s| self.rest().starts_with(**s)) {
            self.pos += sym.len();
            TokenKind::Sym(sym)
        } else {
            let end = start + c.len_utf8();
            let message = if ('\u{300}'..='\u{36f}').contains(&c) {
                "combining accent found; write accented letters as one character (Unicode NFC form), for example 'å' instead of 'a' + ring"
                        .to_string()
            } else {
                if c.is_control() {
                    // Shown as an escape so it cannot disturb the terminal.
                    format!("unexpected character '{}'", c.escape_default())
                } else {
                    format!("unexpected character '{c}'")
                }
            };
            return Err(Diagnostic::new(Span { start, end }, message));
        })
    }

    /// Skips a `/* ... */` comment, which may nest. Returns whether it
    /// contained a line break.
    fn block_comment(&mut self) -> Result<bool, Diagnostic> {
        let start = self.pos;
        let mut depth = 0u32;
        loop {
            let rest = self.rest();
            if rest.starts_with("/*") {
                depth += 1;
                self.pos += 2;
            } else if rest.starts_with("*/") {
                depth -= 1;
                self.pos += 2;
                if depth == 0 {
                    return Ok(self.src[start..self.pos].contains('\n'));
                }
            } else if let Some(c) = rest.chars().next() {
                self.pos += c.len_utf8();
            } else {
                return self.err(start, start + 2, "comment is never closed; add '*/'");
            }
        }
    }

    /// `#språk norsk`, `#versjon 11` and friends. Only allowed before the first token.
    fn directive(&mut self) -> Result<(), Diagnostic> {
        let start = self.pos;
        let line_end = start + self.rest().find('\n').unwrap_or(self.rest().len());
        let line = &self.src[start + 1..line_end];
        let words: Vec<&str> = line
            .split("//")
            .next()
            .unwrap_or("")
            .split_whitespace()
            .collect();
        if !self.tokens.is_empty() || self.seen_directive {
            return self.err(
                start,
                start + 1,
                "a '#' directive must be the first line of the file, and there can be only one",
            );
        }
        self.seen_directive = true;
        // `#språk norsk`, `#versjon 11`, or both in this order (D166).
        let mut rest = words.as_slice();
        let mut norwegian = None;
        if let ["språk" | "lang", name, tail @ ..] = rest {
            norwegian = match *name {
                "norsk" | "no" | "nb" => Some(true),
                "engelsk" | "english" | "en" => Some(false),
                _ => None,
            };
            if norwegian.is_some() {
                rest = tail;
            }
        }
        match rest {
            [] if norwegian.is_some() => {}
            ["versjon" | "version", number] => {
                let known = number.bytes().all(|b| b.is_ascii_digit())
                    && number
                        .parse::<u32>()
                        .is_ok_and(|n| (1..=LANGUAGE_VERSION).contains(&n));
                if !known {
                    // The language still applies to the rest of the file.
                    self.norwegian = norwegian.unwrap_or(false);
                    return self.err(
                        start,
                        line_end,
                        &format!(
                            "unknown language version '{number}'; this compiler knows versions 1 to {LANGUAGE_VERSION}"
                        ),
                    );
                }
            }
            _ => {
                return self.err(
                    start,
                    line_end,
                    "unknown directive; write '#språk norsk' or '#lang en'",
                );
            }
        }
        self.norwegian = norwegian.unwrap_or(false);
        self.pos = line_end;
        self.comments.push(Span {
            start,
            end: line_end,
        });
        Ok(())
    }

    fn word(&mut self) -> TokenKind {
        let rest = self.rest();
        let len = rest.find(|c| !is_ident_continue(c)).unwrap_or(rest.len());
        let text = &rest[..len];
        self.pos += len;
        if let Some(kw) = KEYWORDS.iter().find(|k| **k == text) {
            return TokenKind::Sym(kw);
        }
        if self.norwegian
            && let Some((_, kw)) = NORWEGIAN.iter().find(|(no, _)| *no == text)
        {
            return TokenKind::Sym(kw);
        }
        TokenKind::Ident(text.to_string())
    }

    fn digits(&mut self, radix: u32) -> String {
        let rest = self.rest();
        let len = rest
            .find(|c: char| c != '_' && !c.is_digit(radix))
            .unwrap_or(rest.len());
        self.pos += len;
        rest[..len].replace('_', "")
    }

    fn number(&mut self) -> Result<TokenKind, Diagnostic> {
        let start = self.pos;
        let radix = match self.rest().get(..2) {
            Some("0x") => 16,
            Some("0b") => 2,
            Some("0o") => 8,
            _ => 10,
        };
        if radix != 10 {
            self.pos += 2;
        }
        let mut text = self.digits(radix);
        // `tuple.0.1` must stay two integers, so no floats right after a dot.
        let after_dot = matches!(self.tokens.last(), Some(t) if t.kind == TokenKind::Sym(".") && t.span.end == start);
        let mut float = false;
        if radix == 10 && !after_dot {
            let mut rest = self.rest().chars();
            if rest.next() == Some('.') && rest.next().is_some_and(|c| c.is_ascii_digit()) {
                self.pos += 1;
                text.push('.');
                text.push_str(&self.digits(10));
                float = true;
            }
            let rest = self.rest();
            let exp_len = match rest.as_bytes() {
                [b'e' | b'E', b'+' | b'-', d, ..] if d.is_ascii_digit() => 2,
                [b'e' | b'E', d, ..] if d.is_ascii_digit() => 1,
                _ => 0,
            };
            if exp_len > 0 {
                text.push_str(&rest[..exp_len]);
                self.pos += exp_len;
                text.push_str(&self.digits(10));
                float = true;
            }
        }
        if let Some(c) = self.peek().filter(|c| is_ident_continue(*c)) {
            let end = self.pos + c.len_utf8();
            return self.err(
                start,
                end,
                "a number cannot be followed directly by a letter",
            );
        }
        if float {
            return match text.parse::<f64>() {
                Ok(v) if v.is_finite() => Ok(TokenKind::Float(v)),
                _ => self.err(start, self.pos, "number is too large for a Float"),
            };
        }
        if text.is_empty() {
            return self.err(start, self.pos, "expected digits after the number prefix");
        }
        match u64::from_str_radix(&text, radix) {
            Ok(v) => Ok(TokenKind::Int(v)),
            Err(_) => self.err(start, self.pos, "number is too large for a 64-bit integer"),
        }
    }

    /// Reads a string literal starting at its opening quote.
    fn string(&mut self) -> Result<Vec<StrPiece>, Diagnostic> {
        let start = self.pos;
        self.nesting += 1;
        if self.nesting > MAX_STRING_NESTING {
            return self.err(start, start + 1, "strings are nested too deeply");
        }
        self.pos += 1;
        let mut pieces = Vec::new();
        let mut text = String::new();
        loop {
            let at = self.pos;
            let Some(c) = self.peek().filter(|c| *c != '\n') else {
                let message = "string is missing its closing quote (\")";
                let end_of_line = Span {
                    start: self.pos,
                    end: self.pos,
                };
                let d = Diagnostic::new(
                    Span {
                        start,
                        end: start + 1,
                    },
                    message,
                );
                return Err(d.suggest(end_of_line, "\""));
            };
            self.pos += c.len_utf8();
            match c {
                '"' => break,
                '\\' => match self.peek() {
                    Some('(') => {
                        self.pos += 1;
                        let inner = self.interpolation(at)?;
                        if !text.is_empty() {
                            pieces.push(StrPiece::Text(std::mem::take(&mut text)));
                        }
                        pieces.push(StrPiece::Interp(inner));
                    }
                    Some('u') if self.rest().starts_with("u{") => {
                        let close = self.rest().find('}').unwrap_or(0);
                        let code = u32::from_str_radix(self.rest().get(2..close).unwrap_or(""), 16);
                        match code.ok().and_then(char::from_u32) {
                            Some(ch) => text.push(ch),
                            None => {
                                return self.err(
                                    at,
                                    at + 2,
                                    "bad \\u{...} escape; write a Unicode code point in hex, like \\u{1F600}",
                                );
                            }
                        }
                        self.pos += close + 1;
                    }
                    Some(e @ ('n' | 't' | 'r' | '0' | '\\' | '"')) => {
                        self.pos += 1;
                        text.push(match e {
                            'n' => '\n',
                            't' => '\t',
                            'r' => '\r',
                            '0' => '\0',
                            other => other,
                        });
                    }
                    _ => {
                        return self.err(
                            at,
                            at + 1,
                            "unknown escape in string; use \\n, \\t, \\r, \\0, \\\\, \\\", \\u{...} or \\(...)",
                        );
                    }
                },
                c => text.push(c),
            }
        }
        if !text.is_empty() || pieces.is_empty() {
            pieces.push(StrPiece::Text(text));
        }
        self.nesting -= 1;
        Ok(pieces)
    }

    /// Skips to the `)` that closes an interpolation; `self.pos` is just
    /// after `\(`. Returns the range of the expression inside.
    fn interpolation(&mut self, backslash: usize) -> Result<Span, Diagnostic> {
        let start = self.pos;
        let mut depth = 1u32;
        loop {
            match self.peek().filter(|c| *c != '\n') {
                Some('"') => drop(self.string()?),
                Some(c) => {
                    self.pos += c.len_utf8();
                    match c {
                        '(' => depth += 1,
                        ')' => depth -= 1,
                        _ => {}
                    }
                    if depth == 0 {
                        return Ok(Span {
                            start,
                            end: self.pos - 1,
                        });
                    }
                }
                None => {
                    return self.err(
                        backslash,
                        backslash + 2,
                        "interpolation is never closed; add ')'",
                    );
                }
            }
        }
    }
}
