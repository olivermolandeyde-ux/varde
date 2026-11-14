// SPDX-License-Identifier: Apache-2.0
use crate::{Diagnostic, Span};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenKind {
    Fn,
    Ident(String),
    Str(String),
    LParen,
    RParen,
    LBrace,
    RBrace,
    Comma,
    Eof,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

/// Splits source text into tokens. The last token is always `Eof`.
pub fn lex(src: &str) -> Result<Vec<Token>, Diagnostic> {
    let mut tokens = Vec::new();
    let mut chars = src.char_indices().peekable();
    while let Some(&(start, c)) = chars.peek() {
        let simple = match c {
            '(' => Some(TokenKind::LParen),
            ')' => Some(TokenKind::RParen),
            '{' => Some(TokenKind::LBrace),
            '}' => Some(TokenKind::RBrace),
            ',' => Some(TokenKind::Comma),
            _ => None,
        };
        if let Some(kind) = simple {
            chars.next();
            tokens.push(Token {
                kind,
                span: Span {
                    start,
                    end: start + 1,
                },
            });
        } else if c.is_whitespace() {
            chars.next();
        } else if c == '/' && src[start..].starts_with("//") {
            while chars.next_if(|&(_, c)| c != '\n').is_some() {}
        } else if c == '_' || c.is_alphabetic() {
            let mut end = start;
            while let Some((i, c)) = chars.next_if(|&(_, c)| c == '_' || c.is_alphanumeric()) {
                end = i + c.len_utf8();
            }
            let text = &src[start..end];
            let kind = if text == "fn" {
                TokenKind::Fn
            } else {
                TokenKind::Ident(text.into())
            };
            tokens.push(Token {
                kind,
                span: Span { start, end },
            });
        } else if c == '"' {
            chars.next();
            let mut value = String::new();
            let end = loop {
                match chars.next() {
                    Some((i, '"')) => break i + 1,
                    Some((i, '\\')) => {
                        let escaped = match chars.next() {
                            Some((_, 'n')) => '\n',
                            Some((_, 't')) => '\t',
                            Some((_, '0')) => '\0',
                            Some((_, '\\')) => '\\',
                            Some((_, '"')) => '"',
                            _ => {
                                return Err(Diagnostic::new(
                                    Span {
                                        start: i,
                                        end: i + 1,
                                    },
                                    "unknown escape in string; use \\n, \\t, \\0, \\\\ or \\\"",
                                ));
                            }
                        };
                        value.push(escaped);
                    }
                    Some((_, c)) if c != '\n' => value.push(c),
                    _ => {
                        return Err(Diagnostic::new(
                            Span {
                                start,
                                end: start + 1,
                            },
                            "string is missing its closing quote (\")",
                        ));
                    }
                }
            };
            tokens.push(Token {
                kind: TokenKind::Str(value),
                span: Span { start, end },
            });
        } else {
            return Err(Diagnostic::new(
                Span {
                    start,
                    end: start + c.len_utf8(),
                },
                format!("unexpected character '{c}'"),
            ));
        }
    }
    tokens.push(Token {
        kind: TokenKind::Eof,
        span: Span {
            start: src.len(),
            end: src.len(),
        },
    });
    Ok(tokens)
}
