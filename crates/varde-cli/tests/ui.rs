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

#[test]
fn todo_app_with_components() {
    let mut a = app(&example("17_komponenter.varde"));
    let first = a.tree();
    assert!(
        first.contains("Tekstfelt \"\" hint \"Ny oppgave\""),
        "{first}"
    );
    assert!(
        first.contains("Tekst \"Ingenting her\" (stil: dempet, utfylling: l)"),
        "{first}"
    );
    assert!(first.contains("Tekst \"0 igjen\""), "{first}");
    a.type_text("Ny oppgave", "kjøp melk").unwrap();
    a.press("Legg til").unwrap();
    a.type_text("Ny oppgave", "vask bilen").unwrap();
    a.press("Legg til").unwrap();
    let t = a.tree();
    assert!(t.contains("Avkrysning (verdi: av)\n"), "{t}");
    assert!(
        t.contains("Tekst \"kjøp melk\"") && t.contains("Tekst \"vask bilen\""),
        "{t}"
    );
    assert!(
        t.contains("Tekst \"2 igjen\"") && !t.contains("Ingenting her"),
        "{t}"
    );
    a.toggle(0).unwrap();
    let t = a.tree();
    assert!(t.contains("Tekst \"kjøp melk\" (stil: dempet)"), "{t}");
    assert!(t.contains("Tekst \"1 igjen\""), "{t}");
}

#[test]
fn component_tree_is_stable() {
    let mut a = app(&example("17_komponenter.varde"));
    let field = |a: &App| a.nodes().iter().find(|n| n.kind == 5).map(|n| n.id);
    let button = |a: &App| a.nodes().iter().find(|n| n.kind == 4).map(|n| n.id);
    let (f0, b0) = (field(&a), button(&a));
    a.type_text("Ny oppgave", "a").unwrap();
    a.press("Legg til").unwrap();
    let row0: Vec<i32> = a
        .nodes()
        .iter()
        .filter(|n| n.kind == 6 || n.text == "a")
        .map(|n| n.id)
        .collect();
    a.type_text("Ny oppgave", "b").unwrap();
    a.press("Legg til").unwrap();
    // The form and the first row keep their ids when a row is added.
    assert_eq!((field(&a), button(&a)), (f0, b0));
    let still: Vec<i32> = a
        .nodes()
        .iter()
        .filter(|n| n.text == "a" || (n.kind == 6 && row0.contains(&n.id)))
        .map(|n| n.id)
        .collect();
    assert_eq!(still.len(), row0.len(), "{}", a.tree());
    // Every id is unique in the tree.
    let mut seen: Vec<i32> = a.nodes().iter().map(|n| n.id).collect();
    let n = seen.len();
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), n);
}

#[test]
fn redraws_do_not_leak() {
    let mut a = app(&example("01_teller.varde"));
    // The first press makes the task queue; after that nothing may grow.
    a.press("Øk").unwrap();
    let base = a.live().unwrap();
    for _ in 0..20 {
        a.press("Øk").unwrap();
    }
    // The count text is a new string each time, but the old picture is
    // freed: the number of live objects does not grow.
    assert_eq!(a.live().unwrap(), base);
}

#[test]
fn clock_and_dates() {
    use varde_host_mock::host::Handle;
    let src = "app Klokke {\n    uses klokke: Clock\n    uses logg: Log\n    vis {\n        Tekst(\"\\(klokke.nå().dato()) kl \\(klokke.nå().timer)\")\n    }\n    fn x() { logg.skriv(\"hei\") }\n}\n";
    let wasm = varde_cli::compile(src).unwrap_or_else(|e| panic!("{e:?}"));
    let mut a = App::load(&wasm, true, &[Handle::Clock, Handle::Log]).unwrap();
    // 2026-11-15 13:45:00 UTC
    a.set_time(1_794_750_300_000);
    a.start().unwrap();
    assert_eq!(a.tree(), "Tekst \"2026-11-15 kl 13\"\n");
    // The epoch, a leap day, and a time before 1970.
    for (ms, want) in [
        (0, "1970-01-01 kl 0"),
        (951_782_400_000 + 3_600_000 * 5, "2000-02-29 kl 5"),
        (-1, "1969-12-31 kl 23"),
    ] {
        a.set_time(ms);
        a.start().unwrap();
        assert_eq!(a.tree(), format!("Tekst \"{want}\"\n"));
    }
}

// ----- async -----

fn app_with(src: &str, uses: &[varde_host_mock::host::Handle]) -> App {
    let wasm = varde_cli::compile(src).unwrap_or_else(|e| panic!("{e:?}"));
    let mut app = App::load(&wasm, true, uses).expect("loads");
    app.start().expect("starts");
    app
}

#[test]
fn awaiting_a_sleep_suspends_and_resumes() {
    use varde_host_mock::host::Handle;
    let src = "app Vente {
    uses klokke: Clock
    @tilstand var tekst = \"start\"
    vis {
        Kolonne {
            Tekst(tekst)
            Knapp(\"Vent\") { await ventOgSett() }
        }
    }
    async fn ventOgSett() {
        tekst = \"venter\"
        await klokke.vent(millisekunder: 100)
        tekst = \"ferdig\"
    }
}
";
    let mut a = app_with(src, &[Handle::Clock]);
    assert!(a.tree().contains("Tekst \"start\""));
    a.press("Vent").unwrap();
    assert!(a.tree().contains("Tekst \"venter\""), "{}", a.tree());
    assert_eq!(a.pending_ops(), 1);
    a.advance(99).unwrap();
    assert!(a.tree().contains("Tekst \"venter\""), "{}", a.tree());
    a.advance(1).unwrap();
    assert!(a.tree().contains("Tekst \"ferdig\""), "{}", a.tree());
    assert_eq!(a.pending_ops(), 0);
}
