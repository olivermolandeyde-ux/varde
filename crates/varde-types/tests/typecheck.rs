// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! First checks of the V3 type checker.

use varde_syntax::parse;
use varde_types::check_program;

fn errors(src: &str) -> Vec<String> {
    let file = parse(src).unwrap_or_else(|d| panic!("{}", d.render("test", src)));
    let checked = check_program(&file);
    let std: Vec<String> = checked
        .std_errors
        .iter()
        .map(|d| d.message.clone())
        .collect();
    assert!(std.is_empty(), "standard library errors: {std:#?}");
    checked.errors.into_iter().map(|d| d.message).collect()
}

#[test]
fn standard_library_is_clean() {
    assert_eq!(errors(""), Vec::<String>::new());
}

#[test]
fn small_programs() {
    assert_eq!(
        errors("fn main() {\n    print(\"Hei\")\n}\n"),
        Vec::<String>::new()
    );
    assert_eq!(
        errors("fn f() -> Int {\n    let a = 1\n    a + 2\n}\n"),
        Vec::<String>::new()
    );
    assert_eq!(
        errors("fn f() -> Int {\n    \"x\"\n}\n"),
        ["expected 'Int', found 'String'"]
    );
}

#[test]
fn large_symbol_sets_and_shadowing_stay_deterministic() {
    let mut src = String::new();
    for i in 0..2_000 {
        src.push_str(&format!("fn f{i}() -> Int {{ {i} }}\n"));
    }
    src.push_str(
        "fn main() {\n    let x = 1\n    {\n        let x = 2\n        print(\"\\(x)\")\n    }\n}\n",
    );
    assert_eq!(errors(&src), Vec::<String>::new());
    assert_eq!(errors(&src), Vec::<String>::new());
    assert_eq!(
        errors("fn f() {}\nfn f() {}\n"),
        ["'f' is declared more than once"]
    );
}

#[test]
fn every_type_error_is_in_the_catalogue() {
    // A sample of programs that each produce several kinds of errors.
    let programs = [
        "fn f() -> Int {\n    \"x\"\n}\n",
        "fn f() {\n    skriv(1)\n    let a = 1\n    a = 2\n    let b: Strng = 1\n}\n",
        "fn f() {\n    let d = Dir()\n    g()\n}\nasync fn g() {}\n",
        "enum E { a, b }\nfn f(e: E) -> Int {\n    match e {\n        .a => 1\n    }\n}\n",
    ];
    for src in programs {
        let file = parse(src).unwrap();
        for d in check_program(&file).errors {
            let entry = varde_syntax::messages::lookup(&d.message);
            assert!(
                entry.complete,
                "{src:?}: not in the catalogue: {:?}",
                d.message
            );
        }
    }
}
