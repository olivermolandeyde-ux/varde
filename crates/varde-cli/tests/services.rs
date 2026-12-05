// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V5: services take messages from apps through gates, crash, and restart.

use varde_host_mock::host::{App, Handle, Restart, World};

const SRC: &str = "enum LagerFeil: Error {
    forLite(ønsket: Int, finnes: Int)
    ukjentVare(String)
}

tjeneste Lager {
    var varer: [String: Int] = [:]
    var uttak = 0

    melding leggTil(navn: String, antall: Int) {
        varer[navn] = (varer[navn] ?? 0) + antall
    }

    melding ta(navn: String, antall: Int) throws -> Int {
        guard let finnes = varer[navn] else { throw LagerFeil.ukjentVare(navn) }
        guard finnes >= antall else {
            throw LagerFeil.forLite(ønsket: antall, finnes: finnes)
        }
        varer[navn] = finnes - antall
        uttak += 1
        return finnes - antall
    }

    melding status() -> (Int, Int) {
        (varer.antall, uttak)
    }

    melding krasj() {
        let a = [1]
        print(\"\\(a[5])\")
    }

    restart .alltid(maks: 5, perSekunder: 60)
}

app Butikk {
    uses lager: Lager
    @tilstand var tekst = \"\"
    vis {
        Kolonne {
            Tekst(tekst)
            Knapp(\"Fyll\") { await fyll() }
            Knapp(\"Ta for mye\") { await taForMye() }
            Knapp(\"Ukjent\") { await ukjent() }
            Knapp(\"Krasj\") { await krasj() }
            Knapp(\"Status\") { await status() }
        }
    }
    async fn fyll() {
        do {
            try await lager.leggTil(\"skruer\", 100)
            let igjen = try await lager.ta(\"skruer\", 30)
            tekst = \"igjen \\(igjen)\"
        } catch {
            tekst = \"feil \\(feil)\"
        }
    }
    async fn taForMye() {
        do {
            let _ = try await lager.ta(\"skruer\", 1000)
        } catch LagerFeil.forLite(ønsket, finnes) {
            tekst = \"ville ha \\(ønsket), finnes \\(finnes)\"
        } catch {
            tekst = \"annen feil\"
        }
    }
    async fn ukjent() {
        do {
            let _ = try await lager.ta(\"mutre\", 1)
        } catch LagerFeil.ukjentVare(navn) {
            tekst = \"ukjent \\(navn)\"
        } catch {
            tekst = \"annen feil\"
        }
    }
    async fn krasj() {
        do {
            try await lager.krasj()
            tekst = \"overlevde\"
        } catch TjenesteFeil.krasjet {
            tekst = \"krasjet\"
        } catch {
            tekst = \"annen feil \\(feil)\"
        }
    }
    async fn status() {
        do {
            let (typer, uttak) = try await lager.status()
            tekst = \"\\(typer) typer, \\(uttak) uttak\"
        } catch {
            tekst = \"feil \\(feil)\"
        }
    }
}
";

fn setup(restart: Restart) -> (World, App) {
    let world = World::new();
    let service = varde_cli::compile_unit(SRC, Some("Lager")).unwrap_or_else(|e| panic!("{e:?}"));
    world
        .add_service("Lager", &service, &[], restart)
        .expect("service starts");
    let client = varde_cli::compile_unit(SRC, Some("Butikk")).unwrap_or_else(|e| panic!("{e:?}"));
    let mut app =
        App::load_in(&world, &client, true, &[Handle::Gate("Lager".into())]).expect("loads");
    app.start().expect("starts");
    (world, app)
}

fn shown(a: &App) -> String {
    a.tree().lines().nth(1).unwrap().trim().to_string()
}

#[test]
fn message_roundtrip() {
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
    // Errors thrown by the service arrive as the same errors, with their data.
    a.press("Ta for mye").unwrap();
    a.settle().unwrap();
    assert_eq!(shown(&a), "Tekst \"ville ha 1000, finnes 70\"");
    a.press("Ukjent").unwrap();
    a.settle().unwrap();
    assert_eq!(shown(&a), "Tekst \"ukjent mutre\"");
}

#[test]
fn crash_restarts() {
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
    // The new instance starts from nothing, and the client's gate still works.
    a.press("Status").unwrap();
    a.settle().unwrap();
    assert_eq!(shown(&a), "Tekst \"0 typer, 0 uttak\"");
}

#[test]
fn gives_up_after_too_many_crashes() {
    let (w, mut a) = setup(Restart::Always {
        max: 2,
        per_ms: 60_000,
    });
    for _ in 0..3 {
        a.press("Krasj").unwrap();
        a.settle().unwrap();
        assert_eq!(shown(&a), "Tekst \"krasjet\"");
    }
    assert!(w.is_dead("Lager"));
    // Calls to a service that gave up fail the same way.
    a.press("Status").unwrap();
    a.settle().unwrap();
    assert_eq!(shown(&a), "Tekst \"feil krasjet\"");
}

#[test]
fn one_message_at_a_time() {
    let src = "tjeneste Rekke {
    uses klokke: Clock
    var logg = \"\"
    melding sakte() {
        await klokke.vent(millisekunder: 100)
        logg += \"s\"
    }
    melding raskt() { logg += \"r\" }
    melding hent() -> String { logg }
}

app Klient {
    uses rekke: Rekke
    @tilstand var tekst = \"\"
    vis {
        Kolonne {
            Tekst(tekst)
            Knapp(\"Sakte\") { await sakte() }
            Knapp(\"Raskt\") { await raskt() }
            Knapp(\"Hent\") { await hent() }
        }
    }
    async fn sakte() {
        do { try await rekke.sakte() } catch { tekst = \"feil\" }
    }
    async fn raskt() {
        do { try await rekke.raskt() } catch { tekst = \"feil\" }
    }
    async fn hent() {
        do { tekst = try await rekke.hent() } catch { tekst = \"feil\" }
    }
}
";
    let world = World::new();
    let service = varde_cli::compile_unit(src, Some("Rekke")).unwrap_or_else(|e| panic!("{e:?}"));
    world
        .add_service("Rekke", &service, &[Handle::Clock], Restart::Never)
        .expect("service starts");
    let client = varde_cli::compile_unit(src, Some("Klient")).unwrap_or_else(|e| panic!("{e:?}"));
    let mut a =
        App::load_in(&world, &client, true, &[Handle::Gate("Rekke".into())]).expect("loads");
    a.start().expect("starts");
    a.press("Sakte").unwrap();
    a.press("Raskt").unwrap();
    a.advance(100).unwrap();
    a.settle().unwrap();
    a.press("Hent").unwrap();
    a.settle().unwrap();
    assert_eq!(shown(&a), "Tekst \"sr\"", "{}", a.tree());
}

#[test]
fn blocking_file_read_in_a_service() {
    let dir = std::env::temp_dir().join(format!("varde-blokk-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let fil = dir.join("a.txt");
    std::fs::write(&fil, "hei fra fil").unwrap();
    let mangler = dir.join("finnes-ikke.txt");
    let src = "tjeneste Leser {
    uses fil: File
    melding les() throws -> String {
        try fil.lesAltNå()
    }
}

app K {
    uses leser: Leser
    @tilstand var tekst = \"\"
    vis { Kolonne { Tekst(tekst)
        Knapp(\"Les\") { await les() } } }
    async fn les() {
        do { tekst = try await leser.les() } catch { tekst = \"feil \\(feil)\" }
    }
}
";
    // A blocking read never suspends: the reply arrives without the test
    // advancing anything.
    let read = |path: &std::path::Path| {
        let world = World::new();
        let service =
            varde_cli::compile_unit(src, Some("Leser")).unwrap_or_else(|e| panic!("{e:?}"));
        world
            .add_service(
                "Leser",
                &service,
                &[Handle::File(path.to_path_buf())],
                Restart::Never,
            )
            .expect("service starts");
        let client = varde_cli::compile_unit(src, Some("K")).unwrap();
        let mut a =
            App::load_in(&world, &client, true, &[Handle::Gate("Leser".into())]).expect("loads");
        a.start().unwrap();
        a.press("Les").unwrap();
        a.settle().unwrap();
        shown(&a)
    };
    assert_eq!(read(&fil), "Tekst \"hei fra fil\"");
    // A file that is not there gives the same error the async form gives.
    assert_eq!(read(&mangler), "Tekst \"feil finnesIkke\"");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn blocking_sleep_in_a_service() {
    let src = "tjeneste Sover {
    uses klokke: Clock
    melding tid() -> Int {
        let før = klokke.nå().timer
        klokke.sov(millisekunder: 7_200_000)
        klokke.nå().timer - før
    }
}

app K {
    uses sover: Sover
    @tilstand var tekst = \"\"
    vis { Kolonne { Tekst(tekst)
        Knapp(\"Sov\") { await sov() } } }
    async fn sov() {
        do { tekst = \"timer \\(try await sover.tid())\" } catch { tekst = \"feil\" }
    }
}
";
    let world = World::new();
    let service = varde_cli::compile_unit(src, Some("Sover")).unwrap_or_else(|e| panic!("{e:?}"));
    world
        .add_service("Sover", &service, &[Handle::Clock], Restart::Never)
        .expect("service starts");
    let client = varde_cli::compile_unit(src, Some("K")).unwrap_or_else(|e| panic!("{e:?}"));
    let mut a =
        App::load_in(&world, &client, true, &[Handle::Gate("Sover".into())]).expect("loads");
    a.start().expect("starts");
    a.press("Sov").unwrap();
    a.settle().unwrap();
    assert_eq!(shown(&a), "Tekst \"timer 2\"", "{}", a.tree());
}
