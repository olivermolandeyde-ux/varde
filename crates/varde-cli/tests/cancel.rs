// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! A task nobody refers to any more is cancelled: it stops at its next
//! `await`, its `defer` blocks run, and nothing after that point executes
//! (spec §8, D164).

use varde_host_mock::host::{App, Handle};

const SRC: &str = "app Avbryt {
    uses klokke: Clock
    @tilstand var tekst = \"start\"
    vis { Kolonne { Tekst(tekst)
        Knapp(\"Slipp\") { await slipp() }
        Knapp(\"Behold\") { await behold() }
        Knapp(\"Vinner\") { await vinner() }
        Knapp(\"Kjede\") { await kjede() }
        Knapp(\"Venter\") { await venter() }
        Knapp(\"Fanger\") { await fanger() } } }
    async fn tregt() throws -> Int {
        await klokke.vent(millisekunder: 100)
        return 1
    }
    async fn fanger() {
        let w = spawn {
            defer { print(\"ryddet fanger\") }
            let a = try? await tregt()
            print(\"etter try?\")
            do {
                try await tregt()
                print(\"ikke fanget\")
            } catch Avbrutt {
                print(\"fanget Avbrutt\")
            } catch {
                print(\"annen feil\")
            }
            print(\"etter catch\")
        }
        await klokke.vent(millisekunder: 10)
        print(\"slutt fanger\")
    }
    async fn arbeid(navn: String, ms: Int) {
        defer { print(\"ryddet \\(navn)\") }
        await klokke.vent(millisekunder: ms)
        print(\"ferdig \\(navn)\")
    }
    async fn slipp() {
        let a = spawn { await arbeid(\"a\", 100) }
        await klokke.vent(millisekunder: 10)
        print(\"slutt slipp\")
    }
    async fn behold() {
        let a = spawn { await arbeid(\"b\", 100) }
        await a.verdi()
        print(\"slutt behold\")
    }
    async fn vinner() {
        let a = spawn { await arbeid(\"rask\", 20) }
        let b = spawn { await arbeid(\"treg\", 200) }
        let v = await første(a, b)
        print(\"vant\")
    }
    async fn venter() {
        let w = spawn {
            defer { print(\"ryddet venter\") }
            let a = spawn { await arbeid(\"x\", 100) }
            let b = spawn { await arbeid(\"y\", 200) }
            let v = await første(a, b)
            print(\"ferdig venter\")
        }
        await klokke.vent(millisekunder: 10)
        print(\"slutt venter\")
    }
    async fn kjede() {
        let a = spawn {
            defer { print(\"ryddet ytre\") }
            await arbeid(\"indre\", 100)
            print(\"ferdig ytre\")
        }
        await klokke.vent(millisekunder: 10)
        print(\"slutt kjede\")
    }
}
";

fn app() -> App {
    let wasm = varde_cli::compile(SRC).unwrap_or_else(|e| panic!("{e:?}"));
    let mut a = App::load(&wasm, true, &[Handle::Clock]).unwrap();
    a.start().unwrap();
    a
}

fn run(button: &str) -> (String, App) {
    let mut a = app();
    a.press(button).unwrap();
    a.advance(20).unwrap();
    a.advance(500).unwrap();
    a.settle().unwrap();
    (a.log().to_string(), a)
}

#[test]
fn dropped_task_runs_its_defer_and_nothing_else() {
    let (log, mut a) = run("Slipp");
    assert_eq!(log, "slutt slipp\nryddet a\n", "{log}");
    assert_eq!(a.pending_ops(), 0);
    assert!(a.live().is_some());
}

#[test]
fn referenced_task_runs_to_the_end() {
    let (log, _) = run("Behold");
    assert_eq!(log, "ferdig b\nryddet b\nslutt behold\n", "{log}");
}

#[test]
fn the_slower_task_of_a_race_is_cancelled() {
    let (log, _) = run("Vinner");
    assert!(log.contains("ferdig rask\n"), "{log}");
    assert!(log.contains("ryddet treg\n"), "{log}");
    assert!(!log.contains("ferdig treg"), "{log}");
}

#[test]
fn cancellation_goes_down_the_chain() {
    let (log, _) = run("Kjede");
    assert!(log.contains("ryddet indre\n"), "{log}");
    assert!(log.contains("ryddet ytre\n"), "{log}");
    assert!(!log.contains("ferdig"), "{log}");
}

/// A task cancelled while it waits for the first of two others: both of
/// them are let go, and nothing after the wait runs.
#[test]
fn a_cancelled_waiter_of_a_race_runs_its_defer_and_leaks_nothing() {
    let (log, _) = run("Venter");
    assert!(log.contains("slutt venter\n"), "{log}");
    assert!(log.contains("ryddet venter\n"), "{log}");
    assert!(!log.contains("ferdig venter"), "{log}");
    let mut a = app();
    let mut counts = vec![];
    for _ in 0..20 {
        a.press("Venter").unwrap();
        a.advance(600).unwrap();
        a.settle().unwrap();
        assert_eq!(a.pending_ops(), 0);
        counts.push(a.live().expect("live count"));
    }
    assert_eq!(counts[0], counts[19], "{counts:?}");
}

/// `Avbrutt` can be named in a `catch`, and a `try?` or `catch` around the
/// `await` swallows the cancellation, so code after it runs (spec §8,
/// docs/STUBS.md): the cancelled flag stays, so the next `await` throws
/// `Avbrutt` again.
#[test]
fn catch_and_try_question_see_the_cancellation() {
    let (log, a) = run("Fanger");
    assert!(log.contains("slutt fanger\n"), "{log}");
    assert!(log.contains("etter try?\n"), "{log}");
    assert!(log.contains("fanget Avbrutt\n"), "{log}");
    assert!(log.contains("etter catch\n"), "{log}");
    assert!(log.contains("ryddet fanger\n"), "{log}");
    assert!(!log.contains("ikke fanget"), "{log}");
    assert_eq!(a.pending_ops(), 0);
}

#[test]
fn cancelling_leaks_nothing() {
    let mut a = app();
    let mut counts = vec![];
    for _ in 0..20 {
        for button in ["Slipp", "Vinner", "Kjede", "Behold"] {
            a.press(button).unwrap();
            a.advance(600).unwrap();
            a.settle().unwrap();
        }
        assert_eq!(a.pending_ops(), 0);
        counts.push(a.live().expect("live count"));
    }
    assert_eq!(counts[0], counts[19], "{counts:?}");
}

#[test]
fn cancelling_a_message_call_leaks_nothing() {
    use varde_host_mock::host::{Restart, World};
    let src = "tjeneste S {
    var n = 0
    melding pluss(a: String) -> Int { n += 1\n return n }
    restart .alltid(maks: 1000, perSekunder: 1)
}
app K {
    uses s: S
    @tilstand var t = \"\"
    vis { Kolonne { Tekst(t)
        Knapp(\"Kall\") { await kall() } } }
    async fn kall() {
        let a = spawn {
            defer { print(\"ryddet\") }
            let x = try? await s.pluss(\"hei\")
            print(\"svar\")
        }
        t = \"sluppet\"
    }
}
";
    let world = World::new();
    let service = varde_cli::compile_unit(src, Some("S")).unwrap_or_else(|e| panic!("{e:?}"));
    world
        .add_service(
            "S",
            &service,
            &[],
            Restart::Always {
                max: 1000,
                per_ms: 1,
            },
        )
        .unwrap();
    let client = varde_cli::compile_unit(src, Some("K")).unwrap();
    let mut k = App::load_in(&world, &client, true, &[Handle::Gate("S".into())]).unwrap();
    k.start().unwrap();
    let mut counts = vec![];
    for _ in 0..25 {
        k.press("Kall").unwrap();
        k.settle().unwrap();
        counts.push(k.live().expect("live count"));
    }
    assert_eq!(counts[0], counts[24], "{counts:?}");
    assert!(k.log().contains("ryddet"), "{}", k.log());
}
