// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! The IR optimiser (`src/opt.rs`) against the interpreter: every function is
//! compiled for x86-64 with the optimiser on and has to answer exactly like
//! `varde_wasm`'s interpreter, on edge values chosen for what the passes
//! rewrite (constants, division by powers of two, branches on constants,
//! small helpers that get inlined).

#[path = "../../varde-wasm/tests/support/wast.rs"]
mod wast;
#[path = "../../varde-wasm/tests/support/wat.rs"]
mod wat;

#[path = "support/aot.rs"]
#[allow(dead_code)]
mod aot_engine;

use aot_engine::{X86, bits};
use varde_wasm::{Instance, NoHost, Value};
use wast::S;

fn module(src: &str) -> Vec<u8> {
    let forms = wast::parse(&wast::lex(src).expect("lex")).expect("parse");
    let S::List(items) = &forms[0] else {
        panic!("not a module")
    };
    wat::assemble(&items[1..]).expect("assemble")
}

const I32S: [i32; 14] = [
    0,
    1,
    -1,
    2,
    -2,
    3,
    -3,
    7,
    -7,
    100,
    -100,
    i32::MAX,
    i32::MIN,
    i32::MIN + 1,
];
const I64S: [i64; 14] = [
    0,
    1,
    -1,
    2,
    -2,
    3,
    -3,
    7,
    -7,
    1 << 40,
    -(1 << 40),
    i64::MAX,
    i64::MIN,
    i64::MIN + 1,
];

/// Calls `f` on both engines with `args` and compares the answers.
fn agree(wasm: &[u8], args: &[Value], what: &str) {
    let mut interp = Instance::load(wasm, 1_000_000).expect("loads");
    let mut aot = X86::new(wasm, 0).expect("compiles");
    let want = interp.invoke(&mut NoHost, "f", args);
    let raw: Vec<u64> = args.iter().map(|v| bits(*v)).collect();
    let got = aot.invoke("f", &raw);
    match (want, got) {
        (Ok(w), Ok(g)) => {
            assert_eq!(w.len(), g.len(), "{what} {args:?}");
            for (a, b) in w.iter().zip(&g) {
                assert_eq!(bits(*a), bits(*b), "{what} {args:?}: {a:?} against {b:?}");
            }
        }
        (Err(_), Err(e)) => assert!(e.starts_with("trap "), "{what} {args:?}: {e}"),
        (w, g) => panic!("{what} {args:?}: the interpreter {w:?}, the code {g:?}"),
    }
}

#[test]
fn division_and_remainder_by_a_power_of_two_match_the_interpreter() {
    let ops32 = ["div_s", "div_u", "rem_s", "rem_u"];
    for op in ops32 {
        for k in [1u32, 2, 3, 4, 8, 16, 30] {
            let wasm = module(&format!(
                r#"(module (func (export "f") (param i32) (result i32)
                     (i32.{op} (local.get 0) (i32.const {}))))"#,
                1i64 << k
            ));
            for x in I32S {
                agree(&wasm, &[Value::I32(x)], &format!("i32.{op} by 2^{k}"));
            }
        }
        for k in [1u32, 2, 3, 5, 16, 31, 32, 62] {
            let wasm = module(&format!(
                r#"(module (func (export "f") (param i64) (result i64)
                     (i64.{op} (local.get 0) (i64.const {}))))"#,
                1i64 << k
            ));
            for x in I64S {
                agree(&wasm, &[Value::I64(x)], &format!("i64.{op} by 2^{k}"));
            }
        }
    }
}

#[test]
fn other_constant_divisors_still_trap_or_compute_like_the_interpreter() {
    for d in [0i64, 1, -1, 3, 10, -4, i64::MIN] {
        for op in ["div_s", "div_u", "rem_s", "rem_u"] {
            let wasm = module(&format!(
                r#"(module (func (export "f") (param i64) (result i64)
                     (i64.{op} (local.get 0) (i64.const {d}))))"#
            ));
            for x in I64S {
                agree(&wasm, &[Value::I64(x)], &format!("i64.{op} by {d}"));
            }
        }
    }
}

#[test]
fn branches_on_constants_and_folded_arithmetic_match_the_interpreter() {
    let wasm = module(
        r#"(module (func (export "f") (param i32) (result i32) (local i32)
             (local.set 1 (i32.add (i32.const 40) (i32.const 2)))
             (if (result i32) (i32.eq (local.get 1) (i32.const 42))
               (then (i32.mul (local.get 0) (local.get 1)))
               (else (i32.const -1)))))"#,
    );
    for x in I32S {
        agree(&wasm, &[Value::I32(x)], "branch on a folded constant");
    }
    // A local with two definitions is not a constant.
    let wasm = module(
        r#"(module (func (export "f") (param i32) (result i32) (local i32)
             (local.set 1 (i32.const 1))
             (if (local.get 0) (then (local.set 1 (i32.const 2))))
             (i32.add (local.get 1) (i32.const 1))))"#,
    );
    for x in I32S {
        agree(&wasm, &[Value::I32(x)], "two definitions");
    }
}

#[test]
fn a_small_helper_that_is_inlined_answers_like_the_call() {
    let wasm = module(
        r#"(module
             (func $add1 (param i32) (result i32) (i32.add (local.get 0) (i32.const 1)))
             (func $div (param i32 i32) (result i32) (i32.div_s (local.get 0) (local.get 1)))
             (func (export "f") (param i32 i32) (result i32)
               (call $div (call $add1 (local.get 0)) (call $add1 (local.get 1)))))"#,
    );
    for x in I32S {
        for y in I32S {
            agree(&wasm, &[Value::I32(x), Value::I32(y)], "inlined helpers");
        }
    }
}

#[test]
fn a_loop_with_an_empty_header_and_a_constant_step_matches_the_interpreter() {
    let wasm = module(
        r#"(module (func (export "f") (param i32) (result i32) (local i32 i32)
             (block (loop
               (br_if 1 (i32.ge_s (local.get 1) (local.get 0)))
               (local.set 2 (i32.add (local.get 2) (i32.div_s (local.get 1) (i32.const 4))))
               (local.set 1 (i32.add (local.get 1) (i32.const 3)))
               (br 0)))
             (local.get 2)))"#,
    );
    for x in [0, 1, 2, 3, 10, 100, 1000, -5] {
        agree(&wasm, &[Value::I32(x)], "loop");
    }
}
