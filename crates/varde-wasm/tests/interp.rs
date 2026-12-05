// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V6: the interpreter runs every `tests/run` program and reproduces its
//! expected log, and it stops on traps and on an empty fuel tank.

use std::path::Path;

use varde_wasm::{Host, Instance, Memory, Trap, Value, read_str};

const FUEL: u64 = 50_000_000;

/// The log is the only import the run tests use: `log_write(handle, ptr, len)`
/// appends the text and a newline, exactly like the mock host.
#[derive(Default)]
struct LogHost {
    log: String,
}

impl Host for LogHost {
    fn call(
        &mut self,
        _module: &str,
        name: &str,
        args: &[Value],
        memory: &mut Memory,
    ) -> Result<Vec<Value>, Trap> {
        if name != "log_write" {
            return Err(Trap::UnsupportedImport);
        }
        let ptr = args
            .get(1)
            .and_then(|v| v.as_i32())
            .ok_or(Trap::TypeMismatch)?;
        let len = args
            .get(2)
            .and_then(|v| v.as_i32())
            .ok_or(Trap::TypeMismatch)?;
        let text = read_str(memory, ptr as u32, len as u32)?;
        self.log.push_str(&text);
        self.log.push('\n');
        Ok(Vec::new())
    }
}

fn run(src: &str, fuel: u64) -> Result<String, String> {
    let wasm = varde_cli::compile(src).map_err(|e| format!("compile failed: {e:?}"))?;
    let mut instance = Instance::load(&wasm, fuel).map_err(|e| e.to_string())?;
    let mut host = LogHost::default();
    instance
        .invoke(&mut host, "main", &[])
        .map(|_| host.log)
        .map_err(|t| format!("trap: {t}"))
}

#[test]
fn every_run_test_matches_its_expected_log() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/run");
    let mut ran = 0;
    let mut failures = Vec::new();
    for entry in std::fs::read_dir(&dir).expect("tests/run exists") {
        let path = entry.expect("readable entry").path();
        if path.extension().is_none_or(|e| e != "varde") {
            continue;
        }
        let name = path
            .file_name()
            .expect("name")
            .to_string_lossy()
            .into_owned();
        let src = std::fs::read_to_string(&path).expect("readable source");
        let expected = std::fs::read_to_string(path.with_extension("expected"))
            .unwrap_or_else(|_| panic!("{name}: missing .expected file"));
        ran += 1;
        match run(&src, FUEL) {
            Ok(log) if log == expected => println!("ok   {name}"),
            Ok(log) => failures.push(format!("{name}: expected {expected:?}, got {log:?}")),
            Err(e) => failures.push(format!("{name}: {e}")),
        }
    }
    assert!(ran >= 45, "found only {ran} run tests in {}", dir.display());
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn division_by_zero_traps() {
    let src = r#"
fn del(a: Int, b: Int) -> Int {
    a / b
}

fn main() {
    var null = 0
    print("\(del(1, null))")
}
"#;
    let err = run(src, FUEL).expect_err("should trap");
    assert_eq!(err, "trap: division by zero", "{err}");
}

#[test]
fn an_endless_loop_runs_out_of_fuel() {
    let src = r#"
fn main() {
    var n = 0
    while true {
        n += 1
    }
}
"#;
    let err = run(src, 100_000).expect_err("should run out of fuel");
    assert_eq!(err, "trap: fuel exhausted", "{err}");
}
