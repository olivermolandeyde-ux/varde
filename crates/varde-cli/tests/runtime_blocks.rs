// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! D139: the runtime gives a freed large block back to later requests of
//! the same size class. The differential tests cannot see a mistake that is
//! made the same way in the Rust runtime (`rt.rs`) and its port
//! (`compiler/rt.varde`), so this runs a program and looks at its memory.

use varde_wasm::{Host, Instance, Memory, Trap, Value};

/// Builds a 3 000 element list by appending (the block grows from 1 KiB to
/// 32 KiB) 400 times, then texts of sizes around every class boundary.
const PROGRAM: &str = r#"
fn bygg(n: Int, seed: Int) -> [Int] {
    var a: [Int] = []
    var i = 0
    while i < n {
        a.leggTil(i + seed)
        i += 1
    }
    a
}

fn tekst(n: Int, ch: String) -> String {
    var s = ""
    var i = 0
    while i < n {
        s = s + ch
        i += 1
    }
    s
}

fn main() {
    var sum = 0
    var round = 0
    while round < 400 {
        let a = bygg(3000, round)
        sum += a[2999] - round
        round += 1
    }
    print("sum \(sum)")
    let sizes = [1, 7, 8, 9, 500, 511, 512, 513, 519, 520, 521, 1000, 1016, 1017, 1023, 1024, 1025, 2047, 2048, 2049]
    var ok = 0
    var r = 0
    while r < 20 {
        for n in sizes {
            let s = tekst(n, "x")
            if s.antall == n { ok += 1 }
            let t = tekst(n, "y")
            if t.antall == n && s != t { ok += 1 }
        }
        r += 1
    }
    print("ok \(ok)")
}
"#;

/// A host that takes the log and nothing else.
struct Quiet;

impl Host for Quiet {
    fn call(
        &mut self,
        _module: &str,
        _name: &str,
        _args: &[Value],
        _memory: &mut Memory,
    ) -> Result<Vec<Value>, Trap> {
        Ok(vec![])
    }
}

#[test]
fn freed_large_blocks_are_reused_and_boundary_sizes_are_right() {
    let wasm = varde_cli::compile(PROGRAM).expect("the program compiles");
    // The answers.
    let out = varde_host_mock::run_with_fuel(&wasm, 20_000_000_000).expect("it runs");
    assert_eq!(out.log, "sum 1199600\nok 800\n");
    assert_eq!(out.live, Some(0), "the program leaks");
    // The memory: without reuse, 400 lists of up to 32 KiB (and their
    // growth steps) would take about 400 pages of 64 KiB.
    let mut instance = Instance::load(&wasm, 20_000_000_000).expect("it loads");
    instance
        .invoke(&mut Quiet, varde_rt::ENTRY, &[])
        .expect("it runs");
    let pages = instance.memory().pages();
    println!("memory after the run: {pages} pages");
    assert!(
        pages <= 16,
        "memory grew to {pages} pages: freed large blocks are not reused"
    );
}
