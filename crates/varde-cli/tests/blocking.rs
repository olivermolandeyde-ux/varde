// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Goal 3: no blocking calls in UI code. Blocking is a compile error
//! everywhere except blocking functions and service code.

fn errors(src: &str) -> Vec<String> {
    match varde_cli::check(src) {
        Ok(_) => vec![],
        Err(e) => e.into_iter().map(|d| d.message).collect(),
    }
}

const TUNG: &str = "blocking fn tung() -> Int { 1 }\n";

fn blocks(name: &str) -> String {
    format!(
        "'{name}' may block, so it can only be called from a 'blocking fn' or from service code; use an async variant, or move the work into a 'tjeneste'"
    )
}

#[test]
fn ui_code_cannot_block() {
    let places = [
        (
            "a view",
            "app A {\n    vis { Tekst(\"\\(tung())\") }\n}\n",
            "tung",
        ),
        (
            "an event closure",
            "app A {\n    @tilstand var n = 0\n    vis { Knapp(\"x\") { n = tung() } }\n}\n",
            "tung",
        ),
        (
            "an app method",
            "app A {\n    fn f() -> Int { tung() }\n}\n",
            "tung",
        ),
        (
            "an async app method",
            "app A {\n    async fn f() -> Int { tung() }\n}\n",
            "tung",
        ),
        (
            "a component",
            "komponent K(n: Int) {\n    vis { Tekst(\"\\(tung())\") }\n}\n",
            "tung",
        ),
        ("a plain function", "fn f() -> Int { tung() }\n", "tung"),
        (
            "a function value",
            "fn f() -> Int {\n    let g = tung\n    g()\n}\n",
            "g",
        ),
        (
            "a closure",
            "fn f() -> Int {\n    let g = { tung() }\n    g()\n}\n",
            "g",
        ),
        (
            "a closure passed on",
            "fn bruk(f: () -> Int) -> Int { f() }\nfn f() -> Int { bruk { tung() } }\n",
            "tung",
        ),
        (
            "the library clock",
            "app A {\n    uses klokke: Clock\n    fn f() { klokke.sov(millisekunder: 1) }\n}\n",
            "sov",
        ),
        (
            "the library file",
            "async fn f(fil: File) throws -> String { try fil.lesAltNå() }\n",
            "lesAltNå",
        ),
    ];
    for (place, body, name) in places {
        let src = format!("{TUNG}{body}");
        let found = errors(&src);
        assert!(
            found.contains(&blocks(name)),
            "{place}: expected a blocking error, got {found:?}"
        );
    }
}

#[test]
fn a_blocking_value_cannot_pass_as_a_plain_one() {
    let src =
        format!("{TUNG}fn bruk(f: () -> Int) -> Int {{ f() }}\nfn g() -> Int {{ bruk(tung) }}\n");
    assert_eq!(
        errors(&src),
        ["expected '() -> Int', found 'blocking () -> Int'"]
    );
}

#[test]
fn blocking_is_fine_where_it_belongs() {
    let places = [
        "blocking fn f() -> Int { tung() }\n",
        "blocking fn f() -> Int {\n    let g = { tung() }\n    g()\n}\n",
        "tjeneste S {\n    melding m() -> Int { tung() }\n    fn hjelp() -> Int { tung() }\n}\n",
        "tjeneste S {\n    uses fil: File\n    melding m() throws -> String { try fil.lesAltNå() }\n}\n",
        "fn bruk(f: blocking () -> Int) -> Int { 0 }\nfn g() -> Int { bruk(tung) }\n",
    ];
    for body in places {
        let src = format!("{TUNG}{body}");
        assert_eq!(errors(&src), Vec::<String>::new(), "{body}");
    }
}

#[test]
fn service_code_does_not_leak_out() {
    let private = |name: &str| {
        format!(
            "'{name}' is private to the service 'T'; from outside, only its messages can be used"
        )
    };
    // A plain function of a service may block, so it must stay inside.
    let src = format!(
        "{TUNG}tjeneste T {{\n    fn h() {{ tung() }}\n    melding m() {{}}\n}}\napp A {{\n    uses t: T\n    vis {{ Knapp(\"x\") {{ t.h() }} }}\n}}\n"
    );
    assert_eq!(errors(&src), [private("h")]);
    // Nor can it be reached by extending the service.
    let src = format!(
        "{TUNG}tjeneste T {{\n    melding m() {{}}\n}}\nextend T {{\n    fn h() {{ tung() }}\n}}\n"
    );
    assert_eq!(errors(&src), ["cannot extend 'T'"]);
    // A blocking closure made in service code stays blocking.
    let src = format!(
        "{TUNG}tjeneste T {{\n    melding m() {{\n        let f = {{ tung() }}\n        let g: () -> Int = f\n    }}\n}}\n"
    );
    assert_eq!(
        errors(&src),
        ["expected '() -> Int', found 'blocking () -> Int'"]
    );
    // Messages are the way in, and they are async.
    let src = format!(
        "{TUNG}tjeneste T {{\n    melding m() -> Int {{ tung() }}\n}}\napp A {{\n    uses t: T\n    @tilstand var n = 0\n    vis {{ Knapp(\"x\") {{ n = (try? await t.m()) ?? 0 }} }}\n}}\n"
    );
    assert_eq!(errors(&src), Vec::<String>::new());
}
