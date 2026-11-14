// SPDX-License-Identifier: Apache-2.0
use crate::{Call, Diagnostic, Expr, FnDecl, Ident, Program, Span, Stmt, Token, TokenKind, lex};

/// Parses a whole source file.
pub fn parse(src: &str) -> Result<Program, Diagnostic> {
    let mut p = Parser {
        tokens: lex(src)?,
        pos: 0,
    };
    let mut funcs = Vec::new();
    while p.peek().kind != TokenKind::Eof {
        funcs.push(p.fn_decl()?);
    }
    Ok(Program { funcs })
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> &Token {
        // `lex` always ends with Eof and `next` never moves past it.
        &self.tokens[self.pos]
    }

    fn next(&mut self) -> Token {
        let token = self.tokens[self.pos].clone();
        if token.kind != TokenKind::Eof {
            self.pos += 1;
        }
        token
    }

    fn expect(&mut self, kind: TokenKind, what: &str) -> Result<Span, Diagnostic> {
        let token = self.next();
        if token.kind == kind {
            Ok(token.span)
        } else {
            Err(Diagnostic::new(token.span, format!("expected {what}")))
        }
    }

    fn ident(&mut self, what: &str) -> Result<Ident, Diagnostic> {
        let token = self.next();
        match token.kind {
            TokenKind::Ident(name) => Ok(Ident {
                name,
                span: token.span,
            }),
            _ => Err(Diagnostic::new(token.span, format!("expected {what}"))),
        }
    }

    fn fn_decl(&mut self) -> Result<FnDecl, Diagnostic> {
        self.expect(TokenKind::Fn, "'fn' to start a function")?;
        let name = self.ident("a function name after 'fn'")?;
        self.expect(TokenKind::LParen, "'(' after the function name")?;
        self.expect(TokenKind::RParen, "')'")?;
        self.expect(TokenKind::LBrace, "'{' to start the function body")?;
        let mut body = Vec::new();
        while self.peek().kind != TokenKind::RBrace {
            body.push(Stmt::Call(self.call()?));
        }
        self.next();
        Ok(FnDecl { name, body })
    }

    fn call(&mut self) -> Result<Call, Diagnostic> {
        let callee = self.ident("a statement or '}'")?;
        self.expect(TokenKind::LParen, "'(' after the name to call it")?;
        let mut args = Vec::new();
        while self.peek().kind != TokenKind::RParen {
            if !args.is_empty() {
                self.expect(TokenKind::Comma, "',' or ')'")?;
            }
            let token = self.next();
            match token.kind {
                TokenKind::Str(value) => args.push(Expr::Str {
                    value,
                    span: token.span,
                }),
                _ => return Err(Diagnostic::new(token.span, "expected a string literal")),
            }
        }
        let end = self.next().span.end;
        Ok(Call {
            span: Span {
                start: callee.span.start,
                end,
            },
            callee,
            args,
        })
    }
}
