// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Error recovery: one run reports every independent mistake once.

use varde_syntax::{ItemKind, line_col, parse_all};

/// `(line, message)` of every error in `src`.
fn errors(src: &str) -> Vec<(usize, String)> {
    parse_all(src)
        .1
        .into_iter()
        .map(|d| (line_col(src, d.span.start).0, d.message))
        .collect()
}

#[test]
fn reports_several_errors_in_one_file() {
    let src = "fn main() {\n    let a = 1 +\n}\n\nfn b() {\n    print(\"x\" \"y\")\n}\n\nstruct S { 42 }\n";
    let found = errors(src);
    assert_eq!(
        found,
        [
            (3, "expected an expression".to_string()),
            (6, "expected ',' or ')'".to_string()),
            (
                9,
                "expected a member (let, var, fn, const, ...) or '}'".to_string()
            ),
        ]
    );
}

#[test]
fn good_code_around_errors_is_still_read() {
    let src = "fn a() {\n    let x = )\n    let y = 2\n    y\n}\nfn b() {}\nstruct S {\n    var x = §\n    var y = 1\n}\n";
    let (file, errs) = parse_all(src);
    assert_eq!(errs.len(), 2, "{errs:?}");
    assert_eq!(file.items.len(), 3);
    let ItemKind::Fn(a) = &file.items[0].kind else {
        panic!()
    };
    // The bad `let` is dropped; the two good statements remain.
    assert_eq!(a.body.as_ref().unwrap().stmts.len(), 2);
    let ItemKind::Type(s) = &file.items[2].kind else {
        panic!()
    };
    assert_eq!(s.members.len(), 2, "lexer skipped '§', the field remains");
}

#[test]
fn a_broken_declaration_skips_to_the_next_one() {
    let src = "fn (a) { x }\nstruct {\n  var a = 1\n}\nfn ok() {}\n";
    let (file, errs) = parse_all(src);
    assert_eq!(errs.len(), 2, "{errs:?}");
    assert_eq!(file.items.len(), 1);
    let ItemKind::Fn(f) = &file.items[0].kind else {
        panic!()
    };
    assert_eq!(f.name.name, "ok");
}

#[test]
fn missing_separators_are_reported_and_both_statements_kept() {
    let (file, errs) = parse_all("fn f() {\n  a b c\n}");
    assert_eq!(errs.len(), 2);
    let ItemKind::Fn(f) = &file.items[0].kind else {
        panic!()
    };
    assert_eq!(f.body.as_ref().unwrap().stmts.len(), 3);
}

#[test]
fn lexer_errors_are_all_reported_without_cascades() {
    let src = "fn f() {\n  let a = 1 § 2\n  let b = \"open\n  let c = 0x\n  let d = 9abc\n  /* never closed";
    let found = errors(src);
    let lines: Vec<usize> = found.iter().map(|e| e.0).collect();
    // The missing '}' is inside the open comment, so it is not a second error.
    assert_eq!(lines, [2, 3, 4, 5, 6], "{found:?}");
    assert_eq!(found[0].1, "unexpected character '§'");
    assert!(found[1].1.starts_with("string is missing"));
    assert!(found[4].1.starts_with("comment is never closed"));
}

#[test]
fn errors_stop_at_fifty() {
    let src = "fn f() {\n".to_string() + &"  let = 1\n".repeat(500) + "}";
    let found = errors(&src);
    assert_eq!(found.len(), 51);
    assert_eq!(found[50].1, "too many errors; stopping after 50");
    let lexer = "§ ".repeat(200);
    assert_eq!(errors(&lexer).len(), 51);
}

#[test]
fn unclosed_block_suggests_the_brace() {
    let src = "fn main() {\n  print(\"a\")\n";
    let (_, errs) = parse_all(src);
    assert_eq!(errs.len(), 1);
    let s = errs[0].suggestion.as_ref().unwrap();
    assert_eq!((s.span.start, s.replacement.as_str()), (src.len(), "}"));
}

#[test]
fn recovery_always_terminates() {
    // Inputs that once could make a recovering parser loop or explode.
    for src in [
        "}",
        "}}}}",
        ")",
        "fn f() { ) }",
        "fn f() { } }",
        "struct S { } }",
        "@",
        "pub",
        "fn f() { match a { ",
        "fn f() { if { } }",
        "{{{{",
        "fn f() {\n}\n}\nfn g() {}",
        "app A { vis }",
        "enum E { a( }",
        "fn f() { [1, 2 }",
    ] {
        let (_, errs) = parse_all(src);
        assert!(!errs.is_empty() && errs.len() <= 51, "{src:?}: {errs:?}");
    }
}

#[test]
fn an_unclosed_paren_in_a_skipped_statement_does_not_swallow_the_block() {
    // The first error is the '='; the statement is skipped. Its unclosed
    // '(' must not make the parser eat main's '}' and then complain about
    // the end of the file.
    let src = "fn main() {\n    if x = 2 {\n        print(\"a\"\n    }\n}\nfn g() {}\n";
    let (file, errs) = parse_all(src);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(file.items.len(), 2);
}

#[test]
fn review_cases_give_one_message_each() {
    // (source, expected messages in order) from the V2 review.
    let cases: &[(&str, &[&str])] = &[
        (
            "fn a() {\n    print(\"x\")\n\nfn b() {\n    print(\"y\")\n}\n",
            &["this '{' is never closed; add '}' before the next declaration"],
        ),
        (
            "fn f() {\n    whle x < 3 { }\n}\n",
            &["unknown word 'whle'; did you mean 'while'?"],
        ),
        (
            "fn f() {\n    hvis x == 1 { }\n}\n",
            &["'hvis' is a Norwegian keyword, but this file is in English mode"],
        ),
        (
            "struct S {\n    vra a: Int\n}\n",
            &["unknown word 'vra'; did you mean 'var'?"],
        ),
        (
            "fn ( {}\nenmu E { a }\nfn ok() {}\n",
            &[
                "expected a function name after 'fn'",
                "unknown word 'enmu'; did you mean 'enum'?",
            ],
        ),
    ];
    for (src, expected) in cases {
        let found: Vec<String> = parse_all(src).1.into_iter().map(|d| d.message).collect();
        assert_eq!(&found, expected, "{src:?}");
    }
}
