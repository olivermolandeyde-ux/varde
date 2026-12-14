// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! The three benchmark kernels (hash, memory, recursion) as WebAssembly text
//! and as the equal Rust functions, and the timing comparison. Shared by
//! `bench.rs` (ARM64) and `perf_x86.rs` (x86-64).
#![allow(dead_code)]

use std::time::{Duration, Instant};

#[path = "../../../varde-wasm/tests/support/wast.rs"]
mod wast;
#[path = "../../../varde-wasm/tests/support/wat.rs"]
mod wat;

use wast::S;

pub fn module(src: &str) -> Vec<u8> {
    let forms = wast::parse(&wast::lex(src).expect("lex")).expect("parse");
    let S::List(items) = &forms[0] else {
        panic!("not a module")
    };
    wat::assemble(&items[1..]).expect("assemble")
}

/// A serial integer loop: one multiply, one add and one branch per step.
pub const HASH: &str = r#"(module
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
pub const MEM: &str = r#"(module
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
pub const TREE: &str = r#"(module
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
pub fn rust_hash(n: i32) -> i32 {
    let mut s = 1i32;
    let mut i = n;
    while i > 0 {
        s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        i -= 1;
    }
    std::hint::black_box(s)
}

#[inline(never)]
pub fn rust_mem(rounds: i32, buf: &mut [u8]) -> i32 {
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
pub fn rust_tree(i: i32, n: i32) -> i32 {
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
pub fn compare<A: FnMut(), R: FnMut()>(
    mut aot: A,
    mut rust: R,
    rounds: u32,
) -> (Duration, Duration) {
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

/// `HASH` and `MEM` with an xorshift step instead of a linear congruential one.
/// On x86-64 LLVM unrolls the congruential loop and folds the unrolled steps
/// into one multiply (`s*a^k + c_k`), so the Rust side does a fraction of the
/// work and the ratio says nothing about code generation. Xorshift has no such
/// closed form for the optimiser.
pub const HASH_XS: &str = r#"(module
  (func (export "hash_xs") (param $n i32) (result i32) (local $s i32)
    (local.set $s (i32.const 2463534242))
    (block
      (loop
        (br_if 1 (i32.eqz (local.get $n)))
        (local.set $s (i32.xor (local.get $s) (i32.shl (local.get $s) (i32.const 13))))
        (local.set $s (i32.xor (local.get $s) (i32.shr_u (local.get $s) (i32.const 17))))
        (local.set $s (i32.xor (local.get $s) (i32.shl (local.get $s) (i32.const 5))))
        (local.set $n (i32.sub (local.get $n) (i32.const 1)))
        (br 0)))
    (local.get $s)))"#;

pub const MEM_XS: &str = r#"(module
  (memory 1)
  (func (export "mem_xs") (param $rounds i32) (result i32) (local $i i32) (local $s i32) (local $x i32)
    (local.set $x (i32.const 2463534242))
    (block
      (loop
        (br_if 1 (i32.eqz (local.get $rounds)))
        (local.set $i (i32.const 0))
        (block
          (loop
            (br_if 1 (i32.ge_u (local.get $i) (i32.const 65536)))
            (local.set $x (i32.xor (local.get $x) (i32.shl (local.get $x) (i32.const 13))))
            (local.set $x (i32.xor (local.get $x) (i32.shr_u (local.get $x) (i32.const 17))))
            (local.set $x (i32.xor (local.get $x) (i32.shl (local.get $x) (i32.const 5))))
            (i32.store8 (local.get $i) (i32.and (local.get $x) (i32.const 255)))
            (local.set $s (i32.add (local.get $s) (i32.load8_u (local.get $i))))
            (local.set $i (i32.add (local.get $i) (i32.const 1)))
            (br 0)))
        (local.set $rounds (i32.sub (local.get $rounds) (i32.const 1)))
        (br 0)))
    (local.get $s)))"#;

#[inline(never)]
pub fn rust_hash_xs(n: i32) -> i32 {
    let mut s = 2_463_534_242u32;
    let mut i = n;
    while i > 0 {
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        i -= 1;
    }
    std::hint::black_box(s as i32)
}

#[inline(never)]
pub fn rust_mem_xs(rounds: i32, buf: &mut [u8]) -> i32 {
    let mut x = 2_463_534_242u32;
    let mut s = 0i32;
    for _ in 0..rounds {
        for slot in buf.iter_mut() {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            *slot = (x & 255) as u8;
            s = s.wrapping_add(*slot as i32);
        }
    }
    std::hint::black_box(s)
}
