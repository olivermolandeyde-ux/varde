// SPDX-License-Identifier: Apache-2.0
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
//! x86-64 cannot be timed on this machine (no qemu-user, D41), so the numbers
//! are ARM64 run natively. `just bench` runs this in release mode; a debug
//! build would time unoptimised encoding against optimised Rust.

use std::time::{Duration, Instant};

#[path = "support/aarch64.rs"]
#[allow(dead_code)] // the benchmark uses a subset of the driver.
mod aarch64;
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

/// Recursion, so the cost of a call and a frame is measured and not hidden.
const FIB: &str = r#"(module
  (func $fib (export "fib") (param $n i32) (result i32)
    (if (result i32) (i32.lt_s (local.get $n) (i32.const 2))
      (then (i32.const 1))
      (else
        (i32.add
          (call $fib (i32.sub (local.get $n) (i32.const 1)))
          (call $fib (i32.sub (local.get $n) (i32.const 2))))))))"#;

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
fn rust_fib(n: i32) -> i32 {
    if n < 2 {
        1
    } else {
        rust_fib(n - 1).wrapping_add(rust_fib(n - 2))
    }
}

/// One call per measurement, the best of many, alternating the sides.
fn compare<A: FnMut(), R: FnMut()>(mut aot: A, mut rust: R, rounds: u32) -> (Duration, Duration) {
    let (mut best_aot, mut best_rust) = (Duration::MAX, Duration::MAX);
    for _ in 0..rounds {
        let start = Instant::now();
        aot();
        best_aot = best_aot.min(start.elapsed());
        let start = Instant::now();
        rust();
        best_rust = best_rust.min(start.elapsed());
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

    let (hash_n, mem_rounds, fib_n) = (200_000i32, 8i32, 27i32);
    // Calls per measurement. Every one is hundreds of microseconds, far above
    // the clock's resolution.
    const ROUNDS: u32 = 20;

    let mut hash = Native::new(&module(HASH)).expect("hash compiles");
    let mut mem = Native::new(&module(MEM)).expect("mem compiles");
    let mut fib = Native::new(&module(FIB)).expect("fib compiles");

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
        fib.invoke("fib", &[fib_n as u64]).expect("fib runs"),
        vec![Value::I32(rust_fib(fib_n))],
        "fib disagrees"
    );

    let mut rows: Vec<(&str, Duration, Duration)> = Vec::new();
    let (a, r) = compare(
        || {
            hash.invoke("hash", &[hash_n as u64]).expect("hash runs");
        },
        || {
            std::hint::black_box(rust_hash(hash_n));
        },
        ROUNDS,
    );
    rows.push(("hash", a, r));
    let (a, r) = compare(
        || {
            mem.invoke("mem", &[mem_rounds as u64]).expect("mem runs");
        },
        || {
            std::hint::black_box(rust_mem(mem_rounds, &mut buf));
        },
        ROUNDS,
    );
    rows.push(("memory", a, r));
    let (a, r) = compare(
        || {
            fib.invoke("fib", &[fib_n as u64]).expect("fib runs");
        },
        || {
            std::hint::black_box(rust_fib(fib_n));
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
