// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V10.5.7: the whole chain in Varde (`compiler/backend.varde`): parse,
//! check, lower, optimise and encode, behind `compile_source` and the
//! `VardeKompilator` unit.
//!
//! `compile_source` must give exactly the bytes of `varde_cli::compile`, or
//! the same diagnostics as lines of text (D131). The test driver runs it
//! on many sources inside one Varde program and prints what comes out.

#[allow(dead_code)] // the tests use a subset of the corpus helpers.
#[path = "support/corpus.rs"]
mod corpus;
#[path = "support/lex_dump.rs"]
mod lex_dump;
#[path = "support/varde_driver.rs"]
mod varde_driver;

use lex_dump::source_literal;
use std::path::{Path, PathBuf};
use varde_wasm::{Host, Instance, Memory, Trap, Value};

/// Fuel for one driver run: a test budget, not a limit of the code tested.
const FUEL: u64 = 100_000_000_000;

/// Number of parallel parts per test.
const PARTS: usize = 4;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The standard library as one text, as `varde_types` joins it.
fn std_text() -> String {
    [
        include_str!("../../../std/prelude.varde"),
        include_str!("../../../std/tindr.varde"),
    ]
    .concat()
}

/// What `compiler/std_source.varde` must hold. The compiler carries the
/// library as a text (the unit has no files to read it from); this test
/// keeps that text equal to `std/*.varde`. To rewrite it after a change of
/// the library: `VARDE_REGENERATE_STD_SOURCE=1 cargo test -p varde-cli
/// --test backend_varde std_source_is_in_sync`.
fn std_source_file() -> String {
    format!(
        "// SPDX-License-Identifier: LicenseRef-VTL-1.0\n\
// V10.5.7: the standard library as one text (`std/prelude.varde` and\n\
// `std/tindr.varde`), for the compiler to check programs against. Written\n\
// by the test `std_source_is_in_sync` (crates/varde-cli/tests/backend_varde.rs);\n\
// do not edit it by hand.\n\
fn std_source() -> String {{\n    {}\n}}\n",
        source_literal(&std_text())
    )
}

#[test]
fn std_source_is_in_sync() {
    let path = root().join("compiler/std_source.varde");
    let want = std_source_file();
    if std::env::var("VARDE_REGENERATE_STD_SOURCE").is_ok() {
        std::fs::write(&path, &want).expect("write std_source.varde");
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        have == want,
        "compiler/std_source.varde is not the text of std/*.varde; run:\n  \
         VARDE_REGENERATE_STD_SOURCE=1 cargo test -p varde-cli --test backend_varde std_source_is_in_sync"
    );
}

/// The bytes, 32 to a line with the offset in front, as the driver prints
/// them.
fn wasm_lines(bytes: &[u8]) -> String {
    let mut out = String::new();
    for (i, chunk) in bytes.chunks(32).enumerate() {
        out.push_str(&format!("W {:06x} ", i * 32));
        for b in chunk {
            out.push_str(&format!("{b:02x}"));
        }
        out.push('\n');
    }
    out
}

/// The diagnostics as the compiler writes them: `line:col: error[code]:
/// message`, one per line.
fn diagnostic_lines(src: &str, errors: &[varde_syntax::Diagnostic]) -> String {
    errors
        .iter()
        .map(|d| {
            let (line, col) = varde_syntax::line_col(src, d.span.start);
            format!("{line}:{col}: error[{}]: {}", d.code(), d.message)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// What Rust makes of a source: the bytes of `compile`, or the text of its
/// diagnostics.
fn rust_text(src: &str) -> String {
    let src = src.to_string();
    corpus::big_stack(move || match varde_cli::compile(&src) {
        Ok(wasm) => wasm_lines(&wasm),
        Err(errors) => format!("ERROR {}\n", diagnostic_lines(&src, &errors)),
    })
}

const PRINT_WASM: &str = "fn print_wasm(bytes: [UInt8]) {\n    var at = 0\n    while at < bytes.antall {\n        var chunk: [UInt8] = []\n        var i = at\n        while i < at + 32 && i < bytes.antall {\n            chunk.leggTil(bytes[i])\n            i += 1\n        }\n        let off = [UInt8(at / 65536), UInt8((at / 256) % 256), UInt8(at % 256)]\n        print(\"W \\(hex_text(off)) \\(hex_text(chunk))\")\n        at += 32\n    }\n}\n\n";

/// The driver: one function per source.
fn driver(cases: &[(String, String)]) -> (String, String) {
    let mut main = format!("// SPDX-License-Identifier: LicenseRef-VTL-1.0\n{PRINT_WASM}");
    let mut calls = String::new();
    let mut expected = String::new();
    for (i, (name, src)) in cases.iter().enumerate() {
        main.push_str(&format!(
            "fn case{i}() {{\n    print(\"FILE {name}\")\n    match compile_source({}) {{\n        .ok(bytes) => print_wasm(bytes)\n        .feil(text) => print(\"ERROR \\(text)\")\n    }}\n}}\n\n",
            source_literal(src)
        ));
        calls.push_str(&format!("    case{i}()\n"));
        expected.push_str(&format!("FILE {name}\n{}", rust_text(src)));
    }
    main.push_str("fn main() {\n");
    main.push_str(&calls);
    main.push_str("}\n");
    (main, expected)
}

/// The cases of a text: the name after `FILE ` and the lines below it.
fn split_cases(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in text.lines() {
        if let Some(name) = line.strip_prefix("FILE ") {
            out.push((name.to_string(), String::new()));
        } else if let Some(last) = out.last_mut() {
            last.1.push_str(line);
            last.1.push('\n');
        }
    }
    out
}

/// The module a case printed, from its `W` lines.
fn module_bytes(text: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("W ") else {
            return Vec::new();
        };
        let hex = rest.split(' ').nth(1).unwrap_or("");
        for i in (0..hex.len()).step_by(2) {
            bytes.push(u8::from_str_radix(&hex[i..i + 2], 16).expect("hex"));
        }
    }
    bytes
}

/// Runs the sources in `PARTS` parallel programs and returns what each
/// printed, by name; fails on a difference from Rust.
fn run_in_parts(tag: &str, cases: Vec<(String, String)>) -> Vec<(String, String)> {
    let chunk = cases.len().div_ceil(PARTS).max(1);
    let handles: Vec<_> = cases
        .chunks(chunk)
        .enumerate()
        .map(|(p, part)| {
            let part = part.to_vec();
            let tag = format!("{tag}{p}");
            std::thread::spawn(move || {
                let (main, expected) = driver(&part);
                let actual = varde_driver::run(&tag, &main, FUEL);
                let a = split_cases(&actual);
                let e = split_cases(&expected);
                assert_eq!(
                    a.len(),
                    e.len(),
                    "{tag}: the driver printed {} cases, Rust {}",
                    a.len(),
                    e.len()
                );
                let mut failure = None;
                for ((name, got), (_, want)) in a.iter().zip(&e) {
                    if got != want && failure.is_none() {
                        let g: Vec<&str> = got.lines().collect();
                        let w: Vec<&str> = want.lines().collect();
                        let i = (0..g.len().max(w.len()))
                            .find(|&i| g.get(i) != w.get(i))
                            .unwrap_or(0);
                        failure = Some(format!(
                            "{name}: first difference at line {}\n  Varde: {}\n  Rust:  {}",
                            i + 1,
                            g.get(i).unwrap_or(&"<missing>"),
                            w.get(i).unwrap_or(&"<missing>")
                        ));
                    }
                }
                (a, failure)
            })
        })
        .collect();
    let mut all = Vec::new();
    let mut failures = Vec::new();
    for h in handles {
        let (a, failure) = h.join().unwrap();
        all.extend(a);
        failures.extend(failure);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    all
}

fn run_corpus() -> Vec<(String, String, String)> {
    let dir = root().join("tests/run");
    let mut out = Vec::new();
    let mut paths: Vec<PathBuf> = std::fs::read_dir(&dir)
        .expect("tests/run")
        .map(|e| e.expect("entry").path())
        .filter(|p| p.extension().is_some_and(|e| e == "varde"))
        .collect();
    paths.sort();
    for path in paths {
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        let src = std::fs::read_to_string(&path).expect("source");
        let expected = std::fs::read_to_string(path.with_extension("expected")).expect("expected");
        out.push((name, src, expected));
    }
    out
}

/// Plan V10.5.7: every program of `tests/run` is compiled by the Varde
/// compiler to the bytes Rust makes, and the module runs on `varde-wasm`
/// with the expected output and nothing left alive.
#[test]
fn varde_compiler_runs_the_run_corpus() {
    let corpus = run_corpus();
    assert_eq!(corpus.len(), 49, "the corpus of tests/run changed size");
    let cases: Vec<(String, String)> = corpus
        .iter()
        .map(|(n, s, _)| (format!("run/{n}"), s.clone()))
        .collect();
    let printed = run_in_parts("backrun", cases);
    assert_eq!(printed.len(), corpus.len());
    let mut failures = Vec::new();
    for ((name, text), (_, _, expected)) in printed.iter().zip(&corpus) {
        let wasm = module_bytes(text);
        if wasm.is_empty() {
            failures.push(format!("{name}: no module, got {text:?}"));
            continue;
        }
        match varde_host_mock::run(&wasm) {
            Ok(o) if o.live == Some(0) && &o.log == expected => {}
            Ok(o) => failures.push(format!(
                "{name}: expected {expected:?}, got {:?} (live {:?})",
                o.log, o.live
            )),
            Err(e) => failures.push(format!("{name}: {e}")),
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Sources Rust rejects with E0294 ("not yet"), and sources with parse and
/// type errors: the Varde compiler gives the same diagnostics, with the
/// same position and code.
const REJECTED: [(&str, &str); 5] = [
    (
        "optional_chain_mut_call",
        "struct Z {\n    var n: Int\n    mut fn pluss() { n += 1 }\n}\n\nfn main() {\n    var z: Z? = Z(n: 1)\n    z?.pluss()\n    print(\"\\(z?.n ?? 0)\")\n}\n",
    ),
    (
        "method_as_value",
        "struct S {\n    var n: Int\n    fn f() -> Int { n }\n}\n\nfn main() {\n    let s = S(n: 1)\n    let g = s.f\n    print(\"\\(g())\")\n}\n",
    ),
    (
        "is_on_plain_type",
        "fn main() {\n    let a = 1\n    print(\"\\(a is Int)\")\n}\n",
    ),
    (
        "parse_error",
        "fn main() {\n    let x = (1 + \n    print(x)\n}\n",
    ),
    (
        "type_error",
        "fn main() {\n    let x: Int = \"a\"\n    print(x)\n}\n",
    ),
];

/// Plan V10.5.7: where Rust reports an error, the Varde compiler reports
/// the same one: E0294 and the errors of the other steps.
#[test]
fn varde_compiler_reports_not_yet() {
    let mut cases: Vec<(String, String)> = Vec::new();
    for (n, src) in REJECTED {
        let want = rust_text(src);
        assert!(
            want.starts_with("ERROR"),
            "{n}: Rust must reject it: {want}"
        );
        cases.push((format!("rejected/{n}"), src.to_string()));
    }
    // The three E0294 cases must be that error.
    for (n, _) in &REJECTED[..3] {
        let (_, src) = cases.iter().find(|(c, _)| c.ends_with(n)).unwrap();
        assert!(rust_text(src).contains("E0294"), "{n} must give E0294");
    }
    // Every file of the negative corpora.
    for dir in ["tests/check/err", "tests/parse/err"] {
        let mut paths: Vec<PathBuf> = std::fs::read_dir(root().join(dir))
            .expect("corpus")
            .map(|e| e.expect("entry").path())
            .filter(|p| p.extension().is_some_and(|e| e == "varde"))
            .collect();
        paths.sort();
        for path in paths {
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            let src = std::fs::read_to_string(&path).expect("source");
            cases.push((format!("{dir}/{name}"), src));
        }
    }
    let total = cases.len();
    let printed = run_in_parts("backerr", cases);
    assert_eq!(printed.len(), total);
    let errors = printed
        .iter()
        .filter(|(_, t)| t.starts_with("ERROR"))
        .count();
    println!("{errors} of {total} sources rejected, all equal to Rust");
    assert!(errors >= 300, "only {errors} sources were rejected");
}

// ---- the unit and the V9 memory ABI -----------------------------------

struct NoHost;

impl Host for NoHost {
    fn call(
        &mut self,
        module: &str,
        name: &str,
        _args: &[Value],
        _memory: &mut Memory,
    ) -> Result<Vec<Value>, Trap> {
        Err(Trap::Host(format!("unexpected import {module}.{name}")))
    }
}

/// The compiler as a loaded `kompilator` unit.
struct Unit {
    instance: Instance<'static>,
    host: NoHost,
}

struct Outcome {
    status: i32,
    result: Vec<u8>,
    error: Vec<u8>,
}

/// Builds the unit the way a bootstrap does: `compiler/*.varde` and
/// `selfhost/unit.varde` in one package, compiled by stage0 for the unit.
fn build_unit() -> Vec<u8> {
    let dir = std::env::temp_dir().join(format!("varde-unit-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp package");
    for from in [root().join("compiler"), root().join("selfhost")] {
        for entry in std::fs::read_dir(from).expect("directory") {
            let path = entry.expect("entry").path();
            if path.extension().is_some_and(|e| e == "varde") {
                std::fs::copy(&path, dir.join(path.file_name().unwrap())).expect("copy");
            }
        }
    }
    let wasm = varde_cli::package::compile(&dir, Some("VardeKompilator"))
        .unwrap_or_else(|e| panic!("the unit does not build: {e:?}"));
    std::fs::remove_dir_all(&dir).ok();
    wasm
}

impl Unit {
    fn new() -> Unit {
        Unit {
            instance: Instance::from_owned(build_unit(), u64::MAX).expect("the unit loads"),
            host: NoHost,
        }
    }

    fn i32(&mut self, name: &str) -> i32 {
        self.instance
            .invoke(&mut self.host, name, &[])
            .unwrap_or_else(|trap| panic!("{name}: {trap}"))[0]
            .as_i32()
            .unwrap_or_else(|| panic!("{name} has no i32 result"))
    }

    fn read(&mut self, what: &str) -> Vec<u8> {
        let ptr = self.i32(&format!("varde_{what}_ptr"));
        let len = self.i32(&format!("varde_{what}_len"));
        if len == 0 {
            return Vec::new();
        }
        self.instance
            .memory()
            .read(ptr as usize, len as usize)
            .expect("the ABI pointer is inside memory")
            .to_vec()
    }

    fn compile_bytes(&mut self, src: &[u8]) -> Outcome {
        let input = self.i32("varde_input_ptr");
        self.instance
            .memory_mut()
            .write(input as usize, src)
            .expect("source fits");
        self.compile_len(src.len() as i32)
    }

    fn compile_len(&mut self, len: i32) -> Outcome {
        let status = self
            .instance
            .invoke(&mut self.host, "varde_compile", &[Value::i32(len)])
            .expect("compile runs")[0]
            .as_i32()
            .expect("a status");
        Outcome {
            status,
            result: self.read("result"),
            error: self.read("error"),
        }
    }
}

const HELLO: &str = "fn main() {\n    print(\"hello\")\n}\n";

/// Plan V10.5.7 (the V10.1b gate): the Varde compiler, as a real
/// `kompilator` unit through the V9 memory ABI, builds "hello"; the module
/// is the one Rust makes and prints "hello" on the mock host. An error in
/// the source gives status 1 with the diagnostics, input that is not UTF-8
/// or too large gives status 2.
#[test]
fn varde_compiler_builds_hello() {
    let mut u = Unit::new();
    assert_eq!(u.i32("varde_input_capacity"), 4 << 20);
    let o = u.compile_bytes(HELLO.as_bytes());
    assert_eq!(o.status, 0, "error: {}", String::from_utf8_lossy(&o.error));
    assert!(o.error.is_empty(), "no diagnostic on success");
    assert_eq!(
        o.result,
        varde_cli::compile(HELLO).expect("Rust compiles hello"),
        "the module differs from the one Rust makes"
    );
    let run = varde_host_mock::run(&o.result).expect("the module runs");
    assert_eq!(run.log, "hello\n");
    assert_eq!(run.live, Some(0));

    // A negative source: status 1, the diagnostics of Rust, no module.
    let bad = "fn main() {\n    let x: Int = \"a\"\n    print(x)\n}\n";
    let o = u.compile_bytes(bad.as_bytes());
    assert_eq!(o.status, 1);
    assert!(o.result.is_empty(), "no module bytes on error");
    let want = diagnostic_lines(bad, &varde_cli::compile(bad).expect_err("Rust rejects it"));
    assert_eq!(String::from_utf8(o.error).expect("UTF-8"), want);

    // Valid Varde the compiler cannot generate code for yet: E0294.
    let (_, not_yet) = REJECTED[2];
    let o = u.compile_bytes(not_yet.as_bytes());
    assert_eq!(o.status, 1);
    let text = String::from_utf8(o.error).expect("UTF-8");
    assert!(text.contains("error[E0294]"), "got {text:?}");

    // Input the ABI refuses.
    let o = u.compile_bytes(&[0x66, 0xff, 0xfe]);
    assert_eq!(o.status, 2);
    assert!(o.result.is_empty());
    assert_eq!(o.error, b"the source is not valid UTF-8");
    let o = u.compile_len((4 << 20) + 1);
    assert_eq!(o.status, 2);

    // After one more successful compilation (which holds its result), every
    // later one leaves the same memory alive: a compilation leaks nothing.
    assert_eq!(u.compile_bytes(HELLO.as_bytes()).status, 0);
    let live = u.i32("varde_live");
    for _ in 0..3 {
        let o = u.compile_bytes(HELLO.as_bytes());
        assert_eq!(o.status, 0);
        assert_eq!(u.i32("varde_live"), live, "a compilation leaked memory");
    }
}
