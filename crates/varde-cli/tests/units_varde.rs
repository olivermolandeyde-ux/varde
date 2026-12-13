// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V10.6: the units of a file (`app`, `tjeneste`, `kompilator`) and async,
//! Rust against the Varde backend (plan v10.6 §4).
//!
//! The sources are `tests/units/*.varde` (taken from the sources the Rust
//! tests run), the examples, the app template and the files of
//! `tests/check` and `tests/parse` that have a unit or async. Each source
//! is built once with no unit chosen and once per unit it declares, as
//! `name#Unit`. Rust's `compile_unit` and the Varde `compile_unit_source`
//! must give the same module, byte for byte, or the same diagnostics.
//!
//! V10.6 is done: no case may answer "not ported yet" any more. (While it was
//! being ported, a ratchet `MAX_PENDING` went from 49 to 0.)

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

use backend_driver::{FUEL, run_parts_with, rust_text_unit, split_unit};
use lex_dump::source_literal;
use std::path::PathBuf;

fn root() -> PathBuf {
    corpus::root()
}

/// The units a source declares: `app Name`, `tjeneste Name` and so on.
fn units_of(src: &str) -> Vec<String> {
    let mut names = Vec::new();
    for line in src.lines() {
        let mut words = line.split_whitespace();
        if let (Some(kind), Some(name)) = (words.next(), words.next())
            && matches!(
                kind,
                "app" | "tjeneste" | "kompilator" | "compiler" | "service"
            )
        {
            let name: String = name
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            if !name.is_empty() && !names.contains(&name) {
                names.push(name);
            }
        }
    }
    names
}

fn uses_unit_or_async(src: &str) -> bool {
    !units_of(src).is_empty()
        || ["async", "await", "spawn"]
            .iter()
            .any(|w| backend_driver::uses_word(src, w))
}

fn read_dir(dir: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let Ok(entries) = std::fs::read_dir(root().join(dir)) else {
        return found;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.extension().is_some_and(|x| x == "varde") {
            let text = std::fs::read_to_string(&p).unwrap();
            found.push((
                format!("{dir}/{}", p.file_name().unwrap().to_string_lossy()),
                text,
            ));
        }
    }
    found.sort();
    found
}

/// Every source with a unit or async, once with no unit chosen and once per
/// unit.
fn unit_cases() -> Vec<(String, String)> {
    let mut files = read_dir("tests/units");
    files.extend(read_dir("examples"));
    files.extend(read_dir("templates/app"));
    files.extend(read_dir("tests/check/ok"));
    files.extend(read_dir("tests/parse/ok"));
    let mut cases = Vec::new();
    for (name, src) in files {
        if !uses_unit_or_async(&src) {
            continue;
        }
        cases.push((name.clone(), src.clone()));
        let units = units_of(&src);
        if units.len() > 1 || src.contains("fn main") {
            for u in &units {
                cases.push((format!("{name}#{u}"), src.clone()));
            }
        }
        if src.contains("fn main") && !units.is_empty() {
            cases.push((format!("{name}#main"), src.clone()));
        }
    }
    cases
}

fn rust_makes_a_module(name: &str, src: &str) -> bool {
    let (_, unit) = split_unit(name);
    !rust_text_unit(src, unit).starts_with("ERROR")
}

/// The corpus is what the plan says, and most of it compiles in Rust.
#[test]
fn the_unit_corpus_is_what_the_plan_says() {
    let cases = unit_cases();
    let files = read_dir("tests/units").len();
    assert!(files >= 38, "tests/units has {files} files, plan: 38");
    assert!(cases.len() >= 60, "only {} unit cases", cases.len());
    let modules = cases
        .iter()
        .filter(|(n, s)| rust_makes_a_module(n, s))
        .count();
    println!(
        "{} unit cases, {modules} of them compile in Rust",
        cases.len()
    );
    assert!(modules >= 40, "only {modules} cases compile in Rust");
}

/// A sample for `just check`.
#[test]
fn varde_backend_matches_rust_on_a_sample_of_units() {
    let cases: Vec<(String, String)> = unit_cases().into_iter().step_by(11).take(6).collect();
    let (printed, pending) = run_parts_with("units_sample", cases, false, false);
    println!("units sample: {} cases", printed.len());
    assert!(pending.is_empty(), "{pending:?}");
}

#[test]
#[ignore = "slow: run by `just backend-slow`"]
fn varde_backend_matches_rust_on_units() {
    let cases = unit_cases();
    let total = cases.len();
    let (printed, pending) = run_parts_with("units", cases, false, false);
    assert_eq!(printed.len(), total);
    let rejected = printed
        .iter()
        .filter(|(n, t)| t.starts_with("ERROR") && !pending.contains(n))
        .count();
    let modules = printed.len() - rejected - pending.len();
    println!(
        "units: {total} cases: {modules} modules and {rejected} rejections equal to Rust, {} wait for V10.6",
        pending.len()
    );
    assert!(
        pending.is_empty(),
        "{} cases still wait for V10.6: {pending:?}",
        pending.len()
    );
}

// ----- the shape of `Kompileringsresultat` (D136) -----

/// The declarations `compiler_unit.rs` uses as near misses of the enum the
/// `kompilator` unit must return.
const NEAR_MISSES: [(&str, &str, &str); 7] = [
    (
        "wrong_name",
        "enum Resultat {\n    ok([UInt8])\n    feil(String)\n}\n",
        "Resultat",
    ),
    (
        "extra_case",
        "enum Kompileringsresultat {\n    ok([UInt8])\n    feil(String)\n    avbrutt\n}\n",
        "Kompileringsresultat",
    ),
    (
        "missing_case",
        "enum Kompileringsresultat {\n    ok([UInt8])\n}\n",
        "Kompileringsresultat",
    ),
    (
        "wrong_ok_payload",
        "enum Kompileringsresultat {\n    ok(String)\n    feil(String)\n}\n",
        "Kompileringsresultat",
    ),
    (
        "wrong_feil_payload",
        "enum Kompileringsresultat {\n    ok([UInt8])\n    feil(Int)\n}\n",
        "Kompileringsresultat",
    ),
    (
        "two_ok_fields",
        "enum Kompileringsresultat {\n    ok([UInt8], Int)\n    feil(String)\n}\n",
        "Kompileringsresultat",
    ),
    (
        "renamed_case",
        "enum Kompileringsresultat {\n    suksess([UInt8])\n    feil(String)\n}\n",
        "Kompileringsresultat",
    ),
];

/// D136: a `kompilator` unit whose result enum is not the required shape
/// is rejected by the Varde compiler with the diagnostic Rust gives (the
/// Rust side of this is `a_user_enum_that_is_not_the_required_shape_is_rejected`
/// in `compiler_unit.rs`), and the correct shape is built.
#[test]
fn the_varde_compiler_rejects_a_wrong_compiler_result_like_rust() {
    let mut cases = Vec::new();
    for (what, decl, name) in NEAR_MISSES {
        let body = match what {
            "missing_case" => format!("{name}.ok(kilde.bytes)"),
            "wrong_feil_payload" => format!("{name}.feil(1)"),
            _ => format!("{name}.feil(\"x\")"),
        };
        let src = format!(
            "{decl}\nkompilator Ekko {{\n    fn kompilere(kilde: String) -> {name} {{\n        return {body}\n    }}\n}}\n"
        );
        cases.push((format!("nearmiss/{what}#Ekko"), src));
    }
    cases.push((
        "nearmiss/generic#Ekko".to_string(),
        "enum Kompileringsresultat<T> {\n    ok([UInt8])\n    feil(String)\n}\n\nkompilator Ekko {\n    fn kompilere(kilde: String) -> Kompileringsresultat<Int> {\n        return Kompileringsresultat.feil(\"x\")\n    }\n}\n".to_string(),
    ));
    cases.push((
        "nearmiss/prelude_result#Ekko".to_string(),
        "kompilator Ekko {\n    fn kompilere(kilde: String) -> Result<[UInt8], String> {\n        Result.ok(kilde.bytes)\n    }\n}\n".to_string(),
    ));
    cases.push((
        "nearmiss/right_shape#Ekko".to_string(),
        "enum Kompileringsresultat {\n    ok([UInt8])\n    feil(String)\n}\n\nkompilator Ekko {\n    fn kompilere(kilde: String) -> Kompileringsresultat {\n        return Kompileringsresultat.ok(kilde.bytes)\n    }\n}\n".to_string(),
    ));
    let (printed, pending) = run_parts_with("shape", cases, false, false);
    assert!(pending.is_empty(), "{pending:?}");
    for (name, text) in &printed {
        if name.ends_with("right_shape#Ekko") {
            assert!(text.starts_with("W "), "the right shape is built: {text}");
        } else {
            assert!(
                text.starts_with("ERROR"),
                "{name}: the near miss was accepted"
            );
        }
        if name.contains("/wrong_")
            || name.contains("/extra_")
            || name.contains("/missing_")
            || name.contains("/two_")
            || name.contains("/renamed_")
        {
            assert!(
                text.contains("enum Kompileringsresultat { ok([UInt8]) feil(String) }"),
                "{name}: not rejected by the ABI check: {text}"
            );
        }
    }
}

// ----- fuzz of unit sources -----

/// The unit sources the mutants are made from: every file of `tests/units`
/// and the examples that declare a unit.
fn fuzz_unit_sources() -> Vec<String> {
    let mut files = read_dir("tests/units");
    files.extend(read_dir("examples"));
    files
        .into_iter()
        .filter(|(_, src)| !units_of(src).is_empty())
        .map(|(_, src)| src)
        .collect()
}

fn unhex(text: &str) -> String {
    let bytes: Vec<u8> = (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect();
    String::from_utf8(bytes).expect("a mutant is UTF-8")
}

/// Seeds per generator program (the memory limit of D130, as in
/// `backend_full_varde.rs`).
const SEEDS_PER_RUN: usize = 400;

/// The mutants of `seeds` that parse, made by `compiler/fuzz.varde`.
fn unit_mutants(tag: &str, seeds: std::ops::Range<usize>) -> Vec<(String, String)> {
    let sources = fuzz_unit_sources();
    let mut found = Vec::new();
    let mut start = seeds.start;
    while start < seeds.end {
        let end = (start + SEEDS_PER_RUN).min(seeds.end);
        let mut main = String::from(
            "// SPDX-License-Identifier: LicenseRef-VTL-1.0\nfn main() {\n    let pieces = fuzz_pieces()\n    let keywords = fuzz_keywords()\n    let sources = [\n",
        );
        for text in &sources {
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

/// Mutants of the unit sources, each built with no unit chosen and once per
/// unit it still declares: Rust and Varde give the same module or the same
/// diagnostics.
fn fuzz_units(tag: &str, seeds: std::ops::Range<usize>) -> (usize, usize) {
    let mut cases = Vec::new();
    for (name, src) in unit_mutants(&format!("{tag}_gen"), seeds) {
        cases.push((name.clone(), src.clone()));
        for u in units_of(&src) {
            cases.push((format!("{name}#{u}"), src.clone()));
        }
    }
    let (mut modules, mut rejected) = (0, 0);
    // Sixty cases per program and part: the same memory limit as above.
    for (i, chunk) in cases.chunks(240).enumerate() {
        let (printed, pending) =
            run_parts_with(&format!("{tag}_{i}_"), chunk.to_vec(), false, false);
        assert!(pending.is_empty(), "{tag}: {pending:?}");
        for (_, text) in &printed {
            if text.starts_with("ERROR") {
                rejected += 1;
            } else {
                modules += 1;
            }
        }
    }
    println!(
        "{tag}: {} cases: {modules} modules, {rejected} rejections, all equal to Rust",
        cases.len()
    );
    (modules, rejected)
}

/// A fixed sample for `just check`.
#[test]
fn unit_fuzz_sample_matches_rust() {
    let (modules, rejected) = fuzz_units("unit_fuzz_sample", 1..81);
    assert!(modules >= 5 && rejected >= 20, "{modules} {rejected}");
}

const UNIT_FUZZ_PARTS: usize = 4;
const UNIT_FUZZ_SEEDS: usize = 2_400;
/// At least 500 mutants of unit sources compiled to modules, over all parts.
const UNIT_FUZZ_COMPILED: usize = 500;

fn unit_fuzz_part(k: usize) {
    let start = 30_000 + k * UNIT_FUZZ_SEEDS;
    let (modules, rejected) = fuzz_units(&format!("unit_fuzz{k}"), start..start + UNIT_FUZZ_SEEDS);
    assert!(
        modules * UNIT_FUZZ_PARTS >= UNIT_FUZZ_COMPILED,
        "part {k}: only {modules} mutants compile"
    );
    assert!(
        rejected * 10 >= modules,
        "part {k}: too few mutants are rejected"
    );
}

#[test]
#[ignore = "slow: run by `just backend-slow`"]
fn unit_fuzz_matches_rust_0() {
    unit_fuzz_part(0);
}

#[test]
#[ignore = "slow: run by `just backend-slow`"]
fn unit_fuzz_matches_rust_1() {
    unit_fuzz_part(1);
}

#[test]
#[ignore = "slow: run by `just backend-slow`"]
fn unit_fuzz_matches_rust_2() {
    unit_fuzz_part(2);
}

#[test]
#[ignore = "slow: run by `just backend-slow`"]
fn unit_fuzz_matches_rust_3() {
    unit_fuzz_part(3);
}
