// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V10.5.2: the runtime helpers in Varde (`compiler/rt.varde`,
//! `compiler/builder.varde`) against Rust (`varde_ir::rt::Rt`).
//!
//! Both sides build the runtime into an empty module. The Varde program
//! prints the IR dump of the module, the code fingerprint of every
//! function, and the WASM bytes; the output must equal what Rust prints
//! for the module its `Rt::new` made.

#[allow(dead_code)] // the tests use a subset of the helpers.
#[path = "support/corpus.rs"]
mod corpus;
#[allow(dead_code)] // only `dump` is used here.
#[path = "support/ir_dump.rs"]
mod ir_dump;
#[path = "support/varde_driver.rs"]
mod varde_driver;

use varde_ir::ir::{FuncId, Module};
use varde_ir::rt::Rt;

const FUEL: u64 = 100_000_000_000;

/// The module Rust builds: the runtime and nothing else.
fn rust_module() -> Module {
    let mut m = Module::default();
    let rt = Rt::new(&mut m);
    rt.finish(&mut m);
    m
}

/// What the Varde program must print for `m`.
fn expected(m: &Module) -> String {
    let mut out = ir_dump::dump(m);
    for i in 0..m.funcs.len() {
        out.push_str(&format!(
            "FP {i} {} {:016x}\n",
            m.funcs[i].name,
            m.code_fingerprint(FuncId(i as u32))
        ));
    }
    let bytes = varde_wasmgen::emit(m);
    for (i, chunk) in bytes.chunks(32).enumerate() {
        out.push_str(&format!("W {:06x} ", i * 32));
        for b in chunk {
            out.push_str(&format!("{b:02x}"));
        }
        out.push('\n');
    }
    out
}

/// The Varde program: builds the runtime and prints the same text.
const MAIN: &str = r#"
fn main() {
    let m = IrModule()
    let rt = rt_new(m)
    rt.finish(m)
    for l in dump_module(m) {
        print(l)
    }
    var i = 0
    for f in m.funcs {
        print("FP \(i) \(f.name) \(hex64(bits_u64(m.code_fingerprint(i))))")
        i += 1
    }
    let bytes = encode_module(m)
    var at = 0
    while at < bytes.antall {
        var chunk: [UInt8] = []
        var k = at
        while k < at + 32 && k < bytes.antall {
            chunk.leggTil(bytes[k])
            k += 1
        }
        let off = [UInt8(at / 65536), UInt8((at / 256) % 256), UInt8(at % 256)]
        print("W \(hex_text(off)) \(hex_text(chunk))")
        at += 32
    }
}
"#;

/// The first line where two outputs differ, with the helper it is in.
fn first_difference(actual: &str, expected: &str) -> Option<String> {
    if actual == expected {
        return None;
    }
    let a: Vec<&str> = actual.lines().collect();
    let e: Vec<&str> = expected.lines().collect();
    let i = (0..a.len().max(e.len()))
        .find(|&i| a.get(i) != e.get(i))
        .unwrap_or(0);
    let func = e[..i.min(e.len())]
        .iter()
        .rev()
        .find(|l| l.starts_with("FUNC "))
        .unwrap_or(&"(before the first function)");
    Some(format!(
        "runtime differs at line {} (in {func})\n  Varde: {}\n  Rust:  {}",
        i + 1,
        a.get(i).unwrap_or(&"<missing>"),
        e.get(i).unwrap_or(&"<missing>")
    ))
}

#[test]
fn varde_runtime_matches_rust() {
    let m = rust_module();
    assert!(
        m.funcs.len() == 53,
        "the runtime has {} functions, expected 53",
        m.funcs.len()
    );
    let want = expected(&m);
    let actual = corpus::big_stack(|| varde_driver::run("rt_matches", MAIN, FUEL));
    println!(
        "runtime: {} functions, {} lines of output, {} bytes of WASM lines",
        m.funcs.len(),
        actual.lines().count(),
        actual.lines().filter(|l| l.starts_with("W ")).count() * 32
    );
    if let Some(d) = first_difference(&actual, &want) {
        panic!("{d}");
    }
}
