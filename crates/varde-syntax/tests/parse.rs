// SPDX-License-Identifier: Apache-2.0
use varde_syntax::{Expr, Stmt, TokenKind, lex, line_col, parse};

/// Message and 1-based line:column of the error `src` must produce.
fn err(src: &str) -> (String, usize, usize) {
    let d = parse(src).expect_err("source should not parse");
    let (line, col) = line_col(src, d.span.start);
    (d.message, line, col)
}

#[test]
fn parses_hello() {
    let program = parse("fn main() {\n    print(\"Hei, verden!\")\n}\n").unwrap();
    assert_eq!(program.funcs.len(), 1);
    assert_eq!(program.funcs[0].name.name, "main");
    let Stmt::Call(call) = &program.funcs[0].body[0];
    assert_eq!(call.callee.name, "print");
    let Expr::Str { value, .. } = &call.args[0];
    assert_eq!(value, "Hei, verden!");
}

#[test]
fn empty_file_is_an_empty_program() {
    assert!(parse("").unwrap().funcs.is_empty());
    assert!(parse("  // only a comment").unwrap().funcs.is_empty());
}

#[test]
fn identifiers_may_use_any_letters() {
    let kinds: Vec<_> = lex("blåbær _x1 fn fnord")
        .unwrap()
        .into_iter()
        .map(|t| t.kind)
        .collect();
    assert_eq!(
        kinds,
        [
            TokenKind::Ident("blåbær".into()),
            TokenKind::Ident("_x1".into()),
            TokenKind::Fn,
            TokenKind::Ident("fnord".into()),
            TokenKind::Eof
        ]
    );
}

#[test]
fn string_escapes() {
    let tokens = lex(r#""a\n\t\0\\\"b""#).unwrap();
    assert_eq!(tokens[0].kind, TokenKind::Str("a\n\t\0\\\"b".into()));
    assert_eq!(tokens[0].span.end, 14);
}

#[test]
fn comments_end_at_the_line_break() {
    let program = parse("// fn a() {}\nfn b() {} // fn c() {}").unwrap();
    assert_eq!(program.funcs.len(), 1);
    assert_eq!(program.funcs[0].name.name, "b");
}

#[test]
fn several_arguments_parse() {
    let program = parse("fn main() { f(\"a\", \"b\") }").unwrap();
    let Stmt::Call(call) = &program.funcs[0].body[0];
    assert_eq!(call.args.len(), 2);
    assert_eq!((call.span.start, call.span.end), (12, 23));
}

#[test]
fn column_counts_characters_not_bytes() {
    // 'æøå' is six bytes but three columns.
    assert_eq!(
        err("fn æøå() { % }"),
        ("unexpected character '%'".into(), 1, 12)
    );
}

#[test]
fn errors_point_at_the_problem() {
    assert_eq!(
        err("main() {}"),
        ("expected 'fn' to start a function".into(), 1, 1)
    );
    assert_eq!(
        err("fn () {}"),
        ("expected a function name after 'fn'".into(), 1, 4)
    );
    assert_eq!(
        err("fn main {}"),
        ("expected '(' after the function name".into(), 1, 9)
    );
    assert_eq!(
        err("fn main() {\n  print(\"a\"\n}"),
        ("expected ',' or ')'".into(), 3, 1)
    );
    assert_eq!(
        err("fn main() {\n  print(x)\n}"),
        ("expected a string literal".into(), 2, 9)
    );
    assert_eq!(
        err("fn main() {"),
        ("expected a statement or '}'".into(), 1, 12)
    );
    assert_eq!(
        err("fn main() { print }"),
        ("expected '(' after the name to call it".into(), 1, 19)
    );
    assert_eq!(
        err("fn main() { f(\"a\" \"b\") }"),
        ("expected ',' or ')'".into(), 1, 19)
    );
}

#[test]
fn bad_strings_are_reported() {
    assert_eq!(
        err("fn main() { print(\"abc) }").0,
        "string is missing its closing quote (\")"
    );
    assert_eq!(err("fn main() { print(\"a\nb\") }").2, 19);
    let (message, line, col) = err(r#"fn main() { print("a\q") }"#);
    assert!(message.starts_with("unknown escape"));
    assert_eq!((line, col), (1, 21));
    assert!(parse("\"\\").is_err());
}

#[test]
fn render_formats_file_line_column() {
    let src = "fn main() {\n    ?\n}";
    let d = parse(src).unwrap_err();
    assert_eq!(
        d.render("a.varde", src),
        "a.varde:2:5: error: unexpected character '?'"
    );
}
