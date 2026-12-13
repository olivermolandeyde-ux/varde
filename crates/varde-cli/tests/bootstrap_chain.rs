// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V10.7: the bootstrap chain stage0 → stage1 → stage2 → stage3.
//!
//! Stage1 is the unit `VardeKompilator` (`compiler/*.varde` and
//! `selfhost/unit.varde`) built by the Rust compiler (stage0). Stage2 is what
//! stage1 makes of the same package when it runs on `varde-wasm` through the
//! V9 memory ABI, and stage3 is what stage2 makes of it. Nothing after
//! stage1 calls the Rust compiler.

use std::path::{Path, PathBuf};
use std::time::Instant;

use varde_cli::bootstrap::{CompilerRun, run_compiler};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The package of the compiler unit as one source text (the package loader
/// of stage0 joins the files in sorted order).
fn package_source() -> String {
    let dir = std::env::temp_dir().join(format!("varde-chain-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp package");
    for from in [root().join("compiler"), root().join("selfhost")] {
        for entry in std::fs::read_dir(from).expect("directory") {
            let path = entry.expect("entry").path();
            if path.extension().is_some_and(|e| e == "varde") {
                std::fs::copy(&path, dir.join(path.file_name().unwrap())).expect("copy");
            }
        }
    }
    let source = varde_cli::package::load(&dir)
        .expect("the package loads")
        .source;
    std::fs::remove_dir_all(&dir).ok();
    source
}

const FUEL: u64 = u64::MAX;

fn describe(what: &str, started: Instant, run: &CompilerRun) {
    println!(
        "{what}: status {}, module {} bytes, error {} bytes, live {}, {} pages ({} MiB), {:.0} s",
        run.status,
        run.result.len(),
        run.error.len(),
        run.live,
        run.pages,
        u64::from(run.pages) * 64 / 1024,
        started.elapsed().as_secs_f64()
    );
}

/// V10.7.0: what it costs to run stage1 on hello and on its own package.
#[test]
#[ignore = "slow: measurement for V10.7.0"]
fn measure_stage1() {
    let source = package_source();
    println!(
        "the package is {} lines, {} bytes",
        source.lines().count(),
        source.len()
    );
    let started = Instant::now();
    let stage1 = varde_cli::compile_unit(&source, None).expect("stage0 builds stage1");
    println!(
        "stage1: {} bytes, stage0 took {:.1} s",
        stage1.len(),
        started.elapsed().as_secs_f64()
    );

    let hello = "fn main() {\n    print(\"hello\")\n}\n";
    let started = Instant::now();
    let run = run_compiler(&stage1, hello.as_bytes(), FUEL).expect("stage1 runs on hello");
    describe("stage1 on hello", started, &run);
    assert_eq!(run.status, 0);
    assert_eq!(
        run.result,
        varde_cli::compile(hello).expect("Rust compiles hello")
    );

    let started = Instant::now();
    let run = run_compiler(&stage1, source.as_bytes(), FUEL).expect("stage1 runs on its package");
    describe("stage1 on its package", started, &run);
    println!(
        "stage2 equals stage1: {}",
        run.status == 0 && run.result == stage1
    );
}
