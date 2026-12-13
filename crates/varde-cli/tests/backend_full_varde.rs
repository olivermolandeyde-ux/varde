// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V10.5.8: the whole backend of the Varde compiler against Rust on the
//! whole corpus, on the compiler itself, and under fuzz and bombs
//! (plan v10.5 §5 and §7, 5.8).
//!
//! Every case is a source. Rust's `varde_cli::compile` and the Varde
//! `compile_source` (D131) must give the same module, byte for byte, or the
//! same diagnostics (line, column, code and message). Nothing is expected
//! from a file: every expected value comes from Rust.
//!
//! The big tests are `#[ignore]`d and run by `just backend-slow`; a sample
//! of each runs in `just check`.

#[allow(dead_code)] // the tests use a subset of the driver helpers.
#[path = "support/backend_driver.rs"]
mod backend_driver;
#[allow(dead_code)] // the tests use a subset of the corpus helpers.
#[path = "support/corpus.rs"]
mod corpus;
#[path = "support/lex_dump.rs"]
mod lex_dump;
#[path = "support/lower_gen.rs"]
mod lower_gen;
#[path = "support/varde_driver.rs"]
mod varde_driver;

use backend_driver::{FUEL, driver, module_bytes, run_parts, rust_text, split_cases};
use corpus::Source;
use lex_dump::source_literal;
use std::path::PathBuf;

fn root() -> PathBuf {
    corpus::root()
}

/// What a comparison of a list of sources found.
#[derive(Default, Debug)]
struct Stats {
    /// Sources Rust compiles to a module (the Varde module is equal).
    modules: usize,
    /// Sources Rust rejects (the Varde diagnostics are equal).
    rejected: usize,
    /// Sources Rust compiles that need a part of V10.6 (`app`, `tjeneste`,
    /// `kompilator`, async): Varde answers "not ported yet" (D125). They
    /// are listed here and fail the test if they do not use such a part.
    pending: Vec<String>,
}

/// The words of the V10.6 parts. A source that Varde cannot compile yet
/// must contain one, as a whole word (not inside another word).
const V10_6_WORDS: [&str; 11] = [
    "app",
    "tjeneste",
    "kompilator",
    "async",
    "await",
    "spawn",
    "@tilstand",
    "service",
    "message",
    "compiler",
    "@state",
];

/// The 24 sources that wait for V10.6 (measured by V10.5.8, D133). The list
/// is a contract: a source that is not here must compile equal to Rust or
/// be rejected equal to Rust. V10.6 empties it.
const PENDING_V10_6: [&str; 24] = [
    "tests/check/ok/app_uses.varde",
    "tests/check/ok/blocking_in_service.varde",
    "tests/check/ok/component.varde",
    "tests/check/ok/event_await.varde",
    "tests/check/ok/service_field_may_block.varde",
    "tests/check/ok/service_messages.varde",
    "tests/check/ok/service_uses.varde",
    "tests/check/ok/teller.varde",
    "tests/check/ok/view_control_flow.varde",
    "tests/check/ok/view_modifiers.varde",
    "tests/parse/ok/app_full.varde",
    "tests/parse/ok/app_view_english.varde",
    "tests/parse/ok/service_english.varde",
    "tests/parse/ok/service_full.varde",
    "tests/parse/ok/teller_target.varde",
    "tests/parse/ok/view_with_control_flow.varde",
    "examples/01_teller.varde",
    "examples/13_capabilities.varde",
    "examples/16_tjeneste.varde",
    "examples/17_komponenter.varde",
    "templates/app/main.varde",
    "spec/block04",
    "spec/block05",
    "spec/block07",
];

/// Whether `word` occurs in `src` and is not part of a longer word.
fn uses_word(src: &str, word: &str) -> bool {
    src.match_indices(word).any(|(at, _)| {
        let before = src[..at].chars().next_back();
        let after = src[at + word.len()..].chars().next();
        let inside = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
        !inside(before) && !inside(after)
    })
}

fn uses_a_v10_6_part(src: &str) -> bool {
    V10_6_WORDS.iter().any(|w| uses_word(src, w))
}

/// Compares the sources, in four parts at a time, and counts what they gave.
/// Equality with Rust is checked inside `run_in_parts`.
fn compare(tag: &str, cases: Vec<(String, String)>) -> Stats {
    let total = cases.len();
    let sources = cases.clone();
    let (printed, pending) = run_parts(tag, cases, true);
    assert_eq!(printed.len(), total, "{tag}: not every source ran");
    for name in &pending {
        let src = &sources.iter().find(|(n, _)| n == name).unwrap().1;
        assert!(
            uses_a_v10_6_part(src),
            "{name}: Varde says 'not ported yet', but the source uses no V10.6 part"
        );
    }
    // Exactly the listed sources wait, no more and no fewer.
    let mut want: Vec<&str> = sources
        .iter()
        .map(|(n, _)| n.as_str())
        .filter(|n| PENDING_V10_6.contains(n))
        .collect();
    let mut got: Vec<&str> = pending.iter().map(String::as_str).collect();
    want.sort_unstable();
    got.sort_unstable();
    assert_eq!(got, want, "{tag}: the sources that wait for V10.6 changed");
    let mut stats = Stats {
        pending,
        ..Stats::default()
    };
    for (name, text) in &printed {
        if stats.pending.contains(name) {
            continue;
        }
        if text.starts_with("ERROR") {
            stats.rejected += 1;
        } else if !module_bytes(text).is_empty() {
            stats.modules += 1;
        } else {
            panic!("{tag}: a case printed neither a module nor an error: {text:?}");
        }
    }
    println!(
        "{tag}: {total} sources: {} modules and {} rejections equal to Rust, {} wait for V10.6: {:?}",
        stats.modules,
        stats.rejected,
        stats.pending.len(),
        stats.pending
    );
    stats
}

fn named(sources: Vec<Source>) -> Vec<(String, String)> {
    sources.into_iter().map(|s| (s.name, s.text)).collect()
}

fn files(dir: &str) -> Vec<(String, String)> {
    named(
        corpus::base()
            .into_iter()
            .chain(corpus::extra())
            .chain(corpus::check_cases())
            .filter(|s| s.name.starts_with(&format!("{dir}/")))
            .collect(),
    )
}

/// Whether Rust compiles the source (on a thread with a big stack: the
/// compiler recurses on deep sources).
fn compiles(src: &str) -> bool {
    let src = src.to_string();
    corpus::big_stack(move || varde_cli::compile(&src).is_ok())
}

/// Programs the generator makes that Rust compiles.
fn generated(seeds: std::ops::Range<u64>) -> Vec<(String, String)> {
    seeds
        .filter_map(|seed| {
            let src = lower_gen::Gen::new(seed).program();
            compiles(&src).then(|| (format!("gen/{seed}"), src))
        })
        .collect()
}

/// Sources made for the backend's limits: large functions, many strings,
/// deep and long expressions, every number width and the limits of
/// constants (plan §5, "genererte kilder").
fn limit_sources() -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = Vec::new();
    let mut add = |name: &str, body: String| found.push((format!("limit/{name}"), body));
    // A function with 400 statements of mixed kinds.
    let mut big = String::from("fn main() {\n    var t = 0\n    var s = \"\"\n");
    for i in 0..400 {
        match i % 4 {
            0 => big.push_str(&format!("    t += {i} * 3 - 1\n")),
            1 => big.push_str(&format!("    s += \"x{i}\"\n")),
            2 => big.push_str(&format!(
                "    if t % {} == 0 {{ t += 1 }} else {{ t -= 1 }}\n",
                i + 2
            )),
            _ => big.push_str(&format!("    let v{i} = t + {i}\n    t = v{i} / 2\n")),
        }
    }
    big.push_str("    print(\"\\(t) \\(s.antall)\")\n}\n");
    add("big_function", big);
    // 300 distinct strings, some with interpolation and non-ASCII text.
    let mut strings = String::from("fn main() {\n    let n = 7\n");
    for i in 0..300 {
        strings.push_str(&format!(
            "    print(\"streng {i} æøå \\(n + {i}) slutt\")\n"
        ));
    }
    strings.push_str("}\n");
    add("many_strings", strings);
    // Nested parentheses 90 deep.
    let mut deep = String::from("fn main() {\n    let x = ");
    for _ in 0..90 {
        deep.push('(');
    }
    deep.push('1');
    for i in 0..90 {
        deep.push_str(&format!(" + {})", i % 7));
    }
    deep.push_str("\n    print(\"\\(x)\")\n}\n");
    add("deep_expression", deep);
    // A chain of 900 terms.
    let mut long = String::from("fn main() {\n    let a = 3\n    let x = a");
    for i in 0..900 {
        long.push_str(if i % 2 == 0 { " + a" } else { " * 1" });
    }
    long.push_str("\n    print(\"\\(x)\")\n}\n");
    add("long_chain", long);
    // Every number width with its limits.
    let mut widths = String::from("fn main() {\n");
    for (ty, lo, hi) in [
        ("Int8", "-128", "127"),
        ("Int16", "-32768", "32767"),
        ("Int32", "-2147483648", "2147483647"),
        ("Int64", "-9223372036854775808", "9223372036854775807"),
        ("UInt8", "0", "255"),
        ("UInt16", "0", "65535"),
        ("UInt32", "0", "4294967295"),
        ("UInt64", "0", "18446744073709551615"),
    ] {
        widths.push_str(&format!(
            "    let lo_{ty}: {ty} = {lo}\n    let hi_{ty}: {ty} = {hi}\n    print(\"{ty} \\(lo_{ty}) \\(hi_{ty}) \\(hi_{ty} / 2) \\(lo_{ty} + 1)\")\n    print(\"{ty} \\(~lo_{ty}) \\(~hi_{ty}) \\(hi_{ty} << 3) \\(lo_{ty} << 1) \\(hi_{ty} >> 2)\")\n"
        ));
    }
    widths.push_str("}\n");
    add("every_width", widths);
    // An operand that always returns leaves a value beneath the `return` (D135).
    add(
        "return_under_operand",
        include_str!("support/return_under_operand.varde").to_string(),
    );
    // The limits of constants and floats.
    add(
        "constant_limits",
        "fn main() {\n    let a = 9223372036854775807\n    let b = -9223372036854775808\n    let c = 0x7fffffffffffffff\n    let d = 0b1111\n    let e = 0o777\n    let f = 1_000_000\n    let g = 1.7976931348623157e308\n    let h = 5e-324\n    let i = 0.1 + 0.2\n    let j = 2.5e10\n    print(\"\\(a) \\(b) \\(c) \\(d) \\(e) \\(f) \\(g) \\(h) \\(i) \\(j)\")\n    print(\"\\(Int(2.9)) \\(Int(-2.9)) \\(Float(7) / 2) \\(1e300 * 1e300) \\(0.0 - 0.0)\")\n}\n".to_string(),
    );
    // 300 functions calling the one before.
    let mut chain = String::from("fn f0(x: Int) -> Int { x + 1 }\n");
    for i in 1..300 {
        chain.push_str(&format!(
            "fn f{i}(x: Int) -> Int {{ f{}(x: x) + {i} }}\n",
            i - 1
        ));
    }
    chain.push_str("fn main() {\n    print(\"\\(f299(x: 1))\")\n}\n");
    add("function_chain", chain);
    // An enum with 120 cases and a `match` with a default.
    let mut cases = String::from("enum E {\n");
    for i in 0..120 {
        cases.push_str(&format!("    c{i}\n"));
    }
    cases.push_str("}\nfn f(e: E) -> Int {\n    match e {\n");
    for i in (0..120).step_by(7) {
        cases.push_str(&format!("        .c{i} => {i}\n"));
    }
    cases.push_str("        _ => -1\n    }\n}\nfn main() {\n    print(\"\\(f(.c0)) \\(f(.c14)) \\(f(.c15))\")\n}\n");
    add("big_enum", cases);
    // A struct with 40 fields and a copy.
    let mut fields = String::from("struct Big {\n");
    for i in 0..40 {
        fields.push_str(&format!("    var f{i}: Int = {i}\n"));
    }
    fields.push_str("}\nfn main() {\n    var b = Big()\n    let c = b\n    b.f39 += 1\n    print(\"\\(b.f39) \\(c.f39) \\(b.f0 + c.f20)\")\n}\n");
    add("big_struct", fields);
    // Nested loops with `break`, `continue` and `defer`.
    add(
        "loops",
        "fn main() {\n    var n = 0\n    for i in 0..<20 {\n        defer { n += 1 }\n        var j = 0\n        while true {\n            j += 1\n            if j > i { break }\n            if j % 3 == 0 { continue }\n            n += j\n        }\n    }\n    print(\"\\(n)\")\n}\n".to_string(),
    );
    // Names with æ, ø and å and a long name.
    add(
        "unicode_names",
        "fn størrelse(blåbær: Int) -> Int {\n    let ærlig = blåbær * 2\n    ærlig + 1\n}\n\nfn main() {\n    let åpen = størrelse(blåbær: 20)\n    print(\"\\(åpen) æøå 名\")\n}\n".to_string(),
    );
    // Many locals, enough to reuse their slots.
    let mut locals = String::from("fn main() {\n    var t = 0\n");
    for i in 0..300 {
        locals.push_str(&format!("    let l{i} = t + {i}\n    t = l{i} % 1000\n"));
    }
    locals.push_str("    print(\"\\(t)\")\n}\n");
    add("many_locals", locals);
    found
}

/// Sources with exactly 49, 50, 51 and 52 type errors: the compiler shows
/// the first 50 and then the count of those it held back (E0126), so the
/// step from 50 to 51 is the one that matters (found by a planted fault in
/// 5.8 that the 10 000 errors of the bomb did not show).
fn error_count_sources() -> Vec<(String, String)> {
    [49, 50, 51, 52]
        .iter()
        .map(|&n| {
            let mut src = String::from("fn main() {\n");
            for i in 0..n {
                src.push_str(&format!("    let a{i}: String = {i}\n"));
            }
            src.push_str("}\n");
            (format!("limit/errors_{n}"), src)
        })
        .collect()
}

/// Counts and groups for the corpus. They can only be raised (plan §5).
const MINIMUM: [(&str, usize); 8] = [
    ("tests/run", 49),
    ("examples", 22),
    ("tests/check/ok", 114),
    ("tests/parse/ok", 110),
    ("tests/parse/err", 295),
    ("tests/check/err", 304),
    ("spec", 11),
    ("templates/app", 1),
];

/// The sources are what the plan says (plan §5). A group that shrinks is
/// a test that was silently dropped.
#[test]
fn backend_corpus_meets_the_minimums() {
    for (group, minimum) in MINIMUM {
        let n = files(group).len();
        assert!(
            n >= minimum,
            "group {group} has {n} sources, fewer than {minimum}"
        );
    }
    let compiled: usize = ["tests/run", "examples"]
        .iter()
        .flat_map(|g| files(g))
        .filter(|(_, s)| compiles(s))
        .count();
    assert!(
        compiled >= 49 + 15,
        "only {compiled} programs of tests/run and examples compile (plan: 49 and 15)"
    );
    assert!(limit_sources().len() >= 10);
    let ok = limit_sources().iter().filter(|(_, s)| compiles(s)).count();
    assert_eq!(
        ok,
        limit_sources().len(),
        "every limit source must compile in Rust"
    );
    assert!(generated(0..240).len() >= 140, "too few generated programs");
}

// ---- Corpus: all groups, Rust against Varde.

/// `tests/run`, the examples and the app template: the programs.
#[test]
#[ignore = "slow: run by `just backend-slow`"]
fn varde_backend_matches_rust_on_corpus_programs() {
    let mut cases = files("tests/run");
    cases.extend(files("examples"));
    cases.extend(files("templates/app"));
    let stats = compare("full_programs", cases);
    assert!(
        stats.modules >= 49 + 15,
        "only {} modules in the program corpus",
        stats.modules
    );
}

/// `tests/parse/ok` and `tests/parse/err`: parse errors and the few that
/// compile.
#[test]
#[ignore = "slow: run by `just backend-slow`"]
fn varde_backend_matches_rust_on_corpus_parse() {
    let mut cases = files("tests/parse/ok");
    cases.extend(files("tests/parse/err"));
    cases.extend(
        corpus::base()
            .into_iter()
            .filter(|s| s.group == "synthetic")
            .map(|s| (s.name, s.text)),
    );
    let stats = compare("full_parse", cases);
    assert!(
        stats.modules + stats.pending.len() >= 6,
        "the 6 parse sources that compile"
    );
    assert!(stats.rejected >= 300, "too few rejected sources");
}

/// `tests/check/ok` and `tests/check/err`: type errors and the sources that
/// compile.
#[test]
#[ignore = "slow: run by `just backend-slow`"]
fn varde_backend_matches_rust_on_corpus_check() {
    let mut cases = files("tests/check/ok");
    cases.extend(files("tests/check/err"));
    let stats = compare("full_check", cases);
    assert!(
        stats.modules + stats.pending.len() >= 12,
        "the 12 check sources that compile (2 programs and 10 units)"
    );
    assert!(stats.modules >= 2, "the 2 programs of tests/check/ok");
    assert!(stats.rejected >= 400, "too few rejected sources");
}

/// The spec, the standard library, the compiler's own files one by one,
/// the stage0 probes and the generated sources.
#[test]
#[ignore = "slow: run by `just backend-slow`"]
fn varde_backend_matches_rust_on_corpus_rest() {
    let mut cases = files("spec");
    cases.extend(files("std"));
    cases.extend(files("compiler"));
    cases.extend(files("tests/stage0"));
    cases.extend(limit_sources());
    cases.extend(error_count_sources());
    cases.extend(generated(0..240));
    let total = cases.len();
    let stats = compare("full_rest", cases);
    assert!(
        stats.modules >= 10 + 140,
        "only {} of {total} sources compile",
        stats.modules
    );
}

/// The list of V10.6 sources is real: every name is a source of the corpus
/// that Rust compiles and that uses a V10.6 part.
#[test]
fn the_v10_6_list_names_real_sources() {
    let mut all: Vec<(String, String)> = Vec::new();
    for dir in [
        "tests/check",
        "tests/parse",
        "examples",
        "templates/app",
        "spec",
    ] {
        all.extend(files(dir));
    }
    for name in PENDING_V10_6 {
        let (_, src) = all
            .iter()
            .find(|(n, _)| n == name)
            .unwrap_or_else(|| panic!("{name} is not a source of the corpus"));
        assert!(compiles(src), "{name}: Rust does not compile it");
        assert!(uses_a_v10_6_part(src), "{name}: no V10.6 part in it");
    }
    assert!(uses_word("app Teller {", "app"));
    assert!(!uses_word("Knapp {", "app"));
    assert!(!uses_word("let message_count = 1", "message"));
}

/// A sample of every group for `just check` (plan §9).
#[test]
fn varde_backend_matches_rust_sample() {
    let mut cases: Vec<(String, String)> = Vec::new();
    for (group, n) in [
        ("examples", 2),
        ("tests/parse/err", 4),
        ("tests/check/err", 4),
        ("tests/check/ok", 2),
        ("spec", 2),
    ] {
        cases.extend(files(group).into_iter().step_by(7).take(n));
    }
    cases.extend(
        limit_sources()
            .into_iter()
            .filter(|(n, _)| n.ends_with("every_width") || n.ends_with("constant_limits")),
    );
    cases.extend(error_count_sources());
    cases.extend(generated(0..3));
    let stats = compare("full_sample", cases);
    assert!(stats.modules >= 3 && stats.rejected >= 10, "{stats:?}");
}

// ---- Determinism.

/// The same sources, compiled twice in one program (once in order, once in
/// reverse), give the same bytes each time, and the bytes are Rust's
/// (plan §7, 5.8). Nothing a compilation leaves behind may change the next.
#[test]
#[ignore = "slow: run by `just backend-slow`"]
fn backend_is_deterministic() {
    let mut base: Vec<(String, String)> =
        files("tests/run").into_iter().step_by(4).take(10).collect();
    base.extend(limit_sources().into_iter().take(3));
    base.extend(generated(0..4));
    let mut cases: Vec<(String, String)> = Vec::new();
    for (n, s) in &base {
        cases.push((format!("fwd/{n}"), s.clone()));
    }
    for (n, s) in base.iter().rev() {
        cases.push((format!("rev/{n}"), s.clone()));
    }
    // A third pass of the first source: after all the others.
    cases.push((format!("again/{}", base[0].0), base[0].1.clone()));
    let (main, expected) = driver(&cases);
    let actual = varde_driver::run("full_determinism", &main, FUEL);
    let a = split_cases(&actual);
    let e = split_cases(&expected);
    assert_eq!(a.len(), cases.len());
    for ((name, got), (_, want)) in a.iter().zip(&e) {
        assert_eq!(got, want, "{name}: not the bytes Rust makes");
    }
    for (n, _) in &base {
        let fwd = &a.iter().find(|(m, _)| *m == format!("fwd/{n}")).unwrap().1;
        let rev = &a.iter().find(|(m, _)| *m == format!("rev/{n}")).unwrap().1;
        assert_eq!(fwd, rev, "{n}: another order gave another module");
        assert!(!module_bytes(fwd).is_empty(), "{n}: no module");
    }
    let again = &a.last().unwrap().1;
    assert_eq!(
        again,
        &a.iter()
            .find(|(m, _)| *m == format!("fwd/{}", base[0].0))
            .unwrap()
            .1
    );
    println!("{} sources compiled in both orders, equal", base.len());
}

// ---- The compiler compiles itself.

/// The package of `compiler/*.varde` and a `main` as one source, as
/// `varde build` joins a package (D131: the unit is built apart).
fn compiler_package_source() -> String {
    let dir = std::env::temp_dir().join(format!("varde-full-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp package");
    for entry in std::fs::read_dir(root().join("compiler")).expect("compiler/") {
        let path = entry.expect("entry").path();
        if path.extension().is_some_and(|e| e == "varde") {
            std::fs::copy(&path, dir.join(path.file_name().unwrap())).expect("copy");
        }
    }
    std::fs::write(
        dir.join("zz_main.varde"),
        "fn main() {\n    print(\"the compiler\")\n}\n",
    )
    .expect("main");
    let package = varde_cli::package::load(&dir).expect("the package loads");
    std::fs::remove_dir_all(&dir).ok();
    package.source
}

/// Plan §7, 5.8: the Varde compiler lowers and encodes its own package,
/// and the module is the one Rust makes, byte for byte. This is what
/// V10.7 builds on (stage1 is what Rust makes from this source; stage2 is
/// what the Varde compiler makes from it).
#[test]
#[ignore = "slow: run by `just backend-slow`"]
fn varde_backend_compiles_the_compiler_itself() {
    let source = compiler_package_source();
    let lines = source.lines().count();
    assert!(lines >= 28_000, "the compiler package has {lines} lines");
    let (main, expected) = driver(&[("compiler".to_string(), source)]);
    let started = std::time::Instant::now();
    let actual = varde_driver::run("full_itself", &main, FUEL);
    println!(
        "the compiler ({lines} lines) compiled by itself in {:.0} s",
        started.elapsed().as_secs_f64()
    );
    let a = split_cases(&actual);
    let e = split_cases(&expected);
    assert_eq!(a.len(), 1);
    assert!(
        e[0].1.starts_with("W "),
        "Rust must compile the package: {}",
        e[0].1.lines().next().unwrap_or("")
    );
    assert_eq!(
        a[0].1.lines().next(),
        e[0].1.lines().next(),
        "the Varde compiler gave: {}",
        a[0].1.lines().take(3).collect::<Vec<_>>().join("\n")
    );
    assert!(a[0].1 == e[0].1, "the module is not the one Rust makes");
}

// ---- Differential fuzz.

/// The sources the mutants start from: programs Rust compiles, small
/// enough for each edit to lex again.
fn fuzz_sources() -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = Vec::new();
    for (n, t) in files("tests/run")
        .into_iter()
        .chain(files("examples"))
        .chain(files("tests/check/ok"))
        .chain(generated(0..60))
    {
        if t.len() <= 4096 && !V10_6_WORDS.iter().any(|w| t.contains(w)) && compiles(&t) {
            found.push((n, t));
        }
    }
    found
}

fn unhex(text: &str) -> String {
    let bytes: Vec<u8> = (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect();
    String::from_utf8(bytes).expect("a mutant is UTF-8")
}

/// Seeds per generator program. Every mutant lexes and parses its source,
/// and the runtime does not reuse freed blocks over 512 bytes (D130,
/// `docs/STUBS.md`), so one program makes only a few hundred before it has
/// used the 4 GiB of wasm32.
const SEEDS_PER_RUN: usize = 400;

/// The mutants of `seeds`, made by `compiler/fuzz.varde` (the type
/// mutants of V10.4.8) and kept when they parse.
fn mutants(tag: &str, seeds: std::ops::Range<usize>) -> Vec<(String, String)> {
    let sources = fuzz_sources();
    let mut found = Vec::new();
    let mut start = seeds.start;
    while start < seeds.end {
        let end = (start + SEEDS_PER_RUN).min(seeds.end);
        let mut main = String::from(
            "// SPDX-License-Identifier: LicenseRef-VTL-1.0\nfn main() {\n    let pieces = fuzz_pieces()\n    let keywords = fuzz_keywords()\n    let sources = [\n",
        );
        for (_, text) in &sources {
            main.push_str(&format!("        {},\n", source_literal(text)));
        }
        main.push_str(&format!(
            "    ]\n    var seed = {start}\n    while seed < {end} {{\n        let mutant = fuzz_type_mutant(sources[seed % sources.antall], seed, pieces, keywords)\n        if parse_source(mutant).errors.antall == 0 {{\n            print(\"MUTANT \\(seed) \\(hex(mutant))\")\n        }}\n        seed += 1\n    }}\n}}\n"
        ));
        let out = varde_driver::run(&format!("{tag}_{start}"), &main, FUEL);
        found.extend(
            out.lines()
                .filter_map(|l| l.strip_prefix("MUTANT "))
                .map(|r| {
                    let (seed, hex) = r.split_once(' ').unwrap_or((r, ""));
                    (format!("mutant/{seed}"), unhex(hex))
                }),
        );
        start = end;
    }
    found
}

/// Mutants of the corpus: each parses, and Rust and Varde give the same
/// module or the same diagnostics. Returns how many compiled.
fn fuzz(tag: &str, seeds: std::ops::Range<usize>) -> Stats {
    let cases = mutants(&format!("{tag}_gen"), seeds.clone());
    let mut stats = Stats::default();
    // Sixty sources per program and part: the same memory limit as above.
    for (i, chunk) in cases.chunks(240).enumerate() {
        let part = compare(&format!("{tag}_{i}_"), chunk.to_vec());
        stats.modules += part.modules;
        stats.rejected += part.rejected;
        stats.pending.extend(part.pending);
    }
    assert!(
        stats.pending.is_empty(),
        "{tag}: no mutant uses a V10.6 part: {:?}",
        stats.pending
    );
    stats
}

const FUZZ_PARTS: usize = 4;
const FUZZ_SEEDS: usize = 3_500;
/// The plan's minimum (§5): at least 1 000 mutants compiled to modules.
const FUZZ_COMPILED: usize = 1_000;

fn fuzz_part(k: usize) {
    let start = 20_000 + k * FUZZ_SEEDS;
    let stats = fuzz(&format!("full_fuzz{k}"), start..start + FUZZ_SEEDS);
    assert!(
        stats.modules * FUZZ_PARTS >= FUZZ_COMPILED,
        "part {k}: only {} mutants compile",
        stats.modules
    );
    assert!(
        stats.rejected * 10 >= stats.modules,
        "part {k}: too few mutants are rejected, so the fuzz tests little"
    );
}

#[test]
#[ignore = "slow: run by `just backend-slow`"]
fn backend_differential_fuzz_matches_rust_0() {
    fuzz_part(0);
}

#[test]
#[ignore = "slow: run by `just backend-slow`"]
fn backend_differential_fuzz_matches_rust_1() {
    fuzz_part(1);
}

#[test]
#[ignore = "slow: run by `just backend-slow`"]
fn backend_differential_fuzz_matches_rust_2() {
    fuzz_part(2);
}

#[test]
#[ignore = "slow: run by `just backend-slow`"]
fn backend_differential_fuzz_matches_rust_3() {
    fuzz_part(3);
}

/// A fixed sample of the fuzz for `just check`.
#[test]
fn backend_differential_fuzz_sample_matches_rust() {
    let stats = fuzz("full_fuzz_sample", 1..81);
    assert!(stats.modules >= 5 && stats.rejected >= 20, "{stats:?}");
}

// ---- Bombs and the stack.

/// Sources at the limits and far beyond them: 10 000 functions, locals and
/// enum cases, 10 000 errors, nesting and expressions at the largest size
/// the parser lets through (D121), and a long literal.
fn bombs() -> Vec<(String, String)> {
    let functions: String = std::iter::once("fn f0(x: Int) -> Int { x }\n".to_string())
        .chain((1..10_000).map(|i| format!("fn f{i}(x: Int) -> Int {{ f{}(x: x) + 1 }}\n", i - 1)))
        .chain(std::iter::once(
            "fn main() {\n    print(\"\\(f9999(x: 1))\")\n}\n".to_string(),
        ))
        .collect();
    let locals: String = std::iter::once("fn main() {\n    let a0 = 0\n".to_string())
        .chain((1..10_000).map(|i| format!("    let a{i} = a{} + 1\n", i - 1)))
        .chain(std::iter::once("    print(\"\\(a9999)\")\n}\n".to_string()))
        .collect();
    let enum_cases: String = std::iter::once("enum E {\n".to_string())
        .chain((0..10_000).map(|i| format!("    c{i}\n")))
        .chain(std::iter::once(
            "}\nfn f(e: E) -> Int {\n    match e {\n        .c0 => 0\n        .c9999 => 1\n        _ => 2\n    }\n}\nfn main() {\n    print(\"\\(f(.c9999))\")\n}\n"
                .to_string(),
        ))
        .collect();
    let errors: String = std::iter::once("fn main() {\n".to_string())
        .chain((0..10_000).map(|i| format!("    let a{i}: String = {i}\n")))
        .chain(std::iter::once("}\n".to_string()))
        .collect();
    let blocks = |n: usize| {
        let mut s = String::from("fn main() {\n");
        for _ in 0..n {
            s.push_str("if true {\n");
        }
        s.push_str("print(\"in\")\n");
        for _ in 0..n {
            s.push_str("}\n");
        }
        s.push_str("}\n");
        s
    };
    let parens = |n: usize| {
        format!(
            "fn main() {{\n    let x = {}1{}\n    print(\"\\(x)\")\n}}\n",
            "(".repeat(n),
            ")".repeat(n)
        )
    };
    let height = |n: usize| {
        format!(
            "fn main() {{\n    let a = 1\n    let x = a{}\n    print(\"\\(x)\")\n}}\n",
            " + a".repeat(n)
        )
    };
    let text = format!(
        "fn main() {{\n    print(\"{}\")\n}}\n",
        "abc æøå ".repeat(10_000)
    );
    // The largest nesting and the longest expression the parser lets
    // through, and one more of each (a parse error in both compilers).
    let most_blocks = largest(|n| compiles(&blocks(n)));
    let most_parens = largest(|n| compiles(&parens(n)));
    vec![
        ("bomb/functions_10000".to_string(), functions),
        ("bomb/locals_10000".to_string(), locals),
        ("bomb/cases_10000".to_string(), enum_cases),
        ("bomb/errors_10000".to_string(), errors),
        (format!("bomb/blocks_{most_blocks}"), blocks(most_blocks)),
        (
            format!("bomb/blocks_{}", most_blocks + 1),
            blocks(most_blocks + 1),
        ),
        (format!("bomb/parens_{most_parens}"), parens(most_parens)),
        (
            format!("bomb/parens_{}", most_parens + 1),
            parens(most_parens + 1),
        ),
        ("bomb/height_990".to_string(), height(990)),
        ("bomb/text_80000".to_string(), text),
    ]
}

/// The largest `n` up to 400 for which `ok(n)` holds, with `ok(1)`.
fn largest(ok: impl Fn(usize) -> bool) -> usize {
    assert!(ok(1));
    (2..400).take_while(|&n| ok(n)).last().unwrap_or(1)
}

/// Plan §7, 5.8: the large bombs give no trap and Rust's answer.
#[test]
#[ignore = "slow: run by `just backend-slow`"]
fn backend_survives_bombs() {
    let cases = bombs();
    let n = cases.len();
    let stats = compare("full_bombs", cases);
    assert_eq!(
        stats.rejected, 3,
        "the 10 000 errors and the two sources one step past the limits"
    );
    assert_eq!(stats.modules, n - 3);
}

/// Frames the stack test leaves to the compiler: the engine has
/// `MAX_FRAMES` = 10 000, and the budget is half of them (as V10.3, V10.4).
const FRAMES_LEFT: usize = 5_000;

/// The bombs with depth and height, each compiled under a helper recursion
/// of `burn` frames, against Rust's text.
fn stack_run(tag: &str, burn: usize) -> std::thread::Result<()> {
    let tag = tag.to_string();
    std::panic::catch_unwind(move || {
        let cases: Vec<(String, String)> = bombs()
            .into_iter()
            .filter(|(n, _)| n.contains("blocks") || n.contains("parens") || n.contains("height"))
            .collect();
        let mut main = format!(
            "// SPDX-License-Identifier: LicenseRef-VTL-1.0\n{}fn burn(n: Int, src: String) {{\n    if n == 0 {{\n        match compile_source(src) {{\n            .ok(bytes) => print_wasm(bytes)\n            .feil(text) => print(\"ERROR \\(text)\")\n        }}\n    }} else {{\n        burn(n - 1, src)\n    }}\n}}\n\n",
            backend_driver::PRINT_WASM
        );
        let mut expected = String::new();
        let mut calls = String::new();
        for (i, (name, src)) in cases.iter().enumerate() {
            main.push_str(&format!(
                "fn case{i}() {{\n    print(\"FILE {name}\")\n    burn({burn}, {})\n}}\n\n",
                source_literal(src)
            ));
            calls.push_str(&format!("    case{i}()\n"));
            expected.push_str(&format!("FILE {name}\n{}", rust_text(src)));
        }
        main.push_str(&format!("fn main() {{\n{calls}}}\n"));
        let actual = varde_driver::run(&tag, &main, FUEL);
        assert!(actual == expected, "{tag}: the output differs from Rust's");
        println!("{tag}: {} bombs equal under {burn} frames", cases.len());
    })
}

/// Plan §7, 5.8: with all but `FRAMES_LEFT` frames used by a helper
/// recursion, the deep bombs still compile to Rust's module. A control run
/// that leaves 50 frames must trap, which shows that the helper frames are
/// real. The frames the compiler needs are measured in
/// `backend_stack_need_is_measured`.
#[test]
#[ignore = "slow: run by `just backend-slow`"]
fn backend_stack_use_is_within_budget() {
    // `main`, `caseN`, `burn`'s first call and `compile_source` take a frame each.
    let burn = 10_000 - FRAMES_LEFT - 4;
    if let Err(e) = stack_run("full_stack", burn) {
        std::panic::resume_unwind(e);
    }
    let control = stack_run("full_stack_control", 10_000 - 50)
        .expect_err("the control run with 50 frames left did not trap");
    let message = control
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| control.downcast_ref::<&str>().map(|m| m.to_string()))
        .unwrap_or_default();
    assert!(
        message.contains("call stack exhausted"),
        "the control run failed for another reason: {message}"
    );
}

/// The frames the bombs need, found by bisection; below the budget means
/// the margin is real.
#[test]
#[ignore = "slow: run by `just backend-slow`"]
fn backend_stack_need_is_measured() {
    let (mut low, mut high) = (50, FRAMES_LEFT);
    while low + 1 < high {
        let middle = (low + high) / 2;
        if stack_run("full_stack_probe", 10_000 - middle - 4).is_ok() {
            high = middle;
        } else {
            low = middle;
        }
    }
    println!("the bombs need {high} frames of the {FRAMES_LEFT} allowed");
    assert!(
        high < FRAMES_LEFT,
        "no budget below {FRAMES_LEFT} frames passed"
    );
}
