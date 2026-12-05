// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Reference counting frees everything (goal 4), except strong cycles,
//! which `weak` breaks (spec §6).

fn live_after_main(src: &str) -> i32 {
    let wasm = varde_cli::compile(src).unwrap_or_else(|e| panic!("{src}: {e:?}"));
    let out = varde_host_mock::run(&wasm).unwrap_or_else(|e| panic!("{src}: {e}"));
    out.live.expect("the module reports its live objects")
}

const NODE: &str = "class Node {\n    var navn: String\n    var neste: Node? = nil\n    weak var forrige: Node?\n}\n";

#[test]
fn weak_breaks_cycles() {
    // A strong cycle is never freed: this is what `weak` is for.
    let strong = format!(
        "{NODE}fn main() {{\n    let a = Node(navn: \"a\")\n    let b = Node(navn: \"b\")\n    a.neste = b\n    b.neste = a\n}}\n"
    );
    assert_eq!(live_after_main(&strong), 2);
    let weak = format!(
        "{NODE}fn main() {{\n    let a = Node(navn: \"a\")\n    let b = Node(navn: \"b\")\n    a.neste = b\n    b.forrige = a\n    a.forrige = b\n}}\n"
    );
    assert_eq!(live_after_main(&weak), 0);
}

#[test]
fn no_live_objects_after_main() {
    for src in [
        "fn main() { var s = \"a\"\nfor i in 0..<100 { s = s + \"\\(i)\" } }",
        "struct S { var t: String\nvar n: Int }\nfn main() { var a = S(t: \"x\", n: 1)\nlet b = a\na.t += \"y\"\nlet c = b }",
        "class C { var t: String = \"x\" }\nfn lag() -> C { C() }\nfn main() { let a = lag()\nlet b = a\nb.t = \"y\" }",
        "fn f(s: String) -> String { defer { print(s) }\nreturn s + s }\nfn main() { for c in \"æøå\" { let t = f(s: \"\\(c)\")\nif t == \"øø\" { break } } }",
        // V4 review: dictionaries copied and then changed.
        "struct S { var n: String }\nfn main() { var d: [Int: S] = [1: S(n: \"a\")]\nlet e = d\nd[2] = S(n: \"b\")\nd[1] = nil\nprint(\"\\(e) \\(d)\") }",
        "fn main() { var d: [Int: String] = [:]\nfor i in 0..<5 { d[i % 3] = \"v\\(i)\" }\nlet e = d\nd[7] = \"sju\"\nprint(\"\\(e.antall) \\(d.antall) \\(d.nøkler)\") }",
    ] {
        assert_eq!(live_after_main(src), 0, "{src}");
    }
}

/// Tasks, awaited operations, errors that cross tasks, and service calls
/// free what they use: after many rounds an app holds no more than after
/// the first.
#[test]
fn tasks_and_services_free_everything() {
    use varde_host_mock::host::{App, Handle, Restart, World};
    let race = "app Race {
    uses klokke: Clock
    @tilstand var tekst = \"start\"
    vis { Kolonne { Tekst(tekst)
        Knapp(\"Løp\") { await løp() }
        Knapp(\"Feil\") { await feil() } } }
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
    async fn feil() {
        do {
            let _x = try await ødelagt()
        } catch { tekst = \"fanget\" }
    }
    async fn ødelagt() throws -> Int { throw Svikt.tull }
}
enum Svikt: Error { tull }
";
    let wasm = varde_cli::compile(race).unwrap_or_else(|e| panic!("{e:?}"));
    let mut a = App::load(&wasm, true, &[Handle::Clock]).unwrap();
    a.start().unwrap();
    let mut counts = vec![];
    for round in 0..25 {
        a.press("Løp").unwrap();
        a.advance(60).unwrap();
        a.press("Feil").unwrap();
        a.settle().unwrap();
        assert_eq!(a.pending_ops(), 0, "round {round}");
        counts.push(a.live().expect("live count"));
    }
    assert_eq!(counts[0], counts[24], "{counts:?}");

    // A service call, with errors thrown across and a crash in the middle.
    let world = World::new();
    let svc = "enum E: Error { nei }
tjeneste S {
    var n = 0
    melding pluss(a: String) -> Int { n += 1\n return n }
    melding feil() throws { throw E.nei }
    melding krasj() { let a = [1]\n print(\"\\(a[3])\") }
    restart .alltid(maks: 1000, perSekunder: 1)
}
app K {
    uses s: S
    @tilstand var t = \"\"
    vis { Kolonne { Tekst(t)
        Knapp(\"Kall\") { await kall() } } }
    async fn kall() {
        do {
            let a = try await s.pluss(\"hei\")
            try await s.feil()
            t = \"\\(a)\"
        } catch E.nei { t = \"nei\" } catch { t = \"krasjet\" }
        do { try await s.krasj() } catch { t = \"krasjet\" }
    }
}
";
    let service = varde_cli::compile_unit(svc, Some("S")).unwrap_or_else(|e| panic!("{e:?}"));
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
    let client = varde_cli::compile_unit(svc, Some("K")).unwrap();
    let mut k = App::load_in(&world, &client, true, &[Handle::Gate("S".into())]).unwrap();
    k.start().unwrap();
    let mut counts = vec![];
    for _ in 0..25 {
        k.press("Kall").unwrap();
        k.settle().unwrap();
        counts.push(k.live().expect("live count"));
    }
    assert_eq!(counts[0], counts[24], "{counts:?}");
}
