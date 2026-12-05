// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! `match` must cover every value, and the error names what is missing.

fn first_error(src: &str) -> String {
    varde_cli::check(src)
        .err()
        .map(|e| e[0].message.clone())
        .unwrap_or_default()
}

#[test]
fn missing_cases_are_listed() {
    let cases = [
        (
            "enum Form { sirkel(Float), kvadrat(Float), punkt }\nfn f(x: Form) -> Int {\n    match x {\n        .punkt => 0\n    }\n}\n",
            ".sirkel(_), .kvadrat(_)",
        ),
        (
            "enum A { x, y }\nfn f(a: (A, Bool)) -> Int {\n    match a {\n        (.x, _) => 0\n        (.y, true) => 1\n    }\n}\n",
            "(.y, false)",
        ),
        (
            "fn f(a: Bool?) -> Int {\n    match a {\n        .some(true) => 1\n    }\n}\n",
            ".some(false), nil",
        ),
        (
            "enum R { ok(Int), feil }\nfn f(r: R?) -> Int {\n    match r {\n        .some(.ok(n)) => n\n        nil => 0\n    }\n}\n",
            ".some(.feil)",
        ),
        (
            "fn f(s: String) -> Int {\n    match s {\n        \"a\" => 1\n    }\n}\n",
            "_",
        ),
    ];
    for (src, missing) in cases {
        assert_eq!(
            first_error(src),
            format!("this 'match' does not cover every value; missing: {missing}"),
            "{src}"
        );
    }
}

#[test]
fn the_suggestion_adds_the_missing_arms() {
    let src = "enum R { a, b, c }\nfn f(r: R) -> Int {\n    match r {\n        .a => 1\n    }\n}\n";
    let d = varde_cli::check(src).unwrap_err().remove(0);
    let fix = d.suggestion.expect("a suggestion");
    assert_eq!(fix.replacement, "    .b => { }\n    .c => { }\n");
}

#[test]
fn complete_matches_pass() {
    let src = "enum R { a, b(Int) }\nfn f(r: R?, p: (Bool, Bool)) -> Int {\n    let x = match r {\n        .some(.a) => 1\n        .some(.b(n)) => n\n        nil => 0\n    }\n    match p {\n        (true, _) => x\n        (false, true) => 1\n        (false, false) => 2\n    }\n}\n";
    assert_eq!(first_error(src), "");
}
