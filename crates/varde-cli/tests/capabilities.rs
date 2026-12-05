// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Goal 1: capabilities are types. Code without a handle cannot reach
//! files, the network, the camera, the microphone or the clock.

use varde_types::env::{Decl, Kind};
use varde_types::ty::{Ty, TyId};

fn errors(src: &str) -> Vec<String> {
    match varde_cli::check(src) {
        Ok(_) => vec![],
        Err(e) => e.into_iter().map(|d| d.message).collect(),
    }
}

const NOT_CREATED: &str = "is a capability handle and cannot be created or reached from a type name; ask for it with 'uses' or take it as a parameter";

#[test]
fn file_without_handle_is_an_error() {
    // Every way a program might try to read a file without being given a
    // Dir or Files handle.
    let attempts = [
        "async fn f() throws -> String {\n    let fil = try await åpne(\"a.txt\")\n    try await fil.lesAlt()\n}\n",
        "async fn f() throws -> String {\n    let d = Dir()\n    try await (try await d.åpne(\"a.txt\")).lesAlt()\n}\n",
        "async fn f() throws -> String {\n    let fil = try await Dir.åpne(\"a.txt\")\n    try await fil.lesAlt()\n}\n",
        "fn f() -> Dir {\n    Files().mappe(\"x\")\n}\n",
        "async fn f() throws -> String {\n    let fil = File()\n    try await fil.lesAlt()\n}\n",
        "fn f() -> Dir {\n    let d = 7 as Dir\n    d\n}\n",
        "fn f() -> Dir {\n    let d: Dir = \"/home\"\n    d\n}\n",
    ];
    for src in attempts {
        assert!(
            !errors(src).is_empty(),
            "this reached a file without a handle:\n{src}"
        );
    }
    // The same work with a handle passed in is fine.
    let allowed = "async fn f(d: Dir) throws -> String {\n    let fil = try await d.åpne(\"a.txt\")\n    try await fil.lesAlt()\n}\n";
    assert_eq!(errors(allowed), Vec::<String>::new());
}

#[test]
fn handles_cannot_be_constructed() {
    for handle in [
        "Files",
        "Dir",
        "File",
        "Net",
        "Response",
        "Clock",
        "Camera",
        "Microphone",
        "Log",
        "Gate",
        "Ui",
    ] {
        let src = format!("fn f() {{\n    let h = {handle}()\n}}\n");
        assert_eq!(
            errors(&src),
            [format!("'{handle}' {NOT_CREATED}")],
            "{handle}"
        );
    }
}

/// A handle type, or a type that contains one.
fn mentions_handle(env: &varde_types::env::Env, ty: TyId) -> bool {
    match env.types.get(ty) {
        Ty::Named(d, args) => {
            env.ty_info(*d).is_some_and(|t| t.kind == Kind::Handle)
                || args.iter().any(|a| mentions_handle(env, *a))
        }
        Ty::Optional(t) | Ty::Array(t) => mentions_handle(env, *t),
        Ty::Tuple(items) => items.iter().any(|t| mentions_handle(env, *t)),
        Ty::Fn(f) => {
            f.params.iter().any(|t| mentions_handle(env, *t)) || mentions_handle(env, f.ret)
        }
        _ => false,
    }
}

#[test]
fn no_library_function_hands_out_a_handle_from_nothing() {
    // The structural proof: a function that returns a handle must already
    // have one, either as a parameter or because it is a method on a handle.
    let file = varde_syntax::parse("").unwrap();
    let checked = varde_types::check_program(&file);
    let env = &checked.env;
    let mut offenders = Vec::new();
    for decl in &env.decls {
        let Decl::Fn(f) = decl else { continue };
        if !mentions_handle(env, f.ret) {
            continue;
        }
        let on_handle = !f.is_static
            && f.owner
                .is_some_and(|o| env.ty_info(o).is_some_and(|t| t.kind == Kind::Handle));
        let takes_handle = f.params.iter().any(|p| mentions_handle(env, p.ty));
        if !on_handle && !takes_handle {
            offenders.push(f.name.clone());
        }
    }
    assert!(
        offenders.is_empty(),
        "these hand out a handle from nothing: {offenders:?}"
    );
    // And the handle types really have no constructor or static members.
    for decl in &env.decls {
        if let Decl::Type(t) = decl
            && t.kind == Kind::Handle
        {
            assert!(t.fields.is_empty(), "{} has fields", t.name);
            for m in t.members.values() {
                if let Decl::Fn(f) = env.decl(*m) {
                    assert!(!f.is_static, "{}.{} is static", t.name, f.name);
                }
            }
        }
    }
}

#[test]
fn every_contract_handle_has_a_type() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../api");
    let file = varde_syntax::parse("").unwrap();
    let checked = varde_types::check_program(&file);
    let mut handles = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let src = std::fs::read_to_string(entry.unwrap().path()).unwrap();
        handles.extend(varde_syntax::vapi::parse_vapi(&src).unwrap().handles);
    }
    assert!(handles.len() >= 13, "{handles:?}");
    for h in handles {
        let id = checked
            .env
            .globals
            .get(&h)
            .copied()
            .unwrap_or_else(|| panic!("no type for handle {h}"));
        let info = checked
            .env
            .ty_info(id)
            .unwrap_or_else(|| panic!("{h} is not a type"));
        assert_eq!(info.kind, Kind::Handle, "{h} is not marked @handle");
    }
}

#[test]
fn uses_hands_the_app_its_handles() {
    let src = "app A {\n    uses filer: Files\n    uses nett: Net\n    @tilstand var t = \"\"\n    vis { Tekst(t) }\n    async fn hent() {\n        let d = filer.mappe(\"x\")\n        t = (try? await (try await nett.hent(\"https://a\")).tekst()) ?? \"\"\n        let _ = d\n    }\n}\n";
    assert_eq!(errors(src), Vec::<String>::new());
}

#[test]
fn user_code_cannot_declare_library_attributes() {
    // `@builtin` would let a body-less function return a handle from nothing.
    for (src, attr) in [
        ("@builtin fn ond() -> Clock {}\n", "builtin"),
        (
            "struct S {\n    @builtin static fn mk() -> Dir {}\n}\n",
            "builtin",
        ),
        ("@handle class Egen {}\n", "handle"),
        (
            "struct S {\n    @property fn n() -> Int { 1 }\n}\n",
            "property",
        ),
        ("@alias(\"g\") fn f() {}\n", "alias"),
    ] {
        let found = errors(src);
        assert!(
            found.contains(&format!("'@{attr}' is only for the standard library")),
            "{src}: {found:?}"
        );
    }
    // And the forged handle does not type-check as a usable function.
    let found =
        errors("@builtin fn ond() -> Clock {}\nfn f() -> Int { ond().nå().millisekunder }\n");
    assert!(
        found.iter().any(|m| m.contains("must return a value")),
        "{found:?}"
    );
}

#[test]
fn comptime_cannot_touch_handles() {
    assert_eq!(
        errors("fn h(c: Clock) -> Int { 1 }\nfn g(c: Clock) -> Int { comptime h(c) }\n"),
        ["'comptime' code cannot use capability handles"]
    );
    let indirect = "fn h(c: Clock) -> Int { 1 }\nfn k() -> Int { 2 }\nconst A = k()\nfn ok() -> Int { comptime k() }\n";
    assert_eq!(errors(indirect), Vec::<String>::new());
}

/// The host checks every handle number a module passes: a wrong number or
/// a handle of another kind stops the module (a trap), never the host.
#[test]
fn host_rejects_bad_handles() {
    use varde_host_mock::host::{App, Handle};
    let src = "app A {
    uses klokke: Clock
    @tilstand var t = \"\"
    vis { Kolonne { Tekst(t)
        Knapp(\"Tid\") { t = \"\\(klokke.nå().timer)\" } } }
}
";
    let wasm = varde_cli::compile(src).unwrap();
    // The right handle works.
    let mut ok = App::load(&wasm, true, &[Handle::Clock]).unwrap();
    ok.start().unwrap();
    ok.press("Tid").unwrap();
    // Slot 3 holds a folder handle where the module expects a clock.
    let mut wrong = App::load(&wasm, true, &[Handle::Files]).unwrap();
    wrong.start().unwrap();
    let e = wrong.press("Tid").unwrap_err();
    assert!(
        e.starts_with("trap:") && e.contains("is a Files, not a Clock"),
        "{e}"
    );
    // Slot 3 holds nothing at all.
    let mut none = App::load(&wasm, true, &[]).unwrap();
    none.start().unwrap();
    let e = none.press("Tid").unwrap_err();
    assert!(
        e.starts_with("trap:") && e.contains("does not exist"),
        "{e}"
    );
}
