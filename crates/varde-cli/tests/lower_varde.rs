// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V10.5.3 (and later 5.4 and 5.5): the lowering in Varde
//! (`compiler/lower*.varde`) against Rust (`varde_ir::lower`).
//!
//! Each source goes through the Varde parser, the Varde `check_program` and
//! the Varde `lower_unit` (without the optimiser, which comes in V10.5.6).
//! The driver prints the IR dump of the result (D126) or the diagnostic.
//! Rust prints the same for `compile_module(src, false)`. A construct that
//! the Varde lowering has not been taught yet (5.4 and 5.5) makes the
//! Varde side print `UNPORTED ...` for that source; such a source is not
//! compared, only counted, and each test sets a minimum for the number of
//! sources that are compared, so a lowering that skips everything fails.

#[allow(dead_code)] // the tests use a subset of the type dumper.
#[path = "support/ast_dump.rs"]
mod ast_dump;
#[allow(dead_code)] // the tests use a subset of the corpus helpers.
#[path = "support/corpus.rs"]
mod corpus;
#[allow(dead_code)] // the tests use a subset of the IR text helpers.
#[path = "support/ir_dump.rs"]
mod ir_dump;
#[path = "support/lex_dump.rs"]
mod lex_dump;
#[allow(dead_code)] // the tests use a subset of the generator.
#[path = "support/lower_gen.rs"]
mod lower_gen;
#[allow(dead_code)] // the tests use a subset of the type dumper.
#[path = "support/type_dump.rs"]
mod type_dump;
#[path = "support/varde_driver.rs"]
mod varde_driver;

use lex_dump::source_literal;

/// Fuel for one driver run: a test budget, not a limit of the code tested.
const FUEL: u64 = 100_000_000_000;

/// Number of parallel parts per test.
const PARTS: usize = 4;

/// What Rust prints for a source: its IR dump without optimisation, or the
/// first diagnostic.
fn rust_text(src: &str) -> String {
    let src = src.to_string();
    corpus::big_stack(move || match varde_cli::compile_module(&src, false) {
        Ok(m) => ir_dump::dump(&m),
        Err(errors) => {
            let d = &errors[0];
            format!("ERROR {} {} {}\n", d.span.start, d.span.end, d.message)
        }
    })
}

/// Whether the checker accepts the source (the lowering is only run on
/// checked programs).
fn checks(src: &str) -> Result<(), String> {
    let src = src.to_string();
    corpus::big_stack(move || match varde_cli::check(&src) {
        Ok(_) => Ok(()),
        Err(errors) => Err(errors
            .iter()
            .map(|d| format!("{}..{}: {}", d.span.start, d.span.end, d.message))
            .collect::<Vec<_>>()
            .join("; ")),
    })
}

/// The driver: one function per source.
fn driver(cases: &[(String, String)]) -> (String, String) {
    let std = type_dump::std_source();
    let mut main = format!(
        "// SPDX-License-Identifier: LicenseRef-VTL-1.0\nfn std_text() -> String {{\n    {}\n}}\n\n",
        source_literal(&std)
    );
    let mut calls = String::new();
    let mut expected = String::new();
    for (i, (name, src)) in cases.iter().enumerate() {
        main.push_str(&format!(
            "fn case{i}(std_ast: Ast) {{\n    print(\"FILE {name}\")\n    let parsed = parse_source({})\n    let checked = check_program(std_ast, parsed.ast)\n    let out = lower_unit(checked.env, checked.table, false, nil)\n    if let e = out.error {{\n        if e.message.starterMed(NOT_PORTED) {{\n            print(\"UNPORTED \\(e.message)\")\n        }} else {{\n            print(\"ERROR \\(e.span.start) \\(e.span.end) \\(e.message)\")\n        }}\n    }} else {{\n        for l in dump_module(out.module) {{\n            print(l)\n        }}\n    }}\n}}\n\n",
            source_literal(src)
        ));
        calls.push_str(&format!("    case{i}(std.ast)\n"));
        expected.push_str(&format!("FILE {name}\n{}", rust_text(src)));
    }
    main.push_str("fn main() {\n    let std = parse_source(std_text())\n");
    main.push_str(&calls);
    main.push_str("}\n");
    (main, expected)
}

/// The cases of a text: the name after `FILE ` and the lines below it.
fn split_cases(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in text.lines() {
        if let Some(name) = line.strip_prefix("FILE ") {
            out.push((name.to_string(), String::new()));
        } else if let Some(last) = out.last_mut() {
            last.1.push_str(line);
            last.1.push('\n');
        }
    }
    out
}

/// The result of comparing one part: how many sources were compared, how
/// many the Varde lowering skipped, and the first difference.
struct Outcome {
    compared: usize,
    skipped: Vec<String>,
    failure: Option<String>,
}

fn compare(actual: &str, expected: &str) -> Outcome {
    let a = split_cases(actual);
    let e = split_cases(expected);
    let mut out = Outcome {
        compared: 0,
        skipped: Vec::new(),
        failure: None,
    };
    if a.len() != e.len() {
        out.failure = Some(format!(
            "the driver printed {} cases, Rust {}",
            a.len(),
            e.len()
        ));
        return out;
    }
    for ((name, got), (_, want)) in a.iter().zip(&e) {
        if got.starts_with("UNPORTED") {
            out.skipped.push(format!("{name}: {}", got.trim_end()));
            continue;
        }
        out.compared += 1;
        if got != want && out.failure.is_none() {
            let g: Vec<&str> = got.lines().collect();
            let w: Vec<&str> = want.lines().collect();
            let i = (0..g.len().max(w.len()))
                .find(|&i| g.get(i) != w.get(i))
                .unwrap_or(0);
            out.failure = Some(format!(
                "{name}: first difference at line {}\n  Varde: {}\n  Rust:  {}",
                i + 1,
                g.get(i).unwrap_or(&"<missing>"),
                w.get(i).unwrap_or(&"<missing>")
            ));
        }
    }
    out
}

/// Runs the sources in `PARTS` parallel programs. Returns how many were
/// compared and the names of the skipped ones; fails on a difference.
fn run_in_parts(tag: &str, cases: Vec<(String, String)>) -> (usize, Vec<String>) {
    let chunk = cases.len().div_ceil(PARTS).max(1);
    let handles: Vec<_> = cases
        .chunks(chunk)
        .enumerate()
        .map(|(p, part)| {
            let part = part.to_vec();
            let tag = format!("{tag}{p}");
            std::thread::spawn(move || {
                let (main, expected) = driver(&part);
                let actual = varde_driver::run(&tag, &main, FUEL);
                compare(&actual, &expected)
            })
        })
        .collect();
    let mut compared = 0;
    let mut skipped = Vec::new();
    let mut failures = Vec::new();
    for h in handles {
        let o = h.join().unwrap();
        compared += o.compared;
        skipped.extend(o.skipped);
        failures.extend(o.failure);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    (compared, skipped)
}

/// Small programs that use only what V10.5.3 ports: numbers, operators,
/// `if`, loops, functions, scopes, text and `print`.
const CORE: [(&str, &str); 24] = [
    ("hello", "fn main() {\n    print(\"hello\")\n}\n"),
    ("empty", "fn main() {\n}\n"),
    (
        "int_ops",
        "fn main() {\n    let a = 7\n    let b = 3\n    print(\"\\(a + b) \\(a - b) \\(a * b) \\(a / b) \\(a % b) \\(-a)\")\n}\n",
    ),
    (
        "float_ops",
        "fn main() {\n    let x = 2.5\n    let y: Float = 4\n    print(\"\\(x + y) \\(x - y) \\(x * y) \\(x / y) \\(-x) \\(y.sqrt()) \\(x.avrundet())\")\n}\n",
    ),
    (
        "widths",
        "fn main() {\n    let a: Int8 = 100\n    let b: UInt8 = 200\n    let c: Int16 = 30000\n    let d: UInt32 = 4000000000\n    let e: Int32 = -5\n    print(\"\\(a + 27) \\(b + 55) \\(c - 1) \\(d / 2) \\(e * e) \\(e >> 1)\")\n}\n",
    ),
    (
        "unsigned64",
        "fn main() {\n    let d: UInt64 = 18446744073709551615\n    let e: UInt64 = 7\n    print(\"\\(d % 10) \\(d / 3) \\(e + 1) \\(e * 3) \\(e - 2) \\(d > e)\")\n}\n",
    ),
    (
        "bits",
        "fn main() {\n    print(\"\\(1 << 4) \\(256 >> 2) \\(6 & 3) \\(6 | 3) \\(6 ^ 3) \\(~0)\")\n    let u: UInt8 = 3\n    print(\"\\(u << 6) \\(~u)\")\n}\n",
    ),
    (
        "compare",
        "fn main() {\n    let a = 1\n    let b = 2\n    print(\"\\(a < b) \\(a <= b) \\(a > b) \\(a >= b) \\(a == b) \\(a != b)\")\n    print(\"\\(1.5 < 2.5) \\(\"a\" < \"b\") \\(\"x\" == \"x\") \\(true == false)\")\n}\n",
    ),
    (
        "logic",
        "fn main() {\n    let a = 3\n    print(\"\\(a > 1 && a < 5) \\(a > 5 || a == 3) \\(!(a < 2))\")\n}\n",
    ),
    (
        "if_value",
        "fn klass(n: Int) -> String {\n    if n < 0 {\n        \"neg\"\n    } else if n == 0 {\n        \"null\"\n    } else {\n        \"pos\"\n    }\n}\n\nfn main() {\n    print(klass(-3))\n    print(klass(0))\n    print(klass(5))\n}\n",
    ),
    (
        "while_loop",
        "fn main() {\n    var i = 0\n    while true {\n        i += 1\n        if i == 3 { continue }\n        if i > 5 { break }\n        print(\"i=\\(i)\")\n    }\n}\n",
    ),
    (
        "for_ranges",
        "fn main() {\n    var s = 0\n    for i in 0..<4 {\n        s += i\n    }\n    for j in 1...3 {\n        s = s * 2 + j\n    }\n    for _ in 5..<5 {\n        print(\"never\")\n    }\n    print(\"\\(s)\")\n}\n",
    ),
    (
        "for_text",
        "fn main() {\n    for c in \"æøå\" {\n        print(\"\\(c)\")\n    }\n}\n",
    ),
    (
        "range_value",
        "fn main() {\n    let r = 2..<6\n    var n = 0\n    for i in r {\n        n += i\n    }\n    print(\"\\(n)\")\n}\n",
    ),
    (
        "functions",
        "fn fak(n: Int) -> Int {\n    if n <= 1 { return 1 }\n    return n * fak(n - 1)\n}\n\nfn add(a: Int, b: Int = 10) -> Int {\n    a + b\n}\n\nfn main() {\n    print(\"\\(fak(10)) \\(add(1)) \\(add(1, b: 2))\")\n}\n",
    ),
    (
        "mutual",
        "fn er_partall(n: Int) -> Bool {\n    if n == 0 { return true }\n    return er_oddetall(n - 1)\n}\n\nfn er_oddetall(n: Int) -> Bool {\n    if n == 0 { return false }\n    return er_partall(n - 1)\n}\n\nfn main() {\n    print(\"\\(er_partall(10))\")\n}\n",
    ),
    (
        "guard_defer",
        "fn del(a: Int, b: Int) -> Int {\n    guard b != 0 else { return 0 }\n    return a / b\n}\n\nfn main() {\n    defer { print(\"slutt\") }\n    print(\"\\(del(10, 2)) \\(del(1, 0))\")\n    for i in 0..<2 {\n        defer { print(\"d\\(i)\") }\n        if i == 1 { break }\n        print(\"i\\(i)\")\n    }\n}\n",
    ),
    (
        "strings",
        "fn main() {\n    var s = \"ab\"\n    s += \"cd\"\n    s = s + \"!\"\n    print(s)\n    print(\"\\(s.antall) \\(s.erTom) \\(s.store()) \\(s.inneholder(\"bc\")) \\(s.starterMed(\"ab\")) \\(\"x\".gjentatt(3))\")\n}\n",
    ),
    (
        "scopes",
        "fn main() {\n    let x = 1\n    let y = x + 1\n    let z = y * 10\n    print(\"\\(x) \\(y) \\(z)\")\n    var t = \"a\"\n    for i in 0..<2 {\n        let u = \"b\\(i)\"\n        t += u\n    }\n    print(t)\n}\n",
    ),
    (
        "compound",
        "fn main() {\n    var a = 100\n    a += 5\n    a -= 3\n    a *= 2\n    a /= 4\n    a %= 7\n    var f = 1.5\n    f += 1\n    f *= 3\n    f -= 0.5\n    f /= 2\n    print(\"\\(a) \\(f)\")\n}\n",
    ),
    (
        "convert",
        "fn main() {\n    let f = 3.99\n    let a = 7\n    print(\"\\(Int(f)) \\(Float(a)) \\(Int(-f)) \\(Int8(100))\")\n    for c in \"é\" {\n        print(\"\\(Int(c))\")\n    }\n}\n",
    ),
    (
        "overflow_text",
        "fn main() {\n    let big: Int64 = 9223372036854775807\n    let low = -9223372036854775808\n    print(\"\\(big) \\(low)\")\n    print(\"\\(0.1 + 0.2) \\(1.0 / 3.0) \\(1 + 0.25)\")\n}\n",
    ),
    (
        "float32",
        "fn main() {\n    let a: Float32 = 0.1\n    let b: Float32 = 3\n    print(\"\\(a + b) \\(a * b) \\(Float32(1.0) / 3)\")\n}\n",
    ),
    (
        "nested_if_loops",
        "fn main() {\n    var count = 0\n    for i in 0..<5 {\n        for j in 0..<5 {\n            if (i + j) % 2 == 0 && i != j {\n                count += 1\n            } else if i == j {\n                continue\n            }\n        }\n    }\n    print(\"\\(count)\")\n}\n",
    ),
];

/// Plan V10.5.3: the small core programs give the same IR dump as Rust.
#[test]
fn varde_lowering_matches_rust_core() {
    let cases: Vec<(String, String)> = CORE
        .iter()
        .map(|(n, s)| (format!("core/{n}"), s.to_string()))
        .collect();
    for (name, src) in &cases {
        if let Err(e) = checks(src) {
            panic!("{name} must pass the checker: {e}");
        }
    }
    let total = cases.len();
    let (compared, skipped) = run_in_parts("lowcore", cases);
    assert_eq!(
        compared, total,
        "every core program must be lowered by the Varde lowering, skipped: {skipped:#?}"
    );
}

/// The programs of `tests/run` (and the stage0 ones), as cases.
fn run_corpus() -> Vec<(String, String)> {
    corpus::base()
        .into_iter()
        .filter(|s| s.group == "tests/run")
        .map(|s| (s.name, s.text))
        .collect()
}

/// Plan V10.5.3: the programs of `tests/run` that the Varde lowering can
/// lower so far give the same IR dump as Rust. The rest (data, lists,
/// closures, protocols, errors) come with V10.5.4 and V10.5.5, where the
/// minimum becomes all of them (`varde_lowering_matches_rust_on_run`).
#[test]
fn varde_lowering_matches_rust_sample_of_run() {
    let cases = run_corpus();
    let total = cases.len();
    let (compared, skipped) = run_in_parts("lowrun", cases);
    println!(
        "compared {compared} of {total}; skipped:\n{}",
        skipped.join("\n")
    );
    assert!(
        compared >= MIN_RUN_COMPARED,
        "only {compared} of {total} compared"
    );
}

/// How many of the 49 programs of `tests/run` the lowering must handle at
/// the end of V10.5.3.
const MIN_RUN_COMPARED: usize = 14;

/// How many generated programs a run makes, and how many of them the
/// checker and the lowering must accept.
const GENERATED: u64 = 240;
const MIN_GENERATED_COMPARED: usize = 140;

/// Plan V10.5.3: generated programs over numbers, text, `if`, loops and
/// functions give the same IR dump as Rust (or the same diagnostic).
#[test]
fn varde_lowering_matches_rust_generated() {
    let mut cases = Vec::new();
    let mut rejected: Vec<String> = Vec::new();
    for seed in 0..GENERATED {
        let src = lower_gen::Gen::new(seed).program();
        match checks(&src) {
            Ok(()) => cases.push((format!("gen/{seed}"), src)),
            Err(e) => rejected.push(e),
        }
    }
    println!(
        "{} of {GENERATED} generated programs pass the checker",
        cases.len()
    );
    for e in rejected.iter().take(12) {
        println!("rejected: {e}");
    }
    let (compared, skipped) = run_in_parts("lowgen", cases);
    println!("compared {compared}; skipped:\n{}", skipped.join("\n"));
    assert!(
        compared >= MIN_GENERATED_COMPARED,
        "only {compared} generated programs were compared"
    );
}
