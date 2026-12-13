// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V10.6.7: modules made by the Varde backend run the same scenarios the
//! Rust modules run (`ui.rs`, `services.rs`, `host_examples.rs`): the same
//! checks, with the module bytes taken from the Varde compiler.
//!
//! The Varde compiler runs inside the Varde driver (as in `units_varde.rs`);
//! `run_parts_with` asserts that each module is byte for byte what Rust
//! makes, so the scenarios here are also a check that "equal bytes" really
//! means "same behaviour" for the parts of the language V10.6 added.

#[allow(dead_code)] // the tests use a subset of the driver helpers.
#[path = "support/backend_driver.rs"]
mod backend_driver;
#[allow(dead_code)] // the tests use a subset of the corpus helpers.
#[path = "support/corpus.rs"]
mod corpus;
#[path = "support/lex_dump.rs"]
mod lex_dump;
#[path = "support/varde_driver.rs"]
mod varde_driver;

use backend_driver::{module_bytes, run_parts_with};
use varde_host_mock::host::{App, Handle, Restart, World};

fn read(path: &str) -> String {
    std::fs::read_to_string(corpus::root().join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// The module the Varde compiler makes for `unit` of the file `path`.
fn varde_modules(tag: &str, wanted: &[(&str, &str)]) -> Vec<Vec<u8>> {
    let cases: Vec<(String, String)> = wanted
        .iter()
        .map(|(path, unit)| (format!("{path}#{unit}"), read(path)))
        .collect();
    let (printed, pending) = run_parts_with(tag, cases, false, false);
    assert!(pending.is_empty(), "{pending:?}");
    printed
        .iter()
        .map(|(name, text)| {
            let bytes = module_bytes(text);
            assert!(!bytes.is_empty(), "{name}: no module: {text}");
            bytes
        })
        .collect()
}

fn app_of(wasm: &[u8], uses: &[Handle]) -> App {
    let mut app = App::load(wasm, true, uses).expect("loads");
    app.start().expect("starts");
    app
}

fn shown(a: &App) -> String {
    a.tree().lines().nth(1).unwrap().trim().to_string()
}

#[test]
#[ignore = "slow: run by `just backend-slow`"]
fn varde_modules_run_the_app_scenarios() {
    let modules = varde_modules(
        "scn_ui",
        &[
            ("examples/01_teller.varde", "Teller"),
            ("tests/units/ui_02.varde", "Vente"),
            ("tests/units/ui_03.varde", "Lopp"),
            ("tests/units/ui_04.varde", "Feil"),
            ("tests/units/ui_05.varde", "Filer"),
            ("tests/units/ui_06.varde", "Race"),
        ],
    );

    // ui.rs: teller_shows_count_after_press
    let mut a = app_of(&modules[0], &[]);
    assert_eq!(
        a.tree(),
        "Kolonne (avstand: m)\n  Tekst \"Trykk: 0\"\n  Knapp \"Øk\"\n"
    );
    a.press("Øk").unwrap();
    assert!(a.tree().contains("Tekst \"Trykk: 1\""), "{}", a.tree());
    a.press("Øk").unwrap();
    a.press("Øk").unwrap();
    assert!(a.tree().contains("Tekst \"Trykk: 3\""), "{}", a.tree());

    // ui.rs: awaiting_a_sleep_suspends_and_resumes
    let mut a = app_of(&modules[1], &[Handle::Clock]);
    assert!(a.tree().contains("Tekst \"start\""));
    a.press("Vent").unwrap();
    assert!(a.tree().contains("Tekst \"venter\""), "{}", a.tree());
    assert_eq!(a.pending_ops(), 1);
    a.advance(99).unwrap();
    assert!(a.tree().contains("Tekst \"venter\""), "{}", a.tree());
    a.advance(1).unwrap();
    assert!(a.tree().contains("Tekst \"ferdig\""), "{}", a.tree());
    assert_eq!(a.pending_ops(), 0);

    // ui.rs: awaits_inside_loops_and_branches
    let mut a = app_of(&modules[2], &[Handle::Clock]);
    a.press("Gå").unwrap();
    assert_eq!(shown(&a), "Tekst \"a0\"");
    a.advance(10).unwrap();
    assert_eq!(shown(&a), "Tekst \"a0 b0 a1\"");
    a.advance(20).unwrap();
    assert_eq!(shown(&a), "Tekst \"a0 b0 a1 b1 a2 b2\"");
    a.advance(5).unwrap();
    assert_eq!(shown(&a), "Tekst \"a0 b0 a1 b1 a2 b2 w1\"");
    a.advance(5).unwrap();
    a.advance(1).unwrap();
    assert_eq!(shown(&a), "Tekst \"a0 b0 a1 b1 a2 b2 w1 w2 ja slutt\"");
    assert_eq!(a.pending_ops(), 0);

    // ui.rs: awaits_in_do_catch_and_match_and_errors_cross_tasks
    let mut a = app_of(&modules[3], &[Handle::Clock]);
    a.press("Gå").unwrap();
    assert_eq!(shown(&a), "Tekst \"\"");
    a.advance(1).unwrap();
    assert_eq!(shown(&a), "Tekst \"a1 \"");
    a.advance(1).unwrap();
    a.advance(1).unwrap();
    assert_eq!(shown(&a), "Tekst \"a1 sent \"");
    a.advance(1).unwrap();
    assert_eq!(shown(&a), "Tekst \"a1 sent ikke null\"");
    assert_eq!(a.pending_ops(), 0);

    // ui.rs: files_and_network_through_the_host
    let mut a = app_of(&modules[4], &[Handle::Files, Handle::Net]);
    a.set_page("https://tindr.example/nytt", 200, &"hallo ".repeat(1000));
    a.press("Skriv").unwrap();
    assert_eq!(a.pending_ops(), 1);
    a.settle().unwrap();
    assert_eq!(shown(&a), "Tekst \"skrevet\"", "{}", a.tree());
    assert_eq!(
        std::fs::read_to_string(a.files_path().join("notater/a.txt")).unwrap(),
        "hei fra varde"
    );
    a.press("Les").unwrap();
    a.settle().unwrap();
    assert_eq!(shown(&a), "Tekst \"hei fra varde\"");
    a.press("Mangler").unwrap();
    a.settle().unwrap();
    assert_eq!(shown(&a), "Tekst \"feil finnesIkke\"");
    a.press("Hent").unwrap();
    a.settle().unwrap();
    let t = shown(&a);
    assert!(
        t.starts_with("Tekst \"200: hallo hallo") && t.len() > 6000,
        "{}",
        &t[..40]
    );
    a.press("Hent mangler").unwrap();
    a.settle().unwrap();
    assert_eq!(shown(&a), "Tekst \"feil ioFeil\"");
    assert_eq!(a.pending_ops(), 0);

    // ui.rs: spawn_and_first_pick_the_earlier_task
    let mut a = app_of(&modules[5], &[Handle::Clock]);
    a.press("Løp").unwrap();
    assert!(a.tree().contains("Tekst \"start\""), "{}", a.tree());
    a.advance(19).unwrap();
    assert!(a.tree().contains("Tekst \"start\""), "{}", a.tree());
    a.advance(1).unwrap();
    assert!(a.tree().contains("Tekst \"b 2\""), "{}", a.tree());
}

#[test]
#[ignore = "slow: run by `just backend-slow`"]
fn varde_modules_run_the_service_scenarios() {
    let modules = varde_modules(
        "scn_svc",
        &[
            ("tests/units/services_01.varde", "Lager"),
            ("tests/units/services_01.varde", "Butikk"),
        ],
    );
    let setup = |restart: Restart| -> (World, App) {
        let world = World::new();
        world
            .add_service("Lager", &modules[0], &[], restart)
            .expect("service starts");
        let mut app = App::load_in(&world, &modules[1], true, &[Handle::Gate("Lager".into())])
            .expect("loads");
        app.start().expect("starts");
        (world, app)
    };
    // services.rs: message_roundtrip
    let (_w, mut a) = setup(Restart::Always {
        max: 5,
        per_ms: 60_000,
    });
    a.press("Fyll").unwrap();
    a.settle().unwrap();
    assert_eq!(shown(&a), "Tekst \"igjen 70\"", "{}", a.tree());
    a.press("Status").unwrap();
    a.settle().unwrap();
    assert_eq!(shown(&a), "Tekst \"1 typer, 1 uttak\"");
    a.press("Ta for mye").unwrap();
    a.settle().unwrap();
    assert_eq!(shown(&a), "Tekst \"ville ha 1000, finnes 70\"");
    a.press("Ukjent").unwrap();
    a.settle().unwrap();
    assert_eq!(shown(&a), "Tekst \"ukjent mutre\"");

    // services.rs: crash_restarts
    let (w, mut a) = setup(Restart::Always {
        max: 5,
        per_ms: 60_000,
    });
    a.press("Fyll").unwrap();
    a.settle().unwrap();
    a.press("Krasj").unwrap();
    a.settle().unwrap();
    assert_eq!(shown(&a), "Tekst \"krasjet\"");
    assert_eq!(w.crashes("Lager"), 1);
    assert!(!w.is_dead("Lager"));
    a.press("Status").unwrap();
    a.settle().unwrap();
    assert_eq!(shown(&a), "Tekst \"0 typer, 0 uttak\"");
}
