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
//! While V10.6 is being ported, a source Rust compiles may still get "not
//! ported yet" from Varde (and must then use a V10.6 part); `MAX_PENDING`
//! only goes down, and is 0 when V10.6 is done.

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

use backend_driver::{run_parts_with, rust_text_unit, split_unit, uses_a_v10_6_part};
use std::path::PathBuf;

/// The number of cases that may still wait for V10.6 (plan §5). V10.6.7
/// makes it 0.
const MAX_PENDING: usize = 35;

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
    let (printed, pending) = run_parts_with("units_sample", cases.clone(), true, true);
    println!(
        "units sample: {} cases, {} pending",
        printed.len(),
        pending.len()
    );
    for name in &pending {
        let src = &cases.iter().find(|(n, _)| n == name).unwrap().1;
        assert!(uses_a_v10_6_part(src), "{name}: pending, but no V10.6 part");
    }
}

#[test]
#[ignore = "slow: run by `just backend-slow`"]
fn varde_backend_matches_rust_on_units() {
    let cases = unit_cases();
    let total = cases.len();
    let (printed, pending) = run_parts_with("units", cases.clone(), true, true);
    assert_eq!(printed.len(), total);
    for name in &pending {
        let src = &cases.iter().find(|(n, _)| n == name).unwrap().1;
        assert!(uses_a_v10_6_part(src), "{name}: pending, but no V10.6 part");
    }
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
        pending.len() <= MAX_PENDING,
        "{} cases wait for V10.6, at most {MAX_PENDING} may",
        pending.len()
    );
}
