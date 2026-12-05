// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Compile-and-run tests: every `tests/run/*.varde` is compiled, run on the
//! mock host, and its log compared with the `.expected` file beside it.

use std::path::Path;

#[test]
fn all_run_tests_pass() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/run");
    let mut ran = 0;
    let mut failures = Vec::new();
    for entry in std::fs::read_dir(&dir).expect("tests/run exists") {
        let path = entry.expect("readable entry").path();
        if path.extension().is_none_or(|e| e != "varde") {
            continue;
        }
        ran += 1;
        let name = path
            .file_name()
            .expect("file name")
            .to_string_lossy()
            .into_owned();
        let src = std::fs::read_to_string(&path).expect("readable source");
        let expected = std::fs::read_to_string(path.with_extension("expected"))
            .unwrap_or_else(|_| panic!("{name}: missing .expected file"));
        let actual = match varde_cli::compile(&src) {
            // Every object must be freed when `main` returns (D21).
            Ok(wasm) => varde_host_mock::run(&wasm).and_then(|o| match o.live {
                Some(0) => Ok(o.log),
                live => Err(format!("objects still alive after main: {live:?}")),
            }),
            Err(errors) => Err(errors
                .iter()
                .map(|d| d.render(&name, &src))
                .collect::<Vec<_>>()
                .join("\n")),
        };
        match actual {
            Ok(log) if log == expected => println!("ok   {name}"),
            Ok(log) => failures.push(format!("{name}: expected {expected:?}, got {log:?}")),
            Err(e) => failures.push(format!("{name}: {e}")),
        }
    }
    assert!(ran >= 40, "found only {ran} run tests in {}", dir.display());
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
