// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V11-ytelse P0: AOT-compiled code against equal Rust code, timed natively on
//! x86-64 (the cloud machine). Same kernels and the same comparison as
//! `bench.rs` (ARM64). Run with `just perf` (release mode); a debug build times
//! the wrong thing. Printed, never asserted: the numbers go into
//! `docs/reports/perf-baseline.md`.

#[path = "support/kernels.rs"]
mod kernels;
#[path = "support/x86_native.rs"]
mod x86_native;

use std::time::Duration;

use kernels::*;
use varde_aot::Program;
use x86_native::Native;

/// A kernel compiled for x86-64 with the function that the export names.
struct Kernel {
    native: Native,
    func: u32,
}

impl Kernel {
    fn new(src: &str, export: &str) -> Kernel {
        let wasm: &'static [u8] = Box::leak(module(src).into_boxed_slice());
        let m = varde_wasm::decode(wasm).expect("decodes");
        let program: Program = varde_aot::lower_x86_64(&m).expect("lowers");
        let func = m
            .exports
            .iter()
            .find(|e| e.name == export)
            .expect("the export")
            .index;
        let native = Native::new(&program, 0, None);
        // `PERF_DUMP_DIR=/some/dir` writes the machine code: disassemble with
        // `llvm-objdump -D -b binary -m i386:x86-64 <dir>/<export>.bin`.
        if let Ok(dir) = std::env::var("PERF_DUMP_DIR") {
            std::fs::write(format!("{dir}/{export}.bin"), &native.code.text).expect("dump");
        }
        Kernel { native, func }
    }

    fn call(&mut self, args: &[u64]) -> u32 {
        self.native.enter(self.func, args, 0).rax as u32
    }
}

#[test]
#[ignore = "benchmark, run with `just perf` in release mode"]
fn aot_against_rust_on_x86() {
    if std::env::consts::ARCH != "x86_64" {
        eprintln!("skipping: this timing needs an x86-64 host");
        return;
    }
    if cfg!(debug_assertions) {
        eprintln!("skipping: run with --release, a debug build times the wrong thing");
        return;
    }
    let (hash_n, mem_rounds, tree_n) = (200_000i32, 8i32, 32_767i32);
    const ROUNDS: u32 = 20;

    let mut hash = Kernel::new(HASH, "hash");
    let mut mem = Kernel::new(MEM, "mem");
    let mut tree = Kernel::new(TREE, "tree");
    let mut hash_xs = Kernel::new(HASH_XS, "hash_xs");
    let mut mem_xs = Kernel::new(MEM_XS, "mem_xs");

    assert_eq!(hash.call(&[hash_n as u64]) as i32, rust_hash(hash_n));
    let mut buf = vec![0u8; 65_536];
    assert_eq!(
        mem.call(&[mem_rounds as u64]) as i32,
        rust_mem(mem_rounds, &mut buf)
    );
    assert_eq!(tree.call(&[1, tree_n as u64]) as i32, rust_tree(1, tree_n));
    assert_eq!(hash_xs.call(&[hash_n as u64]) as i32, rust_hash_xs(hash_n));
    assert_eq!(
        mem_xs.call(&[mem_rounds as u64]) as i32,
        rust_mem_xs(mem_rounds, &mut buf)
    );

    let mut rows: Vec<(&str, Duration, Duration)> = Vec::new();
    let (a, r) = compare(
        || {
            hash.call(&[hash_n as u64]);
        },
        || {
            std::hint::black_box(rust_hash(std::hint::black_box(hash_n)));
        },
        ROUNDS,
    );
    rows.push(("hash", a, r));
    let (a, r) = compare(
        || {
            mem.call(&[mem_rounds as u64]);
        },
        || {
            std::hint::black_box(rust_mem(std::hint::black_box(mem_rounds), &mut buf));
        },
        ROUNDS,
    );
    rows.push(("memory", a, r));
    let (a, r) = compare(
        || {
            tree.call(&[1, tree_n as u64]);
        },
        || {
            std::hint::black_box(rust_tree(
                std::hint::black_box(1),
                std::hint::black_box(tree_n),
            ));
        },
        ROUNDS,
    );
    rows.push(("recursion", a, r));
    let (a, r) = compare(
        || {
            hash_xs.call(&[hash_n as u64]);
        },
        || {
            std::hint::black_box(rust_hash_xs(std::hint::black_box(hash_n)));
        },
        ROUNDS,
    );
    rows.push(("hash_xs", a, r));
    let (a, r) = compare(
        || {
            mem_xs.call(&[mem_rounds as u64]);
        },
        || {
            std::hint::black_box(rust_mem_xs(std::hint::black_box(mem_rounds), &mut buf));
        },
        ROUNDS,
    );
    rows.push(("memory_xs", a, r));

    println!(
        "{:<10} {:>12} {:>12} {:>7}",
        "kernel", "AOT", "Rust", "ratio"
    );
    for (name, aot, rust) in &rows {
        let ratio = aot.as_secs_f64() / rust.as_secs_f64();
        println!("{name:<10} {aot:>12.2?} {rust:>12.2?} {ratio:>7.2}");
    }
}
