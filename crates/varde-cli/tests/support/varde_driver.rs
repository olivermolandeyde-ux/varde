// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Runs a generated Varde test driver together with `compiler/*.varde`.
//!
//! The driver is written to a temporary package as `main.varde` next to a
//! copy of every file in `compiler/`, compiled by stage0 and run on
//! `varde-wasm` through the mock host. The run must free everything it
//! allocated (`live == 0`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

static NEXT: AtomicU32 = AtomicU32::new(0);

fn compiler_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../compiler")
}

fn temp_package(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "varde-driver-{tag}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).expect("temp package");
    dir
}

fn copy_compiler(package: &Path) {
    for entry in std::fs::read_dir(compiler_dir()).expect("compiler/") {
        let path = entry.expect("entry").path();
        if path.extension().is_some_and(|e| e == "varde") {
            std::fs::copy(&path, package.join(path.file_name().unwrap()))
                .expect("copy compiler file");
        }
    }
}

/// Compiles `main` with the compiler package, runs it with `fuel` and
/// returns the program's log.
pub fn run(tag: &str, main: &str, fuel: u64) -> String {
    let package = temp_package(tag);
    copy_compiler(&package);
    std::fs::write(package.join("main.varde"), main).expect("write driver");
    let started = std::time::Instant::now();
    let wasm = varde_cli::package::compile(&package, None).unwrap_or_else(|errors| {
        let shown: Vec<&String> = errors.iter().take(20).collect();
        panic!(
            "the test driver does not compile ({} errors; package kept at {}):\n{}",
            errors.len(),
            package.display(),
            shown
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        )
    });
    let compiled = started.elapsed();
    let output = varde_host_mock::run_with_fuel(&wasm, fuel).expect("the driver runs");
    println!(
        "{tag}: {} lines of Varde, compiled in {:.2} s, ran in {:.2} s",
        main.lines().count(),
        compiled.as_secs_f64(),
        (started.elapsed() - compiled).as_secs_f64()
    );
    assert_eq!(output.live, Some(0), "the driver leaks memory");
    std::fs::remove_dir_all(package).ok();
    output.log
}
