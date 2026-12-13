// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V10.7: the bootstrap chain stage0 → stage1 → stage2 → stage3.
//!
//! Stage1 is the unit `VardeKompilator` (`compiler/*.varde` and
//! `selfhost/unit.varde`) built by the Rust compiler (stage0). Stage2 is what
//! stage1 makes of the same package when it runs on `varde-wasm` through the
//! V9 memory ABI, and stage3 is what stage2 makes of it. Nothing after
//! stage1 calls the Rust compiler.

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

use std::path::{Path, PathBuf};

use backend_driver::diagnostic_lines;
use varde_cli::bootstrap::{CompilerUnit, Harness};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// V10.7.1 and V10.7.2: the whole chain, then the corpus on stage3. Stage1 is built by Rust; stage2 is what
/// stage1 makes of the compiler package (about 7 minutes on `varde-wasm`),
/// and stage3 what stage2 makes of it. Stage2 and stage3 must be the same
/// bytes, and so must stage1 and stage2, because the Varde compiler gives
/// the module Rust gives (V10.5, V10.6).
#[test]
#[ignore = "slow: run by `just bootstrap`"]
fn the_bootstrap_chain() {
    let work = Work(std::env::temp_dir().join(format!("varde-chain-{}", std::process::id())));
    let harness = Harness::for_repo(&root(), &work.0).expect("the package is assembled");
    // `bootstrap` itself fails when stage1, stage2 and stage3 are not the
    // same bytes (D140); the checks below say it again in the test's terms.
    let report = harness.bootstrap().expect("the bootstrap runs");
    for (a, secs) in report.stages.iter().zip(&report.seconds) {
        println!("{}: {} bytes, {secs:.0} s", a.stage.name(), a.bytes);
    }
    println!(
        "memory pages when making stage2 and stage3: {:?}",
        report.pages
    );
    assert_eq!(report.stages.len(), 3);
    let stage2 = std::fs::read(&report.stages[1].path).unwrap();
    let stage3 = std::fs::read(&report.stages[2].path).unwrap();
    assert_eq!(stage2, stage3, "stage2 and stage3 differ");
    assert!(
        report.stage1_equals_stage2,
        "the module Varde makes is not the one Rust makes"
    );
    stage3_compiles_the_corpus(&stage3);
}

/// The work directory of a run, removed when the run ends, also when it
/// fails.
struct Work(PathBuf);

impl Drop for Work {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

/// The corpus phase alone, on stage1 (the same bytes as stage2 and stage3
/// when the chain holds): about 3 minutes instead of 18, for working on
/// the corpus or its checks. `just bootstrap` runs the whole chain.
#[test]
#[ignore = "slow: the corpus phase of `just bootstrap`, on stage1 only"]
fn the_corpus_on_stage1() {
    let work = Work(std::env::temp_dir().join(format!("varde-stage1-{}", std::process::id())));
    let harness = Harness::for_repo(&root(), &work.0).expect("the package is assembled");
    let stage1 = harness.build_stage1().expect("stage0 builds stage1");
    stage3_compiles_the_corpus(&std::fs::read(&stage1.path).unwrap());
}

fn varde_files(dir: &str) -> Vec<(String, String)> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(root().join(dir))
        .unwrap_or_else(|e| panic!("{dir}: {e}"))
        .map(|e| e.expect("entry").path())
        .filter(|p| p.extension().is_some_and(|e| e == "varde"))
        .collect();
    paths.sort();
    paths
        .into_iter()
        .map(|p| {
            let name = format!("{dir}/{}", p.file_name().unwrap().to_string_lossy());
            (name, std::fs::read_to_string(&p).expect("source"))
        })
        .collect()
}

/// V10.7.2 (the acceptance of V10): the compiler that Rust has never seen
/// compiles the programs of `tests/run` and the examples to the module Rust
/// makes (which runs with the expected output and leaves nothing alive),
/// reports every error of the negative corpora as Rust does, refuses what
/// the ABI refuses, and leaks nothing from one compilation to the next.
fn stage3_compiles_the_corpus(stage3: &[u8]) {
    let mut unit = CompilerUnit::load(stage3, u64::MAX).expect("stage3 loads");
    let mut failures: Vec<String> = Vec::new();
    let (mut modules, mut rejections) = (0, 0);
    let positives: Vec<(String, String)> = varde_files("tests/run")
        .into_iter()
        .chain(varde_files("examples"))
        // Apps, services, compiler units and async: with no unit named,
        // Rust builds the one unit of a file or says there are several.
        .chain(varde_files("tests/units"))
        .collect();
    let negatives: Vec<(String, String)> = varde_files("tests/check/err")
        .into_iter()
        .chain(varde_files("tests/parse/err"))
        .collect();
    // The sizes measured in V10.7: a corpus that shrinks is an error, one
    // that grows raises these on purpose.
    assert!(
        positives.len() >= 49 + 22 + 40 && negatives.len() >= 599,
        "the corpora changed size ({} and {})",
        positives.len(),
        negatives.len()
    );
    // Heap blocks alive after a compilation: the input buffer (allocated
    // once and kept) and the result or the diagnostics. The unit frees the
    // earlier result at the next call, so the number is exactly 2 after
    // every compilation, ok or rejected (D141). One that grows is a leak.
    let mut live_after: [Option<i32>; 2] = [None, None];
    for (name, src) in positives.iter().chain(&negatives) {
        let run = unit.compile(src.as_bytes()).expect("stage3 runs");
        if let Some(slot) = live_after.get_mut(run.status as usize) {
            slot.get_or_insert(run.live);
            if run.live != 2 {
                failures.push(format!(
                    "{name}: {} blocks alive after status {}, not 2",
                    run.live, run.status
                ));
            }
        }
        match varde_cli::compile(src) {
            Ok(want) => {
                modules += 1;
                if run.status != 0 || run.result != want {
                    failures.push(format!(
                        "{name}: not the module Rust makes (status {})",
                        run.status
                    ));
                    continue;
                }
                // The expected output of the programs that have one.
                let expected =
                    std::fs::read_to_string(root().join(name).with_extension("expected"));
                if let Ok(expected) = expected {
                    match varde_host_mock::run(&run.result) {
                        Ok(o) if o.log == expected && o.live == Some(0) => {}
                        other => {
                            failures.push(format!("{name}: expected {expected:?}, got {other:?}"))
                        }
                    }
                }
            }
            Err(errors) => {
                rejections += 1;
                let want = diagnostic_lines(src, &errors);
                if run.status != 1 || run.error != want.as_bytes() || !run.result.is_empty() {
                    failures.push(format!(
                        "{name}: status {}, expected the diagnostics of Rust:\n{want}\ngot:\n{}",
                        run.status,
                        String::from_utf8_lossy(&run.error)
                    ));
                }
            }
        }
    }
    println!(
        "stage3: {modules} modules and {rejections} rejections compared with Rust, {} differences; \
         blocks alive after a compilation (ok, rejected): {live_after:?}",
        failures.len()
    );
    assert!(
        modules >= 80 && rejections >= 630,
        "{modules} modules, {rejections} rejections"
    );

    // A compiler unit asks the host for nothing but the log.
    let imports = unit.imports();
    assert!(
        imports.iter().all(|i| i == "tindr.log_write"),
        "the compiler unit imports {imports:?}"
    );

    // What the ABI refuses: status 2, no module, and the reason.
    let run = unit.compile(&[0x66, 0xff, 0xfe]).expect("stage3 runs");
    assert_eq!((run.status, run.result.len()), (2, 0));
    assert_eq!(run.error, b"the source is not valid UTF-8");
    let capacity = unit.capacity().expect("capacity");
    assert_eq!(capacity, 4 << 20);
    let run = unit.compile_len(capacity + 1).expect("stage3 runs");
    assert_eq!((run.status, run.result.len()), (2, 0));

    // A compilation leaks nothing: after one that holds its result, the
    // number of live blocks stays the same.
    let hello = "fn main() {\n    print(\"hello\")\n}\n";
    assert_eq!(unit.compile(hello.as_bytes()).expect("runs").status, 0);
    let live = unit.live().expect("live");
    for _ in 0..3 {
        let run = unit.compile(hello.as_bytes()).expect("runs");
        assert_eq!(
            (run.status, run.live),
            (0, live),
            "a compilation leaked memory"
        );
    }
    assert!(
        failures.is_empty(),
        "{} differences:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
