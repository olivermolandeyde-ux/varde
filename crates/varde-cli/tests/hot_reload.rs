// SPDX-License-Identifier: LicenseRef-VTL-1.0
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

/// Reads an unsigned LEB128 at the start of `b`.
fn uleb(b: &[u8]) -> (u32, usize) {
    let (mut value, mut shift, mut at) = (0u32, 0u32, 0usize);
    loop {
        let byte = b[at];
        value |= u32::from(byte & 0x7f) << shift;
        at += 1;
        if byte & 0x80 == 0 {
            return (value, at);
        }
        shift += 7;
    }
}

/// The payload of the custom section `want`, without its name.
fn custom<'a>(wasm: &'a [u8], want: &str) -> &'a [u8] {
    let mut at = 8; // magic and version
    while at < wasm.len() {
        let id = wasm[at];
        let (len, n) = uleb(&wasm[at + 1..]);
        let start = at + 1 + n;
        let end = start + len as usize;
        if id == 0 {
            let (name_len, n) = uleb(&wasm[start..]);
            let name_start = start + n;
            let name_end = name_start + name_len as usize;
            if &wasm[name_start..name_end] == want.as_bytes() {
                return &wasm[name_end..end];
            }
        }
        at = end;
    }
    panic!("no custom section {want}");
}

fn closure_flags(wasm: &[u8]) -> Vec<u64> {
    let bytes = custom(wasm, varde_rt::CLOSURE_SECTION);
    assert_eq!(
        u32::from_le_bytes(bytes[0..4].try_into().expect("4 bytes")),
        varde_rt::CLOSURE_TABLE_VERSION
    );
    bytes[4..]
        .as_chunks::<24>()
        .0
        .iter()
        .map(|c| u64::from_le_bytes(c[16..24].try_into().expect("8 bytes")))
        .collect()
}

#[test]
fn an_app_without_closures_reloads() {
    let src = "app Enkel {\n    @tilstand var antall = 0\n    vis {\n        Kolonne {\n            Tekst(\"Hei\")\n            Knapp(\"Øk\") { antall += 1 }\n        }\n    }\n}\n";
    let mut app = App::load(&compile(src), true, &[]).expect("loads");
    app.start().expect("starts");
    app.press("Øk").expect("press");
    app.reload(&compile(src)).expect("reloads");
    assert!(app.tree().contains("Hei"), "{}", app.tree());
}

/// A named function kept in state: its thunk sits in the table, and the
/// thunk's body does not change when the function it calls does.
fn gange(factor: i32) -> String {
    format!(
        "fn gange(x: Int) -> Int {{ x * {factor} }}\n\napp Test {{\n    @tilstand var f: (Int) -> Int = gange\n    @tilstand var antall = 3\n    vis {{\n        Kolonne {{\n            Tekst(\"\\(f(antall))\")\n        }}\n    }}\n}}\n"
    )
}

#[test]
fn reload_refuses_a_changed_state_function_value() {
    let mut app = App::load(&compile(&gange(2)), true, &[]).expect("loads");
    app.start().expect("starts");
    assert!(app.tree().contains("Tekst \"6\""), "{}", app.tree());
    // The table slot holds a thunk that calls `gange`; changing the body
    // behind it must not be accepted while the app holds the value.
    let error = app.reload(&compile(&gange(3))).expect_err("refuses");
    assert!(error.contains("closure"), "{error}");
    assert!(app.tree().contains("Tekst \"6\""), "{}", app.tree());
}

/// A closure that appears in a `vis` block but is stored by a call. It is
/// not an event handler, because no `render` recreates it.
fn vis_escape(factor: i32) -> String {
    format!(
        "app Test {{\n    @tilstand var f = {{ (x: Int) -> Int in x * 2 }}\n    fn lagre(c: (Int) -> Int) -> String {{\n        f = c\n        \"satt\"\n    }}\n    vis {{\n        Kolonne {{\n            Tekst(lagre({{ (x: Int) -> Int in x * {factor} }}))\n        }}\n    }}\n}}\n"
    )
}

#[test]
fn a_closure_created_in_a_view_outside_a_handler_is_not_transient() {
    let wasm = compile(&vis_escape(5));
    // No event handler exists in this app, so no slot may be transient.
    assert!(
        closure_flags(&wasm).iter().all(|f| *f == 0),
        "{:?}",
        closure_flags(&wasm)
    );
    let mut app = App::load(&wasm, true, &[]).expect("loads");
    app.start().expect("starts");
    let error = app.reload(&compile(&vis_escape(6))).expect_err("refuses");
    assert!(error.contains("closure"), "{error}");
    assert!(app.tree().contains("satt"), "{}", app.tree());
}

#[test]
fn closure_metadata_is_deterministic() {
    let a = compile(&med_lukning("F: ", ""));
    let b = compile(&med_lukning("F: ", ""));
    assert_eq!(
        custom(&a, varde_rt::CLOSURE_SECTION),
        custom(&b, varde_rt::CLOSURE_SECTION)
    );
    // Whitespace and comments do not reach the IR, so they cannot reach
    // the fingerprint either.
    let spaced = med_lukning("F: ", "").replace("\n", "\n\n    ");
    let c = compile(&spaced);
    assert_eq!(
        custom(&a, varde_rt::CLOSURE_SECTION),
        custom(&c, varde_rt::CLOSURE_SECTION)
    );
}

#[test]
fn reload_refuses_an_unknown_metadata_version() {
    let good = compile(&med_lukning("F: ", ""));
    let mut app = App::load(&good, true, &[]).expect("loads");
    app.start().expect("starts");
    // Rewrite the version in place, as a module from another compiler
    // could have it.
    let mut bad = good.clone();
    let mut at = 8;
    while at < bad.len() {
        let id = bad[at];
        let (len, n) = uleb(&bad[at + 1..]);
        let start = at + 1 + n;
        let end = start + len as usize;
        if id == 0 {
            let (name_len, n) = uleb(&bad[start..]);
            let name_end = start + n + name_len as usize;
            if &bad[start + n..name_end] == varde_rt::CLOSURE_SECTION.as_bytes() {
                bad[name_end] = 99;
                break;
            }
        }
        at = end;
    }
    let error = app.reload(&bad).expect_err("refuses");
    assert!(error.contains("version"), "{error}");
}

#[test]
fn an_old_callback_does_not_come_back_after_256_renders() {
    let mut app = App::load(&compile(&teller("Trykk: ")), true, &[]).expect("loads");
    app.start().expect("starts");
    let (old, old_picture) = app
        .nodes()
        .iter()
        .find(|n| n.kind == 4)
        .map(|n| (n.on[0].1, n.generation))
        .expect("a button");
    // The V8.4 counter was 8 bits: after 256 renders it repeated, and the
    // old number became valid again. The 32-bit picture must not.
    for _ in 0..256 {
        app.press("Øk").expect("press");
    }
    assert!(app.tree().contains("Trykk: 256"), "{}", app.tree());
    app.event_raw_in(old_picture, old, 0, 0)
        .expect("is ignored");
    assert!(app.tree().contains("Trykk: 256"), "{}", app.tree());
    app.press("Øk").expect("press");
    assert!(app.tree().contains("Trykk: 257"), "{}", app.tree());
}

#[test]
fn a_stale_callback_does_not_run_after_a_reload() {
    let mut app = App::load(&compile(&teller("Trykk: ")), true, &[]).expect("loads");
    app.start().expect("starts");
    let (old, old_picture) = app
        .nodes()
        .iter()
        .find(|n| n.kind == 4)
        .map(|n| (n.on[0].1, n.generation))
        .expect("a button");
    app.reload(&compile(&teller("Trykk: "))).expect("reloads");
    // The host still has the number from the picture before the reload.
    // It must not reach a handler in the new module.
    app.event_raw_in(old_picture, old, 0, 0)
        .expect("is ignored");
    assert!(app.tree().contains("Trykk: 0"), "{}", app.tree());
    app.press("Øk").expect("press");
    assert!(app.tree().contains("Trykk: 1"), "{}", app.tree());
}

#[test]
fn a_stale_callback_does_not_run_after_a_redraw() {
    let mut app = App::load(&compile(&teller("Trykk: ")), true, &[]).expect("loads");
    app.start().expect("starts");
    let (old, old_picture) = app
        .nodes()
        .iter()
        .find(|n| n.kind == 4)
        .map(|n| (n.on[0].1, n.generation))
        .expect("a button");
    app.press("Øk").expect("press");
    assert!(app.tree().contains("Trykk: 1"), "{}", app.tree());
    // An event queued before the redraw must not fire the new picture's
    // handler, even when the index still exists.
    app.event_raw_in(old_picture, old, 0, 0)
        .expect("is ignored");
    assert!(app.tree().contains("Trykk: 1"), "{}", app.tree());
}

/// A closure in state that calls a function value in state: the call is
/// indirect, and the target's body changes while the closure's does not.
fn indirekte(factor: i32) -> String {
    format!(
        "fn gange(x: Int) -> Int {{ x * {factor} }}\n\nfn lag() -> (Int) -> Int {{\n    let h: (Int) -> Int = gange\n    return {{ (x: Int) -> Int in h(x) + 0 }}\n}}\n\napp Test {{\n    @tilstand var f = lag()\n    @tilstand var antall = 3\n    vis {{\n        Kolonne {{\n            Tekst(\"\\(f(antall))\")\n        }}\n    }}\n}}\n"
    )
}

#[test]
fn reload_refuses_a_function_reached_through_an_indirect_call() {
    let mut app = App::load(&compile(&indirekte(2)), true, &[]).expect("loads");
    app.start().expect("starts");
    assert!(app.tree().contains("Tekst \"6\""), "{}", app.tree());
    let error = app.reload(&compile(&indirekte(3))).expect_err("refuses");
    assert!(error.contains("closure"), "{error}");
    assert!(app.tree().contains("Tekst \"6\""), "{}", app.tree());
}

/// Two function values whose slots keep their positions but trade targets.
fn to_verdier(swapped: bool) -> String {
    let (first, second) = if swapped {
        ("pluss", "gange")
    } else {
        ("gange", "pluss")
    };
    format!(
        "fn gange(x: Int) -> Int {{ x * 2 }}\nfn pluss(x: Int) -> Int {{ x + 100 }}\n\napp Test {{\n    @tilstand var f: (Int) -> Int = {first}\n    @tilstand var g: (Int) -> Int = {second}\n    @tilstand var antall = 3\n    vis {{\n        Kolonne {{\n            Tekst(\"\\(f(antall))\")\n        }}\n    }}\n}}\n"
    )
}

#[test]
fn reload_refuses_swapped_function_values() {
    let mut app = App::load(&compile(&to_verdier(false)), true, &[]).expect("loads");
    app.start().expect("starts");
    assert!(app.tree().contains("Tekst \"6\""), "{}", app.tree());
    let error = app
        .reload(&compile(&to_verdier(true)))
        .expect_err("refuses");
    assert!(error.contains("closure"), "{error}");
}

#[test]
fn reload_after_a_pending_operation_finishes() {
    let src = "app Vente {\n    uses klokke: Clock\n    @tilstand var tekst = \"start\"\n    vis {\n        Kolonne {\n            Tekst(tekst)\n            Knapp(\"Vent\") { await vent() }\n        }\n    }\n    async fn vent() {\n        await klokke.vent(millisekunder: 100)\n        tekst = \"ferdig\"\n    }\n}\n";
    let wasm = compile(src);
    let mut app = App::load(&wasm, true, &[Handle::Clock]).expect("loads");
    app.start().expect("starts");
    app.press("Vent").expect("press");
    assert!(app.reload(&wasm).is_err(), "a pending operation blocks");
    app.advance(100).expect("finishes the sleep");
    // With no operation outstanding, the same code may be swapped in.
    app.reload(&wasm).expect("reloads");
    assert!(app.tree().contains("Tekst \"ferdig\""), "{}", app.tree());
}

/// The same app, except that `f` divides by the state when it is zero.
/// `start` draws `0` fine; `render` after a reload traps.
fn trap_app(divide: bool) -> String {
    let body = if divide { "1 / x" } else { "0" };
    format!(
        "app Test {{\n    @tilstand var z = 0\n    vis {{\n        Kolonne {{\n            Tekst(\"\\(f(z))\")\n            Knapp(\"Øk\") {{ z += 1 }}\n        }}\n    }}\n}}\n\nfn f(x: Int) -> Int {{\n    if x > 0 {{ x }} else {{ {body} }}\n}}\n"
    )
}

#[test]
fn a_render_that_traps_leaves_the_old_app_untouched() {
    let mut app = App::load(&compile(&trap_app(false)), true, &[]).expect("loads");
    app.start().expect("starts");
    assert!(app.tree().contains("Tekst \"0\""), "{}", app.tree());
    let live = app.live();
    let error = app.reload(&compile(&trap_app(true))).expect_err("refuses");
    assert!(error.contains("trap"), "{error}");
    // Nothing was committed: the old tree, state and callbacks are live.
    assert!(app.tree().contains("Tekst \"0\""), "{}", app.tree());
    assert_eq!(app.live(), live);
    app.press("Øk").expect("press after a failed reload");
    assert!(app.tree().contains("Tekst \"1\""), "{}", app.tree());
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
