// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Every suggested fix must actually fix the code.

use varde_syntax::{Lang, parse, parse_all};

/// Applies the first error's suggestion and returns the new source.
fn fixed(src: &str) -> (String, String) {
    let d = parse(src).expect_err("should not parse");
    let s = d
        .suggestion
        .as_ref()
        .unwrap_or_else(|| panic!("no suggestion for {:?}", d.message));
    (d.message.clone(), s.apply(src))
}

#[test]
fn applying_the_suggestion_fixes_the_code() {
    let cases = [
        (
            "fn f() {\n  lett x = 1\n}",
            "unknown word 'lett'; did you mean 'let'?",
            "fn f() {\n  let x = 1\n}",
        ),
        (
            "fn f() {\n  retrun 1\n}",
            "unknown word 'retrun'; did you mean 'return'?",
            "fn f() {\n  return 1\n}",
        ),
        (
            "stuct S {}",
            "unknown word 'stuct'; did you mean 'struct'?",
            "struct S {}",
        ),
        (
            "funksjon f() {}",
            "'funksjon' is a Norwegian keyword, but this file is in English mode",
            "fn f() {}",
        ),
        (
            "fn f() {\n  hvis a { }\n}",
            "'hvis' is a Norwegian keyword, but this file is in English mode",
            "fn f() {\n  if a { }\n}",
        ),
        (
            "fn f() { if a = b { } }",
            "'=' assigns; to compare two values use '=='",
            "fn f() { if a == b { } }",
        ),
        (
            "fn f() { while x = 1 { } }",
            "'=' assigns; to compare two values use '=='",
            "fn f() { while x == 1 { } }",
        ),
        (
            "fn f() {\n  print(\"a\"\n}",
            "expected ',' or ')'",
            "fn f() {\n  print(\"a\")\n}",
        ),
        (
            "fn f() { g(a b) }",
            "expected ',' or ')'",
            "fn f() { g(a, b) }",
        ),
        (
            "fn f() { let v = [1, 2 }",
            "expected ',' or ']'",
            "fn f() { let v = [1, 2] }",
        ),
        (
            "fn f() {\n  let s = \"abc\n}",
            "string is missing its closing quote (\")",
            "fn f() {\n  let s = \"abc\"\n}",
        ),
        (
            "fn main() {\n  print(\"a\")\n",
            "expected a statement or '}'",
            "fn main() {\n  print(\"a\")\n}",
        ),
        (
            "fn f() { a b }",
            "expected a line break or ';' before this",
            "fn f() { a; b }",
        ),
    ];
    for (src, message, expected) in cases {
        let (got_message, result) = fixed(src);
        assert_eq!(got_message, message, "{src:?}");
        assert_eq!(result, expected, "{src:?}");
        let (_, errors) = parse_all(&result);
        assert!(
            errors.is_empty(),
            "{src:?} -> {result:?} still has {errors:?}"
        );
    }
}

#[test]
fn names_far_from_keywords_get_no_hint() {
    for src in [
        "fn f() {\n  blåbær x\n}",
        "fn f() {\n  si x\n}",
        "fn f() {\n  abcdef x\n}",
    ] {
        let d = parse(src).unwrap_err();
        assert_eq!(
            d.message, "expected a line break or ';' before this",
            "{src}"
        );
    }
    // In Norwegian mode the alias is a keyword and parses.
    assert!(parse("#språk norsk\nfunksjon f() { hvis a { } }").is_ok());
}

#[test]
fn report_shows_the_suggestion_in_both_languages() {
    let src = "fn f() { if a = b { } }";
    let d = parse(src).unwrap_err();
    let en = d.report("a.varde", src, Lang::English);
    let no = d.report("a.varde", src, Lang::Norwegian);
    assert!(
        en.starts_with("error[E0124]: '=' assigns; to compare two values use '=='\n"),
        "{en}"
    );
    assert!(en.ends_with("  = help: write `==` instead\n"), "{en}");
    assert!(
        no.starts_with("feil[E0124]: '=' tilordner; bruk '==' for å sammenligne to verdier\n"),
        "{no}"
    );
    assert!(no.ends_with("  = forslag: skriv `==` i stedet\n"), "{no}");
}

#[test]
fn very_short_names_are_not_guessed() {
    for src in [
        "fn f() {\n  a b\n}",
        "fn f() {\n  i x\n}",
        "fn f() {\n  fo x\n}",
    ] {
        let d = parse(src).unwrap_err();
        assert_eq!(
            d.message, "expected a line break or ';' before this",
            "{src}"
        );
    }
}

#[test]
fn review_suggestions_fix_the_code() {
    let cases = [
        (
            "struct S {\n    var a Int\n}",
            "struct S {\n    var a: Int\n}",
        ),
        (
            "fn f() {\n    let x Int = 1\n}",
            "fn f() {\n    let x: Int = 1\n}",
        ),
        ("enum E { case a }", "enum E { a }"),
        (
            "fn f() {\n    let a = (b = 2)\n}",
            "fn f() {\n    let a = (b == 2)\n}",
        ),
        (
            "fn a() {\n    print(\"x\")\n\nfn b() {}\n",
            "fn a() {\n    print(\"x\")\n\n}\nfn b() {}\n",
        ),
    ];
    for (src, expected) in cases {
        let (_, result) = fixed(src);
        assert_eq!(result, expected, "{src:?}");
        assert!(parse_all(&result).1.is_empty(), "{result:?}");
    }
}

#[test]
fn no_semicolon_suggestion_where_it_cannot_help() {
    for src in [
        "struct S {\n    var a = 1 2\n}",
        "enum E { a b }",
        "fn f() { let 1 + = 2 }",
        "fn f() {\n    whle x < 3 { }\n}",
        "fn f() { g(a b) }",
    ] {
        for d in parse_all(src).1 {
            let semicolon = d.suggestion.as_ref().is_some_and(|s| s.replacement == ";");
            assert!(!semicolon, "{src:?}: {:?}", d.message);
        }
    }
}
