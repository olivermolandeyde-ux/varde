// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V12.6: `varde build --debug` and its `varde.debug` section.

use varde_cli::debuginfo::{self, DebugEntry};

const SRC: &str = "struct Punkt {\n    var x: Int\n    fn lengde() -> Int { x * 2 }\n}\n\nfn hils(navn: String, alder: Int) -> String {\n    \"Hei \\(navn) \\(alder)\"\n}\n\nfn ubrukt() -> Int { 3 }\n\nfn main() {\n    let p = Punkt(x: 4)\n    print(hils(\"a\", p.lengde()))\n}\n";

fn programs() -> Vec<(String, String)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut out = Vec::new();
    for dir in ["examples", "tests/run"] {
        let mut names: Vec<_> = std::fs::read_dir(root.join(dir))
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "varde"))
            .collect();
        names.sort();
        for p in names {
            out.push((
                p.display().to_string(),
                std::fs::read_to_string(&p).unwrap(),
            ));
        }
    }
    out
}

#[test]
fn the_section_names_every_function_the_program_uses() {
    let wasm = varde_cli::compile_debug(SRC, None).unwrap();
    let entries = debuginfo::read(&wasm).expect("a debug section");
    let by = |name: &str| -> &DebugEntry {
        entries
            .iter()
            .find(|e| e.name == name)
            .unwrap_or_else(|| panic!("no entry for {name}: {entries:?}"))
    };
    assert_eq!((by("main").line, by("main").column), (12, 1));
    assert_eq!((by("lengde").line, by("lengde").column), (3, 8));
    assert_eq!((by("hils").line, by("hils").column), (6, 1));
    assert_eq!(by("hils").params, ["navn", "alder"]);
    assert!(by("main").params.is_empty());
    // A function nothing calls is not lowered, so it has no entry.
    assert!(entries.iter().all(|e| e.name != "ubrukt"));
    assert!(entries.iter().all(|e| e.file == 1));
    // The index is the WebAssembly function index: its type has as many
    // parameters as the entry says (`lengde` also takes `self`).
    let module = varde_wasm::decode::decode(&wasm).unwrap();
    let imports = module.imports.len() as u32;
    for (name, count) in [("main", 0), ("hils", 2), ("lengde", 1)] {
        let e = by(name);
        let ty = module.funcs[(e.index - imports) as usize];
        assert_eq!(module.types[ty as usize].params.len(), count, "{name}");
    }
}

#[test]
fn a_build_without_debug_has_no_section_and_the_debug_build_runs_the_same() {
    let mut compared = 0;
    for (name, src) in programs() {
        // Apps and services need a unit name; they are not run here.
        let Ok(plain) = varde_cli::compile(&src) else {
            continue;
        };
        compared += 1;
        assert!(debuginfo::read(&plain).is_none(), "{name}");
        assert!(!plain.windows(11).any(|w| w == b"varde.debug"), "{name}");
        let debug = varde_cli::compile_debug(&src, None).unwrap();
        let entries = debuginfo::read(&debug).expect("a section");
        assert!(
            entries.iter().any(|e| e.name == "main")
                || src.contains("app ")
                || src.contains("tjeneste "),
            "{name}"
        );
        // Same output (only programs that run on the mock host).
        let a = varde_host_mock::run_logged(&plain, varde_host_mock::FUEL);
        let b = varde_host_mock::run_logged(&debug, varde_host_mock::FUEL);
        assert_eq!(a.0, b.0, "{name}");
        assert_eq!(a.1.is_ok(), b.1.is_ok(), "{name}");
    }
    assert!(compared >= 63, "only {compared} programs");
}

#[test]
fn the_build_command_takes_the_flag() {
    let dir = std::env::temp_dir().join(format!("varde-dbg-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.varde");
    std::fs::write(&file, SRC).unwrap();
    let out = dir.join("a.wasm");
    let run = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_varde"))
            .args(args)
            .output()
            .unwrap()
    };
    let ok = run(&[
        "build",
        file.to_str().unwrap(),
        "--debug",
        "-o",
        out.to_str().unwrap(),
    ]);
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    let wasm = std::fs::read(&out).unwrap();
    assert!(debuginfo::read(&wasm).is_some());
    // `--debug` belongs to `build`.
    let bad = run(&["run", file.to_str().unwrap(), "--debug"]);
    assert!(!bad.status.success());
    std::fs::remove_dir_all(&dir).ok();
}

/// Columns count characters (not bytes) from the start of the line.
#[test]
fn a_column_after_non_ascii_text_counts_characters() {
    let src =
        "struct Å { fn lengde() -> Int { 1 } }\nfn main() {\n    print(\"\\(Å().lengde())\")\n}\n";
    let wasm = varde_cli::compile_debug(src, None).unwrap();
    let entries = debuginfo::read(&wasm).expect("a debug section");
    let lengde = entries.iter().find(|e| e.name == "lengde").unwrap();
    // "struct Å { fn " is 14 characters and 15 bytes.
    assert_eq!((lengde.line, lengde.column), (1, 15));
}
