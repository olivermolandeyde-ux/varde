// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V10.5.1: the IR, its text form and the WASM encoder in Varde
//! (`compiler/ir.varde`, `ir_ops.varde`, `ir_dump.varde`, `wasm.varde`)
//! against Rust (`varde_ir::ir`, `varde_wasmgen::emit`).
//!
//! Rust makes the IR modules (random ones, one with every instruction,
//! one with the edge values of the LEB128 codes, and real ones from
//! compiling the corpus) and writes them as text (D126). The Varde driver
//! reads each text back, writes it again, encodes it, seals its closure
//! table and writes and encodes that too. Everything it prints must be
//! what Rust prints for the same module: the dump, the bytes of
//! `varde_wasmgen::emit`, and the dump and bytes after `seal_table`.

#[allow(dead_code)] // the tests use a subset of the corpus helpers.
#[path = "support/corpus.rs"]
mod corpus;
#[path = "support/ir_dump.rs"]
mod ir_dump;
#[path = "support/lex_dump.rs"]
mod lex_dump;
#[path = "support/varde_driver.rs"]
mod varde_driver;

use lex_dump::source_literal;
use varde_ir::ir::{Func, Instr, Module};

/// Fuel for one driver run: a test budget, not a limit of the code tested.
const FUEL: u64 = 100_000_000_000;

/// The text a driver case must print for `m`: the dump, the bytes, then the
/// same after sealing the closure table.
fn expected(name: &str, m: &Module) -> String {
    let mut out = format!("FILE {name}\n");
    out.push_str(&ir_dump::dump(m));
    out.push_str(&wasm_lines(&varde_wasmgen::emit(m)));
    let mut sealed = m.clone();
    sealed.seal_table();
    out.push_str("SEALED\n");
    out.push_str(&ir_dump::dump(&sealed));
    out.push_str(&wasm_lines(&varde_wasmgen::emit(&sealed)));
    out
}

/// The bytes, 32 to a line with the offset in front, so a difference shows
/// where it is.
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

/// The driver: one function per module.
fn driver(cases: &[(String, Module)]) -> (String, String) {
    let mut main = String::from(
        "// SPDX-License-Identifier: LicenseRef-VTL-1.0\n\
fn print_wasm(bytes: [UInt8]) {\n    var at = 0\n    while at < bytes.antall {\n        var chunk: [UInt8] = []\n        var i = at\n        while i < at + 32 && i < bytes.antall {\n            chunk.leggTil(bytes[i])\n            i += 1\n        }\n        let off = [UInt8(at / 65536), UInt8((at / 256) % 256), UInt8(at % 256)]\n        print(\"W \\(hex_text(off)) \\(hex_text(chunk))\")\n        at += 32\n    }\n}\n\n\
fn show(m: IrModule) {\n    for l in dump_module(m) {\n        print(l)\n    }\n    print_wasm(encode_module(m))\n}\n\n",
    );
    let mut calls = String::new();
    let mut want = String::new();
    for (i, (name, m)) in cases.iter().enumerate() {
        let text = ir_dump::dump(m);
        main.push_str(&format!(
            "fn case{i}() {{\n    print(\"FILE {name}\")\n    let r = ir_reader({})\n    let m = r.module()\n    if r.error != \"\" {{\n        print(\"READ ERROR \\(r.error)\")\n        return\n    }}\n    show(m)\n    m.seal_table()\n    print(\"SEALED\")\n    show(m)\n}}\n\n",
            source_literal(&text)
        ));
        calls.push_str(&format!("    case{i}()\n"));
        want.push_str(&expected(name, m));
    }
    main.push_str("fn main() {\n");
    main.push_str(&calls);
    main.push_str("}\n");
    (main, want)
}

/// The first line where two outputs differ, with the module it is in.
fn first_difference(what: &str, actual: &str, expected: &str) -> Option<String> {
    if actual == expected {
        return None;
    }
    let a: Vec<&str> = actual.lines().collect();
    let e: Vec<&str> = expected.lines().collect();
    let i = (0..a.len().max(e.len()))
        .find(|&i| a.get(i) != e.get(i))
        .unwrap_or(0);
    let file = e[..i.min(e.len())]
        .iter()
        .rev()
        .find(|l| l.starts_with("FILE "))
        .unwrap_or(&"?");
    Some(format!(
        "{what}: {file}: first difference at line {}\n  Varde: {}\n  Rust:  {}",
        i + 1,
        a.get(i).unwrap_or(&"<missing>"),
        e.get(i).unwrap_or(&"<missing>")
    ))
}

/// Runs the modules in `parts` parallel programs and fails with the first
/// difference of each.
fn check_in_parts(tag: &str, cases: Vec<(String, Module)>, parts: usize) {
    let chunk = cases.len().div_ceil(parts).max(1);
    let handles: Vec<_> = cases
        .chunks(chunk)
        .enumerate()
        .map(|(p, part)| {
            let part = part.to_vec();
            let tag = format!("{tag}{p}");
            std::thread::spawn(move || {
                let (main, want) = driver(&part);
                let actual = varde_driver::run(&tag, &main, FUEL);
                first_difference("ir", &actual, &want)
            })
        })
        .collect();
    let failures: Vec<String> = handles
        .into_iter()
        .filter_map(|h| h.join().unwrap())
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Random modules, numbered from `from`.
fn random_modules(from: u64, count: u64) -> Vec<(String, Module)> {
    (from..from + count)
        .map(|s| (format!("random_{s}"), ir_dump::random_module(s)))
        .collect()
}

/// Modules that are small and specific: nothing, one of everything, and the
/// edge values of the number codes.
fn special_modules() -> Vec<(String, Module)> {
    vec![
        ("empty".into(), Module::default()),
        (
            "every_instruction".into(),
            ir_dump::every_instruction_module(),
        ),
        ("leb128_values".into(), leb128_module()),
    ]
}

/// A function with every edge value of the signed and unsigned LEB128
/// codes: constants, branch depths and memory offsets.
fn leb128_module() -> Module {
    let mut body = Vec::new();
    let signed: Vec<i64> = {
        let mut v = vec![
            0,
            1,
            -1,
            63,
            64,
            -64,
            -65,
            127,
            128,
            -128,
            -129,
            8191,
            8192,
            -8192,
            -8193,
            624_485,
            -123_456,
            i64::from(i32::MAX),
            i64::from(i32::MIN),
            i64::MAX,
            i64::MIN,
            i64::MAX - 1,
            i64::MIN + 1,
        ];
        for k in 1..63 {
            v.push(1i64 << k);
            v.push((1i64 << k) - 1);
            v.push(-(1i64 << k));
        }
        v
    };
    for v in &signed {
        body.push(Instr::I64Const(*v));
        body.push(Instr::I32Const(*v as i32));
    }
    for k in 0..32 {
        let v = 1u32 << k;
        for x in [v, v.wrapping_sub(1), v.wrapping_add(1)] {
            body.push(Instr::Br(x));
            body.push(Instr::LocalGet(x));
            body.push(Instr::Load(varde_ir::ir::Mem::I32, x));
        }
    }
    body.push(Instr::Br(u32::MAX));
    let mut m = Module::default();
    m.funcs.push(Func {
        name: "leb".into(),
        params: vec![],
        results: vec![],
        locals: vec![],
        body,
        export: Some("leb".into()),
    });
    m.memory_pages = u32::MAX;
    m.data = vec![1; 300];
    m
}

#[test]
fn ir_dump_is_deterministic() {
    for seed in 0..200 {
        let m = ir_dump::random_module(seed);
        assert_eq!(ir_dump::dump(&m), ir_dump::dump(&m.clone()), "seed {seed}");
        assert_eq!(
            ir_dump::dump(&ir_dump::random_module(seed)),
            ir_dump::dump(&m),
            "seed {seed}"
        );
    }
    // The real modules are the same every time they are made.
    for name in ["hello", "arithmetic", "classes", "closures"] {
        let src = std::fs::read_to_string(corpus::root().join(format!("tests/run/{name}.varde")))
            .unwrap();
        for optimize in [false, true] {
            let a = varde_cli::compile_module(&src, optimize).expect("compiles");
            let b = varde_cli::compile_module(&src, optimize).expect("compiles");
            assert_eq!(ir_dump::dump(&a), ir_dump::dump(&b), "{name} {optimize}");
            assert_eq!(varde_wasmgen::emit(&a), varde_wasmgen::emit(&b), "{name}");
        }
    }
}

/// Every operation, memory kind and instruction is in a module of the
/// sample, so a wrong table entry cannot hide in a case no module reaches.
#[test]
fn ir_special_modules_cover_every_operation() {
    let m = ir_dump::every_instruction_module();
    let text = ir_dump::dump(&m);
    for op in ir_dump::ALL_OPS {
        assert!(text.contains(&format!("op {op:?}\n")), "{op:?}");
    }
    for kind in ["i32", "i64", "f64", "i32u8", "i32store8"] {
        assert!(text.contains(&format!("load {kind} 0\n")), "{kind}");
    }
}

/// The edge values of the signed and unsigned LEB128 codes (63, 64, 127,
/// 128, `i32::MIN`, `i64::MIN`, `u32::MAX` and every power of two) through the
/// Varde encoder, byte for byte.
#[test]
fn varde_leb128_matches_rust() {
    check_in_parts("ir_leb", vec![("leb128_values".into(), leb128_module())], 1);
}

/// A sample for `just check`: the special modules and 150 random ones.
#[test]
fn varde_ir_matches_rust_sample() {
    let mut cases = special_modules();
    cases.extend(random_modules(0, 150));
    check_in_parts("ir_sample", cases, 2);
}

/// The planned 2 000 random modules and the special ones, in parallel.
#[test]
#[ignore = "slow; run by `just ir-slow`"]
fn varde_encoder_matches_wasmgen() {
    let mut cases = special_modules();
    cases.extend(random_modules(1000, 2000));
    assert!(cases.len() >= 2000);
    check_in_parts("ir_enc", cases, 8);
}

/// Real modules: the 49 programs of `tests/run` and the 15 `main` examples
/// of the core language, lowered by Rust with and without the optimiser.
/// (The four unit examples and three that Rust rejects are V10.6; D125.)
fn corpus_modules() -> Vec<(String, Module)> {
    let root = corpus::root();
    let mut files: Vec<(String, std::path::PathBuf)> = Vec::new();
    for dir in ["tests/run", "examples"] {
        let mut v: Vec<_> = std::fs::read_dir(root.join(dir))
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|x| x == "varde"))
            .collect();
        v.sort();
        for p in v {
            let name = format!("{dir}/{}", p.file_stem().unwrap().to_string_lossy());
            files.push((name, p));
        }
    }
    let mut out = Vec::new();
    for (name, path) in files {
        let src = std::fs::read_to_string(&path).unwrap();
        for optimize in [false, true] {
            let s = src.clone();
            let compiled = corpus::big_stack(move || varde_cli::compile_module(&s, optimize));
            // Sources that need V10.6 (units) or are rejected give an error.
            if let Ok(m) = compiled {
                let tag = if optimize { "opt" } else { "raw" };
                out.push((format!("{name}/{tag}"), m));
            }
        }
    }
    out
}

/// The corpus has at least 49 + 15 programs, each with and without the
/// optimiser.
#[test]
fn ir_corpus_meets_the_minimums() {
    let modules = corpus_modules();
    let runs = modules
        .iter()
        .filter(|(n, _)| n.starts_with("tests/run/"))
        .count();
    let examples = modules
        .iter()
        .filter(|(n, _)| n.starts_with("examples/"))
        .count();
    println!("corpus modules: {runs} from tests/run, {examples} from examples");
    assert!(runs >= 2 * 49, "tests/run: {runs}");
    assert!(examples >= 2 * 15, "examples: {examples}");
}

/// The real modules through the Varde reader, encoder and sealing.
#[test]
#[ignore = "slow; run by `just ir-slow`"]
fn varde_ir_matches_rust_on_corpus() {
    check_in_parts("ir_corpus", corpus_modules(), 8);
}
