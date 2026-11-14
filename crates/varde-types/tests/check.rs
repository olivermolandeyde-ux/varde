// SPDX-License-Identifier: Apache-2.0
use varde_syntax::parse;
use varde_types::check;

fn errors(src: &str) -> Vec<String> {
    match check(&parse(src).unwrap()) {
        Ok(()) => Vec::new(),
        Err(errors) => errors.into_iter().map(|d| d.message).collect(),
    }
}

#[test]
fn valid_programs_pass() {
    assert!(errors("fn main() { print(\"a\"); hjelp() }\nfn hjelp() { main() }").is_empty());
}

#[test]
fn main_is_required() {
    assert_eq!(errors(""), ["no 'main' function; add: fn main() { }"]);
}

#[test]
fn unknown_function() {
    assert_eq!(
        errors("fn main() { skriv(\"a\") }"),
        ["unknown function 'skriv'"]
    );
}

#[test]
fn duplicate_function() {
    assert_eq!(
        errors("fn main() {}\nfn main() {}"),
        ["function 'main' is defined more than once"]
    );
}

#[test]
fn print_is_reserved_and_takes_one_string() {
    assert_eq!(
        errors("fn main() { print(); print(\"a\", \"b\") }\nfn print() {}"),
        [
            "'print' is built in and cannot be redefined",
            "'print' takes exactly one string",
            "'print' takes exactly one string"
        ]
    );
}

#[test]
fn own_functions_take_no_arguments() {
    assert_eq!(
        errors("fn main() { main(\"a\") }"),
        ["function 'main' takes no arguments"]
    );
}

#[test]
fn all_errors_are_reported_at_once() {
    assert_eq!(errors("fn a() { b(); c() }").len(), 3);
}

#[test]
fn the_rest_of_the_language_is_reported_as_unsupported_not_miscompiled() {
    let yet = "the compiler cannot generate code for it yet";
    for src in [
        "struct S {}\nfn main() {}",
        "fn main() { let a = 1 }",
        "fn main() { print(\"a \\(1)\") }",
        "fn main() { f(tekst: \"a\") }\nfn f(tekst: String) {}",
        "import a\nfn main() {}",
        "pub fn main() {}",
        "async fn main() {}",
        "fn main() -> Int { 1 }",
        "fn main() { print(\"a\") { } }",
    ] {
        let found = errors(src);
        assert!(found.iter().any(|m| m.contains(yet)), "{src}: {found:?}");
    }
}
