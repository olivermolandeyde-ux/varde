// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V5: the UI and service examples (13-17) run against the mock host.

use varde_host_mock::host::{App, Handle, Restart, World};

fn example(name: &str) -> String {
    std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples")
            .join(name),
    )
    .expect("example exists")
}

fn load(src: &str, unit: &str, uses: &[Handle]) -> App {
    let wasm = varde_cli::compile_unit(src, Some(unit)).unwrap_or_else(|e| panic!("{e:?}"));
    let mut a = App::load(&wasm, true, uses).expect("loads");
    a.start().expect("starts");
    a
}

fn line(a: &App) -> String {
    a.tree().lines().nth(1).unwrap().trim().to_string()
}

#[test]
fn notes_app_saves_and_loads() {
    let mut a = load(
        &example("13_capabilities.varde"),
        "Notater",
        &[Handle::Files, Handle::Clock],
    );
    assert_eq!(line(&a), "Tekst \"Klar\"");
    a.press("Last").unwrap();
    a.settle().unwrap();
    assert_eq!(line(&a), "Tekst \"Lastet 0 ord\"");
    a.type_text("", "en to tre fire").unwrap();
    a.press("Lagre").unwrap();
    a.settle().unwrap();
    assert!(line(&a).starts_with("Tekst \"Lagret kl."), "{}", a.tree());
    assert_eq!(
        std::fs::read_to_string(a.files_path().join("notater/idag.txt")).unwrap(),
        "en to tre fire"
    );
    a.press("Last").unwrap();
    a.settle().unwrap();
    assert_eq!(line(&a), "Tekst \"Lastet 4 ord\"");
}

#[test]
fn async_example_tasks_and_network() {
    let src = format!(
        "{}
app Test {{
    uses nett: Net
    uses klokke: Clock
    @tilstand var t = \"\"
    vis {{ Kolonne {{ Tekst(t)
        Knapp(\"Alle\") {{ await alle() }}
        Knapp(\"Frist\") {{ await frist() }} }} }}
    async fn alle() {{
        let r = await hentAlle(nett, [\"https://a.example/1\", \"https://a.example/2\", \"https://a.example/ukjent\"])
        t = \"\\(r.antall) svar: \\(r.joined(\"+\"))\"
    }}
    async fn frist() {{
        t = await medFrist(klokke, nett)
    }}
}}
",
        example("14_async.varde")
    );
    let mut a = load(&src, "Test", &[Handle::Net, Handle::Clock]);
    a.set_page("https://a.example/1", 200, "en");
    a.set_page("https://a.example/2", 200, "to");
    a.set_page("https://tindr.example/nytt", 200, "nytt");
    a.press("Alle").unwrap();
    a.settle().unwrap();
    assert_eq!(line(&a), "Tekst \"2 svar: en+to\"", "{}", a.tree());
    a.press("Frist").unwrap();
    a.settle().unwrap();
    assert_eq!(line(&a), "Tekst \"nytt\"", "{}", a.tree());
}

/// The example as written counts to a million (about 25 s in a debug build,
/// so only `just ci` runs it); a smaller limit runs on every test run.
fn primes(limit: &str, answer: &str) {
    let src = example("15_blokkering.varde").replace("1_000_000", limit);
    let world = World::new();
    let service = varde_cli::compile_unit(&src, Some("Regner")).unwrap();
    world
        .add_service("Regner", &service, &[], Restart::Never)
        .unwrap();
    let client = varde_cli::compile_unit(&src, Some("Primtall")).unwrap();
    let mut a = App::load_in(&world, &client, true, &[Handle::Gate("Regner".into())]).unwrap();
    a.start().unwrap();
    a.press("Regn ut").unwrap();
    a.settle().unwrap();
    assert_eq!(
        line(&a),
        format!("Tekst \"Primtall under en million: {answer}\""),
        "{}",
        a.tree()
    );
}

#[test]
fn blocking_example_counts_primes_in_a_service() {
    primes("30_000", "3245");
}

#[test]
#[ignore = "slow in a debug build; run by `just ci`"]
fn blocking_example_counts_a_million() {
    primes("1_000_000", "78498");
}

#[test]
fn service_example_is_used_from_an_app() {
    let src = format!(
        "{}
app Klient {{
    uses lager: Lager
    @tilstand var t = \"\"
    vis {{ Kolonne {{ Tekst(t)
        Knapp(\"Bruk\") {{ await kjør() }} }} }}
    async fn kjør() {{
        do {{ t = \"sum \\(try await bruk(lager))\" }} catch {{ t = \"feil \\(feil)\" }}
    }}
}}
",
        example("16_tjeneste.varde")
    );
    let world = World::new();
    let service = varde_cli::compile_unit(&src, Some("Lager")).unwrap();
    world
        .add_service("Lager", &service, &[Handle::Log], Restart::Never)
        .unwrap();
    let client = varde_cli::compile_unit(&src, Some("Klient")).unwrap();
    let mut a = App::load_in(&world, &client, true, &[Handle::Gate("Lager".into())]).unwrap();
    a.start().unwrap();
    a.press("Bruk").unwrap();
    a.settle().unwrap();
    assert_eq!(line(&a), "Tekst \"sum 72\"", "{}", a.tree());
    assert!(world.service_log("Lager").contains("la til 100 skruer"));
}
