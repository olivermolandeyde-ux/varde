// SPDX-License-Identifier: LicenseRef-VTL-1.0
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
        "struct S {\n    var n: Int\n    fn f() -> Int { n }\n}\nfn main() {\n    let s = S(n: 1)\n    let g = s.f\n    print(\"\\(g())\")\n}\n",
        "async fn g() -> Int { 1 }\nasync fn f() { while (await g()) > 5 { } }\napp A { vis { Kolonne { Knapp(\"x\") { await f() } } } }",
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
