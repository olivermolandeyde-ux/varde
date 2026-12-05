// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Compile-speed benchmark for goal 6: 100 000 lines in under 5 s.
//! Ignored by default; `just bench` runs it in release mode.

use std::fmt::Write;
use std::time::Instant;

#[test]
#[ignore = "benchmark, run with `just bench`"]
fn compile_100k_lines() {
    let mut src = String::from("fn main() {\n");
    for i in 0..10_000 {
        writeln!(src, "    f{i}()").unwrap();
    }
    src.push_str("}\n");
    for i in 0..10_000 {
        // 9 lines per function, so with the calls above this is 100 002 lines.
        writeln!(src, "fn f{i}() {{").unwrap();
        for line in 0..7 {
            writeln!(src, "    print(\"funksjon {i} linje {line} æøå\")").unwrap();
        }
        src.push_str("}\n");
    }
    let lines = src.lines().count();
    assert!(lines >= 100_000);

    let start = Instant::now();
    let wasm = varde_cli::compile(&src).unwrap();
    let elapsed = start.elapsed();
    println!(
        "bench: compiled {lines} lines to {} bytes in {elapsed:.2?}",
        wasm.len()
    );
    assert!(elapsed.as_secs_f64() < 5.0, "goal 6 broken: {elapsed:?}");
}

#[test]
#[ignore = "benchmark, run with `just bench`"]
fn parse_100k_lines_of_the_full_language() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut src = String::new();
    // Repeat the examples (minus imports and directives, which must come
    // first in a file) until the file is 100 000 lines long.
    while src.lines().count() < 100_000 {
        for entry in std::fs::read_dir(&root).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|e| e != "varde") {
                continue;
            }
            let text = std::fs::read_to_string(path).unwrap();
            if text.contains("#språk") {
                continue;
            }
            for line in text.lines().filter(|l| !l.starts_with("import ")) {
                src.push_str(line);
                src.push('\n');
            }
        }
    }
    let lines = src.lines().count();
    let start = Instant::now();
    let file = varde_syntax::parse(&src).unwrap_or_else(|d| panic!("{}", d.render("bench", &src)));
    let elapsed = start.elapsed();
    println!(
        "bench: parsed {lines} lines ({} declarations) in {elapsed:.2?}",
        file.items.len()
    );
    assert!(elapsed.as_secs_f64() < 5.0, "goal 6 broken: {elapsed:?}");
}

/// One block of varied, valid code; `{i}` makes the names unique.
const BLOCK: &str = r#"struct Punkt{i} {
    var x: Float
    var y: Float
    fn avstand(til: Punkt{i}) -> Float {
        let dx = x - til.x
        let dy = y - til.y
        (dx * dx + dy * dy).sqrt()
    }
    mut fn flytt(dx: Float) {
        x += dx
    }
}
enum Form{i} {
    sirkel(radius: Float)
    rektangel(b: Float, h: Float)
    punkt
}
fn areal{i}(f: Form{i}) -> Float {
    match f {
        .sirkel(r) => 3.14 * r * r
        .rektangel(b, h) => b * h
        .punkt => 0.0
    }
}
fn sum{i}(tall: [Int]) -> Int {
    var s = 0
    for t in tall {
        if t > 0 { s += t } else { s -= 1 }
    }
    tall.filter { x in x % 2 == 0 }.map { x in x * 2 }.fold(s) { a, b in a + b }
}
fn tekst{i}(navn: String?, n: Int) -> String {
    guard let v = navn else { return "ingen" }
    "\(v): \(n)"
}
async fn hent{i}(d: Dir) throws -> String {
    let f = try await d.åpne("a{i}.txt")
    try await f.lesAlt()
}
"#;

#[test]
#[ignore = "benchmark, run with `just bench`"]
fn check_100k_lines() {
    let block_lines = BLOCK.lines().count();
    let mut src = String::new();
    let mut i = 0;
    while src.lines().count() + block_lines <= 100_000 {
        src.push_str(&BLOCK.replace("{i}", &i.to_string()));
        i += 1;
    }
    while src.lines().count() < 100_000 {
        src.push_str("// fyll\n");
    }
    let lines = src.lines().count();
    let start = Instant::now();
    let result = varde_cli::check(&src);
    let elapsed = start.elapsed();
    if let Err(e) = &result {
        panic!(
            "benchmark program has errors: {}",
            e[0].render("bench", &src)
        );
    }
    println!("bench: type-checked {lines} lines ({i} blocks) in {elapsed:.2?}");
    assert!(elapsed.as_secs_f64() < 5.0, "goal 6 broken: {elapsed:?}");
}

/// V4: the whole chain (check, lower, optimise, encode) on 100 000 lines
/// of varied code that `main` really uses; the module must also run.
#[test]
#[ignore = "benchmark, run with `just bench`"]
fn compile_100k_lines_of_varied_code() {
    let block_lines = BLOCK.lines().count() + 4;
    let mut decls = String::new();
    let mut main = String::from("fn main() {\n");
    let mut i = 0;
    while decls.lines().count() + main.lines().count() + block_lines < 100_000 {
        decls.push_str(&BLOCK.replace("{i}", &i.to_string()));
        writeln!(main, "    var p{i} = Punkt{i}(x: 1.0, y: 2.0)").unwrap();
        writeln!(main, "    p{i}.flytt(dx: 3.0)").unwrap();
        writeln!(
            main,
            "    print(tekst{i}(navn: \"n\", n: sum{i}(tall: [1, 2, 3])))"
        )
        .unwrap();
        writeln!(
            main,
            "    print(\"\\(areal{i}(f: .rektangel(b: 2.0, h: 3.0)) + p{i}.avstand(til: p{i}))\")"
        )
        .unwrap();
        i += 1;
    }
    main.push_str("}\n");
    let src = decls + &main;
    let lines = src.lines().count();
    assert!(lines >= 99_000, "{lines}");
    let start = Instant::now();
    let wasm =
        varde_cli::compile(&src).unwrap_or_else(|e| panic!("{}", e[0].render("bench", &src)));
    let elapsed = start.elapsed();
    println!(
        "bench: compiled {lines} lines ({i} blocks) to {} bytes in {elapsed:.2?}",
        wasm.len()
    );
    let out = varde_host_mock::run(&wasm).expect("the module runs");
    // sum: 1 + 2 + 3 = 6 from the loop, then fold adds 2 * 2 = 4: "n: 10".
    // areal 6.0 plus a distance of 0.0.
    assert_eq!(out.log.lines().count(), 2 * i);
    assert!(out.log.starts_with("n: 10\n6.0\n"), "{}", &out.log[..20]);
    assert_eq!(out.live, Some(0));
    assert!(elapsed.as_secs_f64() < 5.0, "goal 6 broken: {elapsed:?}");
}

/// V5: the host boundary. Ignored by default; `just bench` runs it.
#[test]
#[ignore = "benchmark, run with `just bench`"]
fn ui_redraws_and_service_messages() {
    use std::path::Path;
    use varde_host_mock::host::{App, Handle, Restart, World};

    let teller = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/01_teller.varde"),
    )
    .unwrap();
    let wasm = varde_cli::compile(&teller).unwrap();
    let mut app = App::load(&wasm, true, &[]).unwrap();
    app.start().unwrap();
    let n = 5_000;
    let start = Instant::now();
    for _ in 0..n {
        app.press("Øk").unwrap();
    }
    let elapsed = start.elapsed();
    println!(
        "bench: {n} UI presses (a full redraw each) in {elapsed:.2?}, {:.0}/s",
        n as f64 / elapsed.as_secs_f64()
    );

    // A message to a service and the reply back: the whole host boundary.
    let src = "tjeneste Ekko {
    melding ekko(n: Int) -> Int { n + 1 }
}

app K {
    uses ekko: Ekko
    @tilstand var n = 0
    vis { Kolonne { Tekst(\"\\(n)\")
        Knapp(\"Kjør\") { await kjør() } } }
    async fn kjør() {
        do { n = try await ekko.ekko(n) } catch { n = -1 }
    }
}
";
    let world = World::new();
    let service = varde_cli::compile_unit(src, Some("Ekko")).unwrap();
    world
        .add_service("Ekko", &service, &[], Restart::Never)
        .unwrap();
    let client = varde_cli::compile_unit(src, Some("K")).unwrap();
    let mut app = App::load_in(&world, &client, true, &[Handle::Gate("Ekko".into())]).unwrap();
    app.start().unwrap();
    // The mock gives each instance a fixed fuel budget; a message costs
    // far more of it than a press, so this part runs fewer rounds.
    let m = 1_000;
    let start = Instant::now();
    for _ in 0..m {
        app.press("Kjør").unwrap();
        app.settle().unwrap();
    }
    let elapsed = start.elapsed();
    assert!(app.tree().contains("Tekst \"1000\""), "{}", app.tree());
    println!(
        "bench: {m} service messages (encode, gate, reply, redraw) in {elapsed:.2?}, {:.0}/s",
        m as f64 / elapsed.as_secs_f64()
    );
}
