// SPDX-License-Identifier: Apache-2.0
//! V5: apps draw a UI tree on the mock host and react to events.

use varde_host_mock::host::App;

fn app(src: &str) -> App {
    let wasm = varde_cli::compile(src).unwrap_or_else(|e| panic!("{e:?}"));
    let mut app = App::load(&wasm, true, &[]).expect("loads");
    app.start().expect("starts");
    app
}

fn example(name: &str) -> String {
    std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples")
            .join(name),
    )
    .expect("example exists")
}

#[test]
fn teller_shows_count_after_press() {
    let mut a = app(&example("01_teller.varde"));
    assert_eq!(
        a.tree(),
        "Kolonne (avstand: m)\n  Tekst \"Trykk: 0\"\n  Knapp \"Øk\"\n"
    );
    a.press("Øk").unwrap();
    assert!(a.tree().contains("Tekst \"Trykk: 1\""), "{}", a.tree());
    a.press("Øk").unwrap();
    a.press("Øk").unwrap();
    assert!(a.tree().contains("Tekst \"Trykk: 3\""), "{}", a.tree());
}
