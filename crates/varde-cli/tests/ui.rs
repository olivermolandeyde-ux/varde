// SPDX-License-Identifier: LicenseRef-VTL-1.0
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

#[test]
fn awaits_inside_loops_and_branches() {
    use varde_host_mock::host::Handle;
    let src = "app Lopp {
    uses klokke: Clock
    @tilstand var logg: [String] = []
    vis {
        Kolonne {
            Tekst(\"\\(logg.sammen(\" \"))\")
            Knapp(\"Gå\") { await gå() }
        }
    }
    async fn gå() {
        for i in 0..<3 {
            logg.leggTil(\"a\\(i)\")
            await klokke.vent(millisekunder: 10)
            logg.leggTil(\"b\\(i)\")
        }
        var n = 0
        while n < 2 {
            await klokke.vent(millisekunder: 5)
            n += 1
            logg.leggTil(\"w\\(n)\")
        }
        if n == 2 {
            await klokke.vent(millisekunder: 1)
            logg.leggTil(\"ja\")
        } else {
            logg.leggTil(\"nei\")
        }
        logg.leggTil(\"slutt\")
    }
}
";
    let mut a = app_with(src, &[Handle::Clock]);
    a.press("Gå").unwrap();
    let shown = |a: &App| a.tree().lines().nth(1).unwrap().trim().to_string();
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
}

#[test]
fn awaits_in_do_catch_and_match_and_errors_cross_tasks() {
    use varde_host_mock::host::Handle;
    let src = "enum Tregt: Error {
    for_sent
}

app Feil {
    uses klokke: Clock
    @tilstand var logg = \"\"
    vis {
        Kolonne {
            Tekst(logg)
            Knapp(\"Gå\") { await gå() }
        }
    }
    async fn hent(n: Int) throws -> Int {
        await klokke.vent(millisekunder: 1)
        if n > 1 { throw Tregt.for_sent }
        return n
    }
    async fn gå() {
        do {
            let a = try await hent(n: 1)
            logg += \"a\\(a) \"
            let b = try await hent(n: 2)
            logg += \"b\\(b) \"
        } catch Tregt.for_sent {
            await klokke.vent(millisekunder: 1)
            logg += \"sent \"
        } catch {
            logg += \"annet \"
        }
        match logg.antall {
            0 => {
                await klokke.vent(millisekunder: 1)
                logg += \"null\"
            }
            _ => {
                await klokke.vent(millisekunder: 1)
                logg += \"ikke null\"
            }
        }
    }
}
";
    let mut a = app_with(src, &[Handle::Clock]);
    a.press("Gå").unwrap();
    let shown = |a: &App| a.tree().lines().nth(1).unwrap().trim().to_string();
    assert_eq!(shown(&a), "Tekst \"\"");
    a.advance(1).unwrap();
    assert_eq!(shown(&a), "Tekst \"a1 \"");
    a.advance(1).unwrap();
    a.advance(1).unwrap();
    assert_eq!(shown(&a), "Tekst \"a1 sent \"");
    a.advance(1).unwrap();
    assert_eq!(shown(&a), "Tekst \"a1 sent ikke null\"");
    assert_eq!(a.pending_ops(), 0);
}

const FILES_APP: &str = "app Filer {
    uses filer: Files
    uses nett: Net
    @tilstand var tekst = \"-\"
    vis {
        Kolonne {
            Tekst(tekst)
            Knapp(\"Skriv\") { await skriv() }
            Knapp(\"Les\") { await les() }
            Knapp(\"Mangler\") { await mangler() }
            Knapp(\"Hent\") { await hent(\"https://tindr.example/nytt\") }
            Knapp(\"Hent mangler\") { await hent(\"https://tindr.example/borte\") }
        }
    }
    async fn skriv() {
        let mappe = filer.mappe(navn: \"notater\")
        do {
            let fil = try await mappe.opprett(\"a.txt\")
            try await fil.skriv(\"hei fra varde\")
            tekst = \"skrevet\"
        } catch {
            tekst = \"feil \\(feil)\"
        }
    }
    async fn les() {
        let mappe = filer.mappe(navn: \"notater\")
        do {
            let fil = try await mappe.åpne(\"a.txt\")
            tekst = try await fil.lesAlt()
        } catch {
            tekst = \"feil \\(feil)\"
        }
    }
    async fn mangler() {
        let mappe = filer.mappe(navn: \"notater\")
        do {
            let fil = try await mappe.åpne(\"finnes-ikke.txt\")
            tekst = try await fil.lesAlt()
        } catch {
            tekst = \"feil \\(feil)\"
        }
    }
    async fn hent(adresse: String) {
        do {
            let svar = try await nett.hent(adresse)
            let t = try await svar.tekst()
            tekst = \"\\(svar.status): \\(t)\"
        } catch {
            tekst = \"feil \\(feil)\"
        }
    }
}
";

#[test]
fn files_and_network_through_the_host() {
    use varde_host_mock::host::Handle;
    let mut a = app_with(FILES_APP, &[Handle::Files, Handle::Net]);
    let shown = |a: &App| a.tree().lines().nth(1).unwrap().trim().to_string();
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
}

#[test]
fn spawn_and_first_pick_the_earlier_task() {
    use varde_host_mock::host::Handle;
    let src = "app Race {
    uses klokke: Clock
    @tilstand var tekst = \"start\"
    vis {
        Kolonne {
            Tekst(tekst)
            Knapp(\"Løp\") { await løp() }
        }
    }
    async fn vent(ms: Int, svar: Int) -> Int {
        await klokke.vent(millisekunder: ms)
        return svar
    }
    async fn løp() {
        let a = spawn { await vent(50, 1) }
        let b = spawn { await vent(20, 2) }
        let vinner = await første(a, b)
        tekst = match vinner {
            .venstre(x) => \"a \\(x)\"
            .høyre(x) => \"b \\(x)\"
        }
    }
}
";
    let mut a = app_with(src, &[Handle::Clock]);
    a.press("Løp").unwrap();
    assert!(a.tree().contains("Tekst \"start\""), "{}", a.tree());
    a.advance(19).unwrap();
    assert!(a.tree().contains("Tekst \"start\""), "{}", a.tree());
    a.advance(1).unwrap();
    assert!(a.tree().contains("Tekst \"b 2\""), "{}", a.tree());
}
