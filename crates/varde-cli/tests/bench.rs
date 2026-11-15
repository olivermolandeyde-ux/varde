// SPDX-License-Identifier: Apache-2.0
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
            let text = std::fs::read_to_string(entry.unwrap().path()).unwrap();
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
