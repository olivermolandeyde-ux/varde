// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V7 task 10: AOT-compiled code against equivalent Rust code.
//!
//! The milestone asks for a factor of two. Three things make that comparison
//! mean something:
//!
//! - every kernel is a whole function, so one call through the ABI (D43) is
//!   part of the measurement, which a dispatcher pays too;
//! - the kernels carry a serial dependency (a linear congruential step), so an
//!   optimiser cannot fold the loop into a formula or a vector op. With a plain
//!   sum or fill, LLVM does exactly that and the baseline stops being the same
//!   algorithm: the first runs measured 0 ns and 33x, which says nothing about
//!   code generation;
//! - one call per measurement, best of many, alternating the sides, so nothing
//!   is hoisted and a drifting machine does not favour either.
//!
//! The recursion kernel walks an implicit binary tree whose shape comes from a
//! runtime bound, and the right child index depends on the left result. A naive
//! `fib` is not a usable baseline: LLVM rewrites it into a loop with one
//! recursive call per step (checked with `otool -tV`), and it does the same to a
//! plain sum of two subtrees, so the Rust side made half the calls inside a
//! loop while the guest made all of them. With the dependency between the two
//! calls there is no such rewrite, and the disassembly shows the two `bl`s.
//!
//! x86-64 cannot be timed on this machine (no qemu-user, D41), so the numbers
//! are ARM64 run natively. `just bench` runs this in release mode; a debug
//! build would time unoptimised encoding against optimised Rust.

use std::time::Duration;

#[path = "support/aarch64.rs"]
#[allow(dead_code)] // the benchmark uses a subset of the driver.
mod aarch64;
#[path = "support/exec_mem.rs"]
mod exec_mem;
#[path = "support/kernels.rs"]
mod kernels;

use aarch64::Native;
use kernels::*;
use varde_wasm::Value;

#[test]
#[ignore = "benchmark, run with `just bench` in release mode"]
fn aot_against_rust() {
    if std::env::consts::ARCH != "aarch64" {
        eprintln!("skipping: only ARM64 can be timed natively on this machine (D41)");
        return;
    }
    if cfg!(debug_assertions) {
        eprintln!("skipping: run with --release, a debug build times the wrong thing");
        return;
    }

    let (hash_n, mem_rounds, tree_n) = (200_000i32, 8i32, 32_767i32);
    // Calls per measurement. Every one is hundreds of microseconds, far above
    // the clock's resolution.
    const ROUNDS: u32 = 20;

    let mut hash = Native::new(&module(HASH)).expect("hash compiles");
    let mut mem = Native::new(&module(MEM)).expect("mem compiles");
    let mut tree = Native::new(&module(TREE)).expect("tree compiles");

    // Both sides must first agree on the answer; a benchmark of the wrong
    // computation measures nothing.
    assert_eq!(
        hash.invoke("hash", &[hash_n as u64]).expect("hash runs"),
        vec![Value::I32(rust_hash(hash_n))],
        "hash disagrees"
    );
    let mut buf = vec![0u8; 65_536];
    assert_eq!(
        mem.invoke("mem", &[mem_rounds as u64]).expect("mem runs"),
        vec![Value::I32(rust_mem(mem_rounds, &mut buf))],
        "mem disagrees"
    );
    assert_eq!(
        tree.invoke("tree", &[1, tree_n as u64]).expect("tree runs"),
        vec![Value::I32(rust_tree(1, tree_n))],
        "tree disagrees"
    );

    let mut rows: Vec<(&str, Duration, Duration)> = Vec::new();
    let (a, r) = compare(
        || {
            hash.invoke("hash", &[hash_n as u64]).expect("hash runs");
        },
        || {
            std::hint::black_box(rust_hash(std::hint::black_box(hash_n)));
        },
        ROUNDS,
    );
    rows.push(("hash", a, r));
    let (a, r) = compare(
        || {
            mem.invoke("mem", &[mem_rounds as u64]).expect("mem runs");
        },
        || {
            std::hint::black_box(rust_mem(std::hint::black_box(mem_rounds), &mut buf));
        },
        ROUNDS,
    );
    rows.push(("memory", a, r));
    let (a, r) = compare(
        || {
            tree.invoke("tree", &[1, tree_n as u64]).expect("tree runs");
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

    println!(
        "{:<10} {:>12} {:>12} {:>7}",
        "kernel", "AOT", "Rust", "ratio"
    );
    let mut worst: f64 = 0.0;
    for (name, aot, rust) in &rows {
        let ratio = aot.as_secs_f64() / rust.as_secs_f64();
        worst = worst.max(ratio);
        println!("{name:<10} {aot:>12.2?} {rust:>12.2?} {ratio:>7.2}");
    }
    println!("bench: worst kernel is {worst:.2}x Rust, goal 2x");
    assert!(
        worst <= 2.0,
        "goal 6 broken: the slowest kernel is {worst:.2}x the Rust version"
    );
}

/// What the generated code for each kernel costs in static terms. Printed, not
/// asserted: the numbers belong in a report next to the timings.
///
/// - `words`: the size of the code;
/// - `saves`: loads and stores of callee-saved registers `x19`–`x27` against
///   `sp` (the prologue's and the epilogues' save and restore of the registers
///   the function uses; a `stp`/`ldp` counts once for the pair);
/// - `frames`: frame setups (`stp x29, x30, [sp, #-16]!`);
/// - `spills`: accesses to frame slots, which this backend always makes through
///   `sub x9, x29, #offset`.
#[test]
#[ignore = "benchmark, run with `just bench` in release mode"]
fn static_code_report() {
    let kernels: [(&str, &str); 3] = [("hash", HASH), ("memory", MEM), ("recursion", TREE)];
    println!(
        "{:<10} {:>6} {:>6} {:>7} {:>7}",
        "kernel", "words", "saves", "frames", "spills"
    );
    for (name, src) in kernels {
        let wasm = module(src);
        let bytes: &'static [u8] = Box::leak(wasm.into_boxed_slice());
        let m = varde_wasm::decode(bytes).expect("decodes");
        let program = varde_aot::lower(&m).expect("lowers");
        let code = varde_aot::aarch64::compile(&program, 0).expect("encodes");
        let (mut saves, mut frames, mut spills) = (0, 0, 0);
        for w in &code.words {
            let rn = (w >> 5) & 31;
            let rt = w & 31;
            let rt2 = (w >> 10) & 31;
            let callee = |r: u32| (19..=27).contains(&r);
            // stp/ldp, signed offset or pre/post index, 64-bit, against sp.
            let pair = matches!(
                w & 0xFFC0_0000,
                0xA900_0000 | 0xA940_0000 | 0xA980_0000 | 0xA8C0_0000
            );
            // str/ldr, unsigned offset, 64-bit, against sp.
            let single = matches!(w & 0xFFC0_0000, 0xF900_0000 | 0xF940_0000);
            if rn == 31 && pair && (callee(rt) || callee(rt2)) || rn == 31 && single && callee(rt) {
                saves += 1;
            }
            if *w == 0xA9BF_7BFD {
                frames += 1;
            }
            if w & 0xFFC0_03FF == 0xD100_03A9 && ((w >> 5) & 31) == 29 {
                spills += 1;
            }
        }
        println!(
            "{name:<10} {:>6} {saves:>6} {frames:>7} {spills:>7}",
            code.words.len()
        );
    }
}
