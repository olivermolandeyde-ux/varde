// SPDX-License-Identifier: Apache-2.0
//! V8: hot reload swaps the view code and keeps the app's state.

use varde_host_mock::host::{App, Handle};

fn compile(src: &str) -> Vec<u8> {
    varde_cli::compile(src).unwrap_or_else(|errors| panic!("{errors:?}"))
}

fn teller(prefix: &str) -> String {
    format!(
        "app Teller {{\n    @tilstand var antall = 0\n    vis {{\n        Kolonne(avstand: .m) {{\n            Tekst(\"{prefix}\\(antall)\")\n            Knapp(\"Øk\") {{ antall += 1 }}\n        }}\n    }}\n}}\n"
    )
}

#[test]
fn changed_view_keeps_the_count() {
    let mut app = App::load(&compile(&teller("Trykk: ")), true, &[]).expect("loads");
    app.start().expect("starts");
    app.press("Øk").expect("press");
    app.press("Øk").expect("press");
    assert!(app.tree().contains("Tekst \"Trykk: 2\""), "{}", app.tree());
    // Same static data, new view code: the new text and the old count.
    app.reload(&compile(&teller("Trykk = "))).expect("reloads");
    assert_eq!(
        app.tree(),
        "Kolonne (avstand: m)\n  Tekst \"Trykk = 2\"\n  Knapp \"Øk\"\n"
    );
    app.press("Øk").expect("press after reload");
    assert!(app.tree().contains("Tekst \"Trykk = 3\""), "{}", app.tree());
}

#[test]
fn reload_refuses_a_module_with_another_layout() {
    let mut app = App::load(&compile(&teller("Trykk: ")), true, &[]).expect("loads");
    app.start().expect("starts");
    // A longer literal moves the heap, so the old state cannot be trusted.
    let error = app
        .reload(&compile(&teller("Trykk nå: ")))
        .expect_err("refuses");
    assert!(error.contains("static data"), "{error}");
    // The running app is untouched by a refused reload.
    app.press("Øk").expect("press");
    assert!(app.tree().contains("Tekst \"Trykk: 1\""), "{}", app.tree());
    // A `main` module is not an app and has no `render` export.
    let error = app
        .reload(&compile("fn main() { print(\"hei\") }\n"))
        .expect_err("refuses");
    assert!(error.contains("render"), "{error}");
}

#[test]
fn reload_refuses_while_an_operation_is_pending() {
    let src = "app Vente {\n    uses klokke: Clock\n    @tilstand var tekst = \"start\"\n    vis {\n        Kolonne {\n            Tekst(tekst)\n            Knapp(\"Vent\") { await vent() }\n        }\n    }\n    async fn vent() {\n        await klokke.vent(millisekunder: 100)\n        tekst = \"ferdig\"\n    }\n}\n";
    let wasm = compile(src);
    let mut app = App::load(&wasm, true, &[Handle::Clock]).expect("loads");
    app.start().expect("starts");
    app.press("Vent").expect("press");
    let error = app.reload(&wasm).expect_err("refuses");
    assert!(error.contains("pending"), "{error}");
    app.advance(100).expect("finishes the sleep");
    assert!(app.tree().contains("Tekst \"ferdig\""), "{}", app.tree());
}
