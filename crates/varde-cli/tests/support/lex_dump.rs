// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Canonical token dumps with number values, for the Varde lexer tests of
//! V10.3 (`lex_values`, `lex_range`), and the matching Varde driver code.
//!
//! A dump is `NORWEGIAN=0|1`, the errors (`ERR|code|start|end|hex(text)`),
//! the comments (`CMT|start|end`) and the tokens
//! (`TOK|kind|start|end|nl|space`), where integers are `I:<decimal>` and
//! floats `F:0x<16 hex digits>`.

// Each test file uses its own subset of these helpers.
#![allow(dead_code)]

use varde_syntax::{Lexed, StrPiece, TokenKind};

fn hex(text: &str) -> String {
    text.bytes().map(|b| format!("{b:02x}")).collect()
}

fn error_line(e: &varde_syntax::Diagnostic) -> String {
    let suggestion = e.suggestion.as_ref().map_or(String::new(), |s| {
        format!(
            "|SUG:{}:{}:{}",
            s.span.start,
            s.span.end,
            hex(&s.replacement)
        )
    });
    format!(
        "ERR|{}|{}|{}|{}{suggestion}\n",
        e.code(),
        e.span.start,
        e.span.end,
        hex(&e.message)
    )
}

/// The canonical token dump of Rust's `lex_all`, with number values:
/// integers in decimal, floats as their bits.
pub fn rust_value_dump(src: &str) -> String {
    let (lexed, errors) = varde_syntax::lex_all(src);
    let errors: String = errors.iter().map(error_line).collect();
    tokens_dump(&lexed, &errors)
}

/// Rust's `lex_range`: the first error alone, or the dump of the tokens.
pub fn rust_range_dump(src: &str, start: usize, end: usize, norwegian: bool) -> String {
    match varde_syntax::lex_range(src, varde_syntax::Span { start, end }, norwegian) {
        Ok(lexed) => tokens_dump(&lexed, ""),
        Err(e) => error_line(&e),
    }
}

/// `NORWEGIAN`, the given error lines, the comments and the tokens.
fn tokens_dump(lexed: &Lexed, errors: &str) -> String {
    let mut out = format!("NORWEGIAN={}\n", u8::from(lexed.norwegian));
    out.push_str(errors);
    for c in &lexed.comments {
        out.push_str(&format!("CMT|{}|{}\n", c.start, c.end));
    }
    for t in &lexed.tokens {
        let kind = match &t.kind {
            TokenKind::Ident(s) => format!("N:{}", hex(s)),
            TokenKind::Int(v) => format!("I:{v}"),
            TokenKind::Float(f) => format!("F:0x{:016X}", f.to_bits()),
            TokenKind::Sym(s) => format!("P:{}", hex(s)),
            TokenKind::Str(parts) => {
                let mut s = String::from("S");
                for p in parts {
                    match p {
                        StrPiece::Text(text) => s.push_str(&format!("|T:{}", hex(text))),
                        StrPiece::Interp(span) => {
                            s.push_str(&format!("|X:{}:{}", span.start, span.end))
                        }
                    }
                }
                s
            }
            TokenKind::Error => "E".to_string(),
            TokenKind::Eof => "Z".to_string(),
        };
        out.push_str(&format!(
            "TOK|{kind}|{}|{}|{}|{}\n",
            t.span.start,
            t.span.end,
            u8::from(t.nl_before),
            u8::from(t.space_before)
        ));
    }
    out
}

/// A Varde string literal for arbitrary source text.
pub fn source_literal(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\0' => out.push_str("\\0"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{{{:X}}}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub const VALUE_DRIVER: &str = "// SPDX-License-Identifier: LicenseRef-VTL-1.0
fn verdi_dump(lexed: Lexed) {
    print(\"NORWEGIAN=\\(if lexed.norwegian { 1 } else { 0 })\")
    for e in lexed.errors {
        print(err_line(e))
    }
    for c in lexed.comments {
        print(\"CMT|\\(c.start)|\\(c.end)\")
    }
    for t in lexed.tokens {
        print(\"TOK|\\(verdi(t.kind))|\\(t.start)|\\(t.end)|\\(if t.nl_before { 1 } else { 0 })|\\(if t.space_before { 1 } else { 0 })\")
    }
}

fn verdi(kind: TokenKind) -> String {
    match kind {
        .heltall(s) => \"I:\\(int_value(s))\"
        .flyttall(s) => \"F:\\(flyt(s))\"
        _ => token_dump(kind)
    }
}

// Like Rust's `lex_range`: the first error alone, or the tokens.
fn range_dump(lexed: Lexed) {
    if lexed.errors.antall > 0 {
        let e = lexed.errors[0]
        print(err_line(e))
    } else {
        verdi_dump(lexed)
    }
}

// An error with Rust's optional suggestion (`|SUG:start:end:hex`).
fn err_line(e: LexError) -> String {
    var line = \"ERR|\\(e.code)|\\(e.start)|\\(e.end)|\\(hex(error_text(e, \"en\")))\"
    if let s = e.suggestion {
        line += \"|SUG:\\(s.start):\\(s.end):\\(hex(s.replacement))\"
    }
    line
}

fn flyt(s: String) -> String {
    match float_value(s) {
        .bits(b) => dump_bits(b)
        .overflow => \"OVERFLOW\"
    }
}

";
