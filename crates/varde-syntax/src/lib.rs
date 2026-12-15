// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Lexer, syntax tree and parser for Varde (docs/spec.md, sections 2 and 3).

mod ast;
pub mod fmt;
mod lexer;
pub mod messages;
mod parser;
pub mod vapi;

pub use ast::*;
pub use lexer::{Lexed, StrPiece, Token, TokenKind, lex, lex_all, lex_range, reserved_words};
pub use parser::{edit_distance, parse, parse_all};

/// Byte range in the source text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

/// Language of diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    English,
    Norwegian,
}

/// A fix the user can apply: replace `span` with `replacement`. An empty
/// span means "insert here".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub span: Span,
    pub replacement: String,
}

impl Suggestion {
    /// `src` with the fix applied.
    pub fn apply(&self, src: &str) -> String {
        let (start, end) = (self.span.start.min(src.len()), self.span.end.min(src.len()));
        format!(
            "{}{}{}",
            &src[..start],
            self.replacement,
            &src[end.max(start)..]
        )
    }
}

/// A compile error tied to a place in the source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub span: Span,
    /// The English text. Code and Norwegian text come from `messages`.
    pub message: String,
    /// Boxed to keep `Result<_, Diagnostic>` small: the parser is recursive.
    pub suggestion: Option<Box<Suggestion>>,
}

impl Diagnostic {
    pub fn new(span: Span, message: impl Into<String>) -> Self {
        Self {
            span,
            message: message.into(),
            suggestion: None,
        }
    }

    /// Adds a suggested fix.
    pub fn suggest(mut self, span: Span, replacement: impl Into<String>) -> Self {
        let replacement = replacement.into();
        self.suggestion = Some(Box::new(Suggestion { span, replacement }));
        self
    }

    /// Stable code such as `E0108`.
    pub fn code(&self) -> &'static str {
        messages::lookup(&self.message).code
    }

    pub fn text(&self, lang: Lang) -> String {
        match lang {
            Lang::English => self.message.clone(),
            Lang::Norwegian => messages::lookup(&self.message).norwegian,
        }
    }

    /// `file:line:col: error: message`, 1-based, column counted in characters.
    pub fn render(&self, file: &str, src: &str) -> String {
        let (line, col) = line_col(src, self.span.start);
        format!("{file}:{line}:{col}: error: {}", self.message)
    }

    /// The full report: code, message, position, the source line with a
    /// marker under the problem, and the suggested fix if there is one.
    pub fn report(&self, file: &str, src: &str, lang: Lang) -> String {
        let (line, col) = line_col(src, self.span.start);
        let start = self.span.start.min(src.len());
        let line_start = src[..start].rfind('\n').map_or(0, |i| i + 1);
        let line_end = src[start..].find('\n').map_or(src.len(), |i| start + i);
        // Very long lines are cut to a window around the problem, and
        // control characters are shown as '?' so they cannot disturb the
        // terminal. Both keep one character per column.
        let full: Vec<char> = src[line_start..line_end].chars().collect();
        let first = (col - 1).saturating_sub(60);
        let last = (col - 1 + 60).min(full.len());
        let mut text: String = full[first..last]
            .iter()
            .map(|&c| {
                if c == '\t' {
                    ' '
                } else if c.is_control() {
                    '?'
                } else {
                    c
                }
            })
            .collect();
        let mut marker_col = col - first;
        if first > 0 {
            text.insert(0, '…');
            marker_col += 1;
        }
        if last < full.len() {
            text.push('…');
        }
        let end = self.span.end.clamp(start, line_end);
        let width = src[start..end].chars().count().clamp(1, 60);
        let gutter = " ".repeat(line.to_string().len());
        let (error, help) = match lang {
            Lang::English => ("error", "help"),
            Lang::Norwegian => ("feil", "forslag"),
        };
        let mut out = format!(
            "{error}[{}]: {}\n{gutter}--> {file}:{line}:{col}\n{gutter} |\n{line} | {text}\n{gutter} | {}{}\n",
            self.code(),
            self.text(lang),
            " ".repeat(marker_col - 1),
            "^".repeat(width),
        );
        if let Some(s) = &self.suggestion {
            // A trailing line break in a fix is not shown; it would split
            // the help line.
            let shown = s.replacement.trim_end_matches('\n');
            let empty = s.span.start == s.span.end;
            let advice = match (lang, empty, s.replacement.is_empty()) {
                (Lang::English, true, _) => format!("insert `{shown}`"),
                (Lang::English, false, true) => "remove this".to_string(),
                (Lang::English, false, false) => format!("write `{shown}` instead"),
                (Lang::Norwegian, true, _) => format!("sett inn `{shown}`"),
                (Lang::Norwegian, false, true) => "fjern dette".to_string(),
                (Lang::Norwegian, false, false) => format!("skriv `{shown}` i stedet"),
            };
            out.push_str(&format!("{gutter} = {help}: {advice}\n"));
        }
        out
    }
}

/// 1-based line and column (in characters) of a byte offset.
pub fn line_col(src: &str, offset: usize) -> (usize, usize) {
    let mut end = offset.min(src.len());
    while !src.is_char_boundary(end) {
        end -= 1;
    }
    let before = &src[..end];
    let line = before.matches('\n').count() + 1;
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    (line, before[line_start..].chars().count() + 1)
}
