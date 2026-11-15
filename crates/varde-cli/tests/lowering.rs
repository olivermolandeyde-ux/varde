// SPDX-License-Identifier: Apache-2.0
//! What the code generator refuses: it must say so, never emit wrong code.

fn errors(src: &str) -> Vec<String> {
    match varde_cli::compile(src) {
        Ok(_) => Vec::new(),
        Err(e) => e.into_iter().map(|d| d.message).collect(),
    }
}

#[test]
fn main_is_required() {
    assert_eq!(errors(""), ["no 'main' function; add: fn main() { }"]);
    assert_eq!(
        errors("fn hjelp() {}"),
        ["no 'main' function; add: fn main() { }"]
    );
}

#[test]
fn what_is_not_lowered_yet_is_reported_not_miscompiled() {
    // Shrinks as V4 goes on (docs/STUBS.md); every entry must stay valid
    // Varde, so `check` accepts it.
    for src in [
        "enum F: Error { a }\nfn f() throws -> Int { throw F.a }\nfn main() { let a = try? f() }",
        "fn main() { let a = [1, 2] }",
        "fn main() { let f = { (x: Int) -> Int in x } }",
        "enum E { a, b }\nfn main() { let e: E = .a\nmatch e {\n.a => print(\"a\")\n.b => print(\"b\")\n} }",
        "fn main() { let (x, y) = (1, 2) }",
        "fn main() { let a: Int? = 1\nif let b = a { print(\"\\(b)\") } }",
    ] {
        assert!(
            varde_cli::check(src).is_ok(),
            "{src}: {:?}",
            varde_cli::check(src).err()
        );
        let found = errors(src);
        assert!(
            found.iter().any(|m| m == varde_ir::lower::NOT_YET),
            "{src}: {found:?}"
        );
    }
}
