// SPDX-License-Identifier: Apache-2.0
//! V8: hot reload swaps the view code and keeps the app's state.

use varde_host_mock::host::{App, Handle};

fn compile(src: &str) -> Vec<u8> {
    varde_cli::compile(src).unwrap_or_else(|errors| panic!("{errors:?}"))
}

fn teller(prefix: &str) -> String {
    teller_med(prefix, 1)
}

fn teller_med(prefix: &str, step: i32) -> String {
    format!(
        "app Teller {{\n    @tilstand var antall = 0\n    vis {{\n        Kolonne(avstand: .m) {{\n            Tekst(\"{prefix}\\(antall)\")\n            Knapp(\"Øk\") {{ antall += {step} }}\n        }}\n    }}\n}}\n"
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

/// An app that keeps a closure in its state and calls it from the view.
/// `prefix` must keep its byte length between edits, so the static data
/// (and therefore the heap) lines up.
fn med_lukning(prefix: &str, extra: &str) -> String {
    med_lukning_med(prefix, extra, 2)
}

fn med_lukning_med(prefix: &str, extra: &str, factor: i32) -> String {
    format!(
        "app Test {{\n    @tilstand var f = {{ (x: Int) -> Int in x * {factor} }}\n    @tilstand var antall = 3\n    vis {{\n        Kolonne {{\n            Tekst(\"{prefix}\\(f(antall))\")\n            Knapp(\"Øk\") {{ antall += 1 }}\n            {extra}\n        }}\n    }}\n}}\n"
    )
}

/// Two state closures with the same signature and layout. `swapped`
/// exchanges their bodies, so slot 0 keeps its position but not its code.
fn to_lukninger(swapped: bool) -> String {
    let (first, second) = if swapped {
        (
            "{ (x: Int) -> Int in x + 100 }",
            "{ (x: Int) -> Int in x * 2 }",
        )
    } else {
        (
            "{ (x: Int) -> Int in x * 2 }",
            "{ (x: Int) -> Int in x + 100 }",
        )
    };
    format!(
        "app Test {{\n    @tilstand var f = {first}\n    @tilstand var g = {second}\n    @tilstand var antall = 3\n    vis {{\n        Kolonne {{\n            Tekst(\"\\(f(antall))\")\n        }}\n    }}\n}}\n"
    )
}

#[test]
fn a_closure_in_state_survives_a_view_edit() {
    let mut app = App::load(&compile(&med_lukning("F: ", "")), true, &[]).expect("loads");
    app.start().expect("starts");
    assert!(app.tree().contains("Tekst \"F: 6\""), "{}", app.tree());
    app.press("Øk").expect("press");
    // The closure lives in the heap, not in the view: reload must keep it,
    // and its table index must still name the same function.
    app.reload(&compile(&med_lukning("G: ", "")))
        .expect("reloads");
    assert!(app.tree().contains("Tekst \"G: 8\""), "{}", app.tree());
    app.press("Øk").expect("press after reload");
    assert!(app.tree().contains("Tekst \"G: 10\""), "{}", app.tree());
}

#[test]
fn reload_refuses_a_changed_closure_table() {
    let mut app = App::load(&compile(&med_lukning("F: ", "")), true, &[]).expect("loads");
    app.start().expect("starts");
    // A second button reuses the same label, so the static data is the same
    // size, but its event closure adds a function and a table slot.
    let extra = "Knapp(\"Øk\") { antall += 2 }";
    let error = app
        .reload(&compile(&med_lukning("F: ", extra)))
        .expect_err("refuses");
    assert!(error.contains("closure table"), "{error}");
    // A refused reload leaves the app exactly as it was.
    app.press("Øk").expect("press");
    assert!(app.tree().contains("Tekst \"F: 8\""), "{}", app.tree());
}

#[test]
fn reload_refuses_a_changed_state_closure_body() {
    let mut app = App::load(&compile(&med_lukning("F: ", "")), true, &[]).expect("loads");
    app.start().expect("starts");
    // Same table shape and static data, but the code behind the slot would
    // change under a closure the app still holds.
    let error = app
        .reload(&compile(&med_lukning_med("F: ", "", 3)))
        .expect_err("refuses");
    assert!(error.contains("closure"), "{error}");
    assert!(app.tree().contains("F: 6"), "{}", app.tree());
    app.press("Øk").expect("press");
    assert!(app.tree().contains("F: 8"), "{}", app.tree());
}

#[test]
fn reload_refuses_swapped_state_closures() {
    let mut app = App::load(&compile(&to_lukninger(false)), true, &[]).expect("loads");
    app.start().expect("starts");
    assert!(app.tree().contains("6"), "{}", app.tree());
    // The two closures keep their count and layout but trade places, which
    // the position check alone cannot see.
    let error = app
        .reload(&compile(&to_lukninger(true)))
        .expect_err("refuses");
    assert!(error.contains("closure"), "{error}");
    assert!(app.tree().contains("6"), "{}", app.tree());
}

#[test]
fn reload_refuses_a_removed_function() {
    // The second button owns an event closure. Removing it shrinks the
    // table, so the slots after it would move.
    let extra = "Knapp(\"Øk\") { antall += 2 }";
    let mut app = App::load(&compile(&med_lukning("F: ", extra)), true, &[]).expect("loads");
    app.start().expect("starts");
    let error = app
        .reload(&compile(&med_lukning("F: ", "")))
        .expect_err("refuses");
    assert!(error.contains("closure table"), "{error}");
}

#[test]
fn reload_allows_a_changed_view_handler() {
    let mut app = App::load(&compile(&teller_med("Trykk: ", 1)), true, &[]).expect("loads");
    app.start().expect("starts");
    app.press("Øk").expect("press");
    // A handler lives only in the callback table and is recreated by
    // `render`, so its code may change.
    app.reload(&compile(&teller_med("Trykk: ", 2)))
        .expect("reloads");
    app.press("Øk").expect("press after reload");
    assert!(app.tree().contains("Trykk: 3"), "{}", app.tree());
}

#[test]
fn a_closure_keeps_working_across_many_reloads() {
    let wasm = compile(&med_lukning("F: ", ""));
    let mut app = App::load(&wasm, true, &[]).expect("loads");
    app.start().expect("starts");
    for _ in 0..5 {
        app.reload(&wasm).expect("reloads");
        app.press("Øk").expect("press");
    }
    // The state grew by one per press and the closure still doubles it.
    assert!(app.tree().contains("F: 16"), "{}", app.tree());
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
