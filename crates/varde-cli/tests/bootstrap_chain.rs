// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V10.7: the bootstrap chain stage0 → stage1 → stage2 → stage3.
//!
//! Stage1 is the unit `VardeKompilator` (`compiler/*.varde` and
//! `selfhost/unit.varde`) built by the Rust compiler (stage0). Stage2 is what
//! stage1 makes of the same package when it runs on `varde-wasm` through the
//! V9 memory ABI, and stage3 is what stage2 makes of it. Nothing after
//! stage1 calls the Rust compiler.

use std::path::{Path, PathBuf};

use varde_cli::bootstrap::{Harness, run_compiler};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// V10.7.1: the whole chain. Stage1 is built by Rust; stage2 is what
/// stage1 makes of the compiler package (about 7 minutes on `varde-wasm`),
/// and stage3 what stage2 makes of it. Stage2 and stage3 must be the same
/// bytes, and so must stage1 and stage2, because the Varde compiler gives
/// the module Rust gives (V10.5, V10.6).
#[test]
#[ignore = "slow: run by `just bootstrap`"]
fn stage2_is_stage3_and_both_are_stage1() {
    let work = std::env::temp_dir().join(format!("varde-chain-{}", std::process::id()));
    let harness = Harness::for_repo(&root(), &work).expect("the package is assembled");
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
    // Stage3 is a compiler: it builds hello, and the module is Rust's.
    let hello = "fn main() {\n    print(\"hello\")\n}\n";
    let run = run_compiler(&stage3, hello.as_bytes(), u64::MAX).expect("stage3 runs");
    assert_eq!(run.status, 0);
    assert_eq!(
        run.result,
        varde_cli::compile(hello).expect("Rust compiles hello")
    );
    std::fs::remove_dir_all(work).ok();
}
