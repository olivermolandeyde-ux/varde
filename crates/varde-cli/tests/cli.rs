// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Tests of the `varde` binary itself.

use std::process::Command;

const VARDE: &str = env!("CARGO_BIN_EXE_varde");
const HELLO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/run/hello.varde");

#[test]
fn build_and_run_hello() {
    let out = std::env::temp_dir().join(format!("varde-cli-test-{}.wasm", std::process::id()));
    let build = Command::new(VARDE)
        .args(["build", HELLO, "-o"])
        .arg(&out)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let wasm = std::fs::read(&out).unwrap();
    std::fs::remove_file(&out).unwrap();
    assert_eq!(&wasm[..8], b"\0asm\x01\0\0\0");
    assert_eq!(varde_host_mock::run(&wasm).unwrap().log, "Hei, verden!\n");

    let run = Command::new(VARDE).args(["run", HELLO]).output().unwrap();
    assert!(run.status.success());
    assert_eq!(String::from_utf8(run.stdout).unwrap(), "Hei, verden!\n");
}

#[test]
fn compile_error_has_file_line_and_column() {
    let src = std::env::temp_dir().join(format!("varde-cli-bad-{}.varde", std::process::id()));
    std::fs::write(&src, "fn main() {\n    skriv(\"æ\")\n}\n").unwrap();
    let run = Command::new(VARDE).arg("run").arg(&src).output().unwrap();
    std::fs::remove_file(&src).unwrap();
    assert!(!run.status.success());
    let stderr = String::from_utf8(run.stderr).unwrap();
    assert!(
        stderr.starts_with("error[E1042]: unknown name 'skriv'\n"),
        "{stderr}"
    );
    assert!(stderr.contains(":2:5\n"), "{stderr}");
}

#[test]
fn bad_usage_fails() {
    let run = Command::new(VARDE).output().unwrap();
    assert!(!run.status.success());
    let usage = String::from_utf8(run.stderr).unwrap();
    for command in ["build", "run", "check", "fmt"] {
        assert!(
            usage.contains(&format!("] {command} ")),
            "{command} missing from:\n{usage}"
        );
    }
}

#[test]
fn run_shows_what_was_printed_before_a_trap() {
    let src = std::env::temp_dir().join(format!("varde-cli-trap-{}.varde", std::process::id()));
    std::fs::write(
        &src,
        "fn main() {\n    print(\"før\")\n    let a = [1]\n    print(\"\\(a[3])\")\n}\n",
    )
    .unwrap();
    let run = Command::new(VARDE).arg("run").arg(&src).output().unwrap();
    std::fs::remove_file(&src).unwrap();
    assert!(!run.status.success());
    assert_eq!(String::from_utf8(run.stdout).unwrap(), "før\n");
    assert!(String::from_utf8(run.stderr).unwrap().contains("trap"));
}
