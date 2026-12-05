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

use std::time::{Duration, Instant};

#[path = "support/aarch64.rs"]
#[allow(dead_code)] // the benchmark uses a subset of the driver.
mod aarch64;
#[path = "support/exec_mem.rs"]
mod exec_mem;
#[path = "../../varde-wasm/tests/support/wast.rs"]
mod wast;
#[path = "../../varde-wasm/tests/support/wat.rs"]
mod wat;

use aarch64::Native;
use varde_wasm::Value;
use wast::S;

fn module(src: &str) -> Vec<u8> {
    let forms = wast::parse(&wast::lex(src).expect("lex")).expect("parse");
    let S::List(items) = &forms[0] else {
        panic!("not a module")
    };
    wat::assemble(&items[1..]).expect("assemble")
}

/// A serial integer loop: one multiply, one add and one branch per step.
const HASH: &str = r#"(module
  (func (export "hash") (param $n i32) (result i32) (local $s i32)
    (local.set $s (i32.const 1))
    (block
      (loop
        (br_if 1 (i32.eqz (local.get $n)))
        (local.set $s
          (i32.add (i32.mul (local.get $s) (i32.const 1664525)) (i32.const 1013904223)))
        (local.set $n (i32.sub (local.get $n) (i32.const 1)))
        (br 0)))
    (local.get $s)))"#;

/// A store and a load per step over 64 KiB, both bounds-checked by the encoder,
/// with the stored byte coming from the same serial step.
const MEM: &str = r#"(module
  (memory 1)
  (func (export "mem") (param $rounds i32) (result i32) (local $i i32) (local $s i32) (local $x i32)
    (local.set $x (i32.const 1))
    (block
      (loop
        (br_if 1 (i32.eqz (local.get $rounds)))
        (local.set $i (i32.const 0))
        (block
          (loop
            (br_if 1 (i32.ge_u (local.get $i) (i32.const 65536)))
            (local.set $x
              (i32.add (i32.mul (local.get $x) (i32.const 1103515245)) (i32.const 12345)))
            (i32.store8 (local.get $i) (i32.and (local.get $x) (i32.const 255)))
            (local.set $s (i32.add (local.get $s) (i32.load8_u (local.get $i))))
            (local.set $i (i32.add (local.get $i) (i32.const 1)))
            (br 0)))
        (local.set $rounds (i32.sub (local.get $rounds) (i32.const 1)))
        (br 0)))
    (local.get $s)))"#;

/// Recursion over an implicit binary tree: node `i` has children `2i` and
/// `2i+1`, and a node is a leaf when `2i` passes the runtime bound `$n`. Both
/// children are visited, so the cost of a call and a frame is measured and not
/// hidden, and no optimiser can turn the shape into a loop.
const TREE: &str = r#"(module
  (func $tree (export "tree") (param $i i32) (param $n i32) (result i32)
    (local $left i32) (local $a i32)
    (local.set $left (i32.mul (local.get $i) (i32.const 2)))
    (if (result i32)
      (i32.gt_u (local.get $left) (local.get $n))
      (then (local.get $i))
      (else
        (local.set $a (call $tree (local.get $left) (local.get $n)))
        (i32.sub
          (i32.mul (local.get $a) (i32.const 3))
          (call $tree
            (i32.add
              (i32.add (local.get $left) (i32.const 1))
              (i32.and (local.get $a) (i32.const 1)))
            (local.get $n)))))))"#;

#[inline(never)]
fn rust_hash(n: i32) -> i32 {
    let mut s = 1i32;
    let mut i = n;
    while i > 0 {
        s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        i -= 1;
    }
    std::hint::black_box(s)
}

#[inline(never)]
fn rust_mem(rounds: i32, buf: &mut [u8]) -> i32 {
    let mut x = 1i32;
    let mut s = 0i32;
    for _ in 0..rounds {
        for slot in buf.iter_mut() {
            x = x.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            *slot = (x & 255) as u8;
            s = s.wrapping_add(*slot as i32);
        }
    }
    std::hint::black_box(s)
}

#[inline(never)]
fn rust_tree(i: i32, n: i32) -> i32 {
    let left = i.wrapping_mul(2);
    if left > n {
        return i;
    }
    let a = rust_tree(left, n);
    let right = left.wrapping_add(1).wrapping_add(a & 1);
    a.wrapping_mul(3).wrapping_sub(rust_tree(right, n))
}

/// Best of many samples, alternating the sides.
///
/// Two things keep the ratio stable on a machine with frequency scaling:
/// both sides are first run for a warm-up period so the core is at full
/// clock, and every sample repeats the call enough times to last at least
/// `SAMPLE` (a single 20 us call is dominated by clock ramp-up and timer
/// noise). The same repeat count is used for both sides. The Rust
/// closures pass their arguments through `black_box`: the baselines are pure
/// `#[inline(never)]` functions, and with constant arguments LLVM hoists
/// the repeated call out of the loop, which measured 0.5 us instead of 22 us.
fn compare<A: FnMut(), R: FnMut()>(mut aot: A, mut rust: R, rounds: u32) -> (Duration, Duration) {
    const WARM_UP: Duration = Duration::from_millis(300);
    const SAMPLE: Duration = Duration::from_millis(2);

    let warm = Instant::now();
    let mut calls = 0u32;
    while warm.elapsed() < WARM_UP {
        aot();
        rust();
        calls += 1;
    }
    // Calls per sample, from the slower side's average over the warm-up.
    let per_pair = warm.elapsed() / calls.max(1);
    let repeat = (SAMPLE.as_nanos() / (per_pair.as_nanos() / 2).max(1)).clamp(1, 100_000) as u32;

    let (mut best_aot, mut best_rust) = (Duration::MAX, Duration::MAX);
    for _ in 0..rounds {
        let start = Instant::now();
        for _ in 0..repeat {
            aot();
        }
        best_aot = best_aot.min(start.elapsed() / repeat);
        let start = Instant::now();
        for _ in 0..repeat {
            rust();
        }
        best_rust = best_rust.min(start.elapsed() / repeat);
    }
    (best_aot, best_rust)
}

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
