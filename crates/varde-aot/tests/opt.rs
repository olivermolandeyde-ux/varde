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
    agree_with(wasm, args, what, false);
}

/// As `agree`; `typed` compiles with the typed-memory assumption.
fn agree_with(wasm: &[u8], args: &[Value], what: &str, typed: bool) {
    let mut interp = Instance::load(wasm, 1_000_000).expect("loads");
    let mut aot = X86::new_with(wasm, 0, typed).expect("compiles");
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
fn an_unread_load_is_dropped_only_under_the_typed_memory_assumption() {
    // The load is out of bounds and nobody reads it: WebAssembly says trap, a
    // module that keeps its memory typed (the Varde compiler's) has no such
    // load, and its inlined helpers leave unread header loads behind (D151).
    let wasm = module(
        r#"(module (memory 1)
  (func (export "f") (param i32) (result i32)
    (drop (i32.load (local.get 0)))
    (i32.const 7)))"#,
    );
    let mut plain = X86::new_with(&wasm, 0, false).expect("compiles");
    let mut typed = X86::new_with(&wasm, 0, true).expect("compiles");
    let outside = 1u64 << 20;
    let seven = |r: Result<Vec<varde_wasm::Value>, String>| bits(r.expect("runs")[0]);
    assert!(
        plain.invoke("f", &[outside]).is_err(),
        "the plain code must trap"
    );
    assert_eq!(seven(typed.invoke("f", &[outside])), 7);
    // Inside the memory both give the same answer.
    assert_eq!(seven(plain.invoke("f", &[8])), 7);
    assert_eq!(seven(typed.invoke("f", &[8])), 7);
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

const PROBES: [i64; 17] = [
    0,
    1,
    -1,
    2,
    -2,
    10,
    -10,
    3_037_000_499,
    3_037_000_500,
    -3_037_000_500,
    1 << 31,
    1 << 32,
    i64::MAX,
    i64::MIN,
    i64::MAX - 1,
    i64::MIN + 1,
    1 << 62,
];

/// The checked arithmetic of the Varde runtime (`rt_add_ovf` and friends), as
/// WebAssembly, with a caller that is not itself a helper.
const CHECKED: &str = r#"(module
  (func $add (param i64 i64) (result i64) (local $r i64)
    (local.set $r (i64.add (local.get 0) (local.get 1)))
    (if (i64.lt_s (i64.and (i64.xor (local.get 0) (local.get $r))
                           (i64.xor (local.get 1) (local.get $r))) (i64.const 0))
      (then unreachable))
    (local.get $r))
  (func $sub (param i64 i64) (result i64) (local $r i64)
    (local.set $r (i64.sub (local.get 0) (local.get 1)))
    (if (i64.lt_s (i64.and (i64.xor (local.get 0) (local.get 1))
                           (i64.xor (local.get 0) (local.get $r))) (i64.const 0))
      (then unreachable))
    (local.get $r))
  (func $mul (param i64 i64) (result i64) (local $r i64)
    (local.set $r (i64.mul (local.get 0) (local.get 1)))
    (if (i32.eqz (i64.eqz (local.get 0)))
      (then
        (if (i32.and (i64.eq (local.get 0) (i64.const -1))
                     (i64.eq (local.get 1) (i64.const -9223372036854775808)))
          (then unreachable))
        (if (i64.ne (i64.div_s (local.get $r) (local.get 0)) (local.get 1))
          (then unreachable))))
    (local.get $r))
  (func (export "add") (param i64 i64) (result i64) (call $add (local.get 0) (local.get 1)))
  (func (export "sub") (param i64 i64) (result i64) (call $sub (local.get 0) (local.get 1)))
  (func (export "mul") (param i64 i64) (result i64) (call $mul (local.get 0) (local.get 1)))
  (func (export "f") (param i64 i64) (result i64)
    (call $add (call $mul (local.get 0) (i64.const 3)) (call $sub (local.get 1) (i64.const 7)))))"#;

fn agree_named(wasm: &[u8], name: &str, args: &[Value]) {
    let mut interp = Instance::load(wasm, 1_000_000).expect("loads");
    let mut aot = X86::new(wasm, 0).expect("compiles");
    let want = interp.invoke(&mut NoHost, name, args);
    let raw: Vec<u64> = args.iter().map(|v| bits(*v)).collect();
    let got = aot.invoke(name, &raw);
    match (want, got) {
        (Ok(w), Ok(g)) => assert_eq!(bits(w[0]), bits(g[0]), "{name} {args:?}"),
        (Err(_), Err(e)) => assert!(e.starts_with("trap "), "{name} {args:?}: {e}"),
        (w, g) => panic!("{name} {args:?}: the interpreter {w:?}, the code {g:?}"),
    }
}

fn overflow_ops(wasm: &[u8]) -> usize {
    let bytes: &'static [u8] = Box::leak(wasm.to_vec().into_boxed_slice());
    let module = varde_wasm::decode(bytes).expect("decodes");
    let program = varde_aot::lower_x86_64(&module).expect("lowers");
    program
        .functions
        .iter()
        .flat_map(|f| &f.blocks)
        .flat_map(|b| &b.insts)
        .filter(|i| {
            matches!(
                i.op,
                varde_aot::Op::Num(
                    varde_aot::I64_ADD_OVERFLOWS
                        | varde_aot::I64_SUB_OVERFLOWS
                        | varde_aot::I64_MUL_OVERFLOWS
                )
            )
        })
        .count()
}

#[test]
fn the_checked_arithmetic_helpers_are_recognised_and_answer_like_the_interpreter() {
    let wasm = module(CHECKED);
    // Three helpers, each inlined into its export and into `f`: at least one
    // overflow test per helper survives.
    assert!(overflow_ops(&wasm) >= 3, "the helpers were not recognised");
    for a in PROBES {
        for b in PROBES {
            for name in ["add", "sub", "mul", "f"] {
                agree_named(&wasm, name, &[Value::I64(a), Value::I64(b)]);
            }
        }
    }
}

#[test]
fn a_helper_that_misses_one_kind_of_overflow_is_not_taken_for_checked_addition() {
    // Traps only on a positive overflow: the negative one wraps silently.
    let wasm = module(
        r#"(module
  (func $bad (param i64 i64) (result i64) (local $r i64)
    (local.set $r (i64.add (local.get 0) (local.get 1)))
    (if (i32.and (i64.gt_s (local.get 0) (i64.const 0))
                 (i32.and (i64.gt_s (local.get 1) (i64.const 0))
                          (i64.lt_s (local.get $r) (i64.const 0))))
      (then unreachable))
    (local.get $r))
  (func (export "add") (param i64 i64) (result i64) (call $bad (local.get 0) (local.get 1))))"#,
    );
    assert_eq!(overflow_ops(&wasm), 0, "a wrong helper was replaced");
    for a in PROBES {
        for b in PROBES {
            agree_named(&wasm, "add", &[Value::I64(a), Value::I64(b)]);
        }
    }
}

fn count_op(wasm: &[u8], op: u8) -> usize {
    let bytes: &'static [u8] = Box::leak(wasm.to_vec().into_boxed_slice());
    let module = varde_wasm::decode(bytes).expect("decodes");
    let program = varde_aot::lower_x86_64(&module).expect("lowers");
    program
        .functions
        .iter()
        .flat_map(|f| &f.blocks)
        .flat_map(|b| &b.insts)
        .filter(|i| matches!(i.op, varde_aot::Op::Num(o) if o == op))
        .count()
}

#[test]
fn division_and_remainder_by_a_constant_use_a_multiplication_and_match_the_interpreter() {
    // Divisors that are not powers of two become a high multiplication (D150);
    // powers of two, 0, -1, 1 and negative ones keep the other paths. Every
    // one of them must answer like the interpreter, at the edges of `i64`.
    for d in [
        3i64,
        5,
        6,
        7,
        10,
        12,
        100,
        1000,
        1_000_003,
        641,
        i64::MAX,
        i64::MAX - 1,
        1 << 40 | 1,
        2,
        8,
        1,
        -1,
        0,
        -3,
        -7,
        i64::MIN,
    ] {
        for op in ["div_s", "rem_s"] {
            let wasm = module(&format!(
                r#"(module (func (export "f") (param i64) (result i64)
                     (i64.{op} (local.get 0) (i64.const {d}))))"#
            ));
            let magic = d >= 3 && !(d as u64).is_power_of_two();
            assert_eq!(
                count_op(&wasm, varde_aot::I64_MULH_S) > 0,
                magic,
                "{op} by {d}: expected the multiplication form: {magic}"
            );
            let extra = [d, d.wrapping_sub(1), d.wrapping_add(1), d.wrapping_neg()];
            for x in I64S.into_iter().chain(PROBES).chain(extra) {
                agree(&wasm, &[Value::I64(x)], &format!("{op} {x} by {d}"));
            }
        }
    }
}

#[test]
fn remainder_compared_with_zero_and_dead_divisions_match_the_interpreter() {
    // `x % 2^k == 0` becomes a mask; the quotient nobody reads goes away, but a
    // division that can trap (by 0, or MIN / -1) must still trap.
    for d in [1i64, 2, 4, 8, 1 << 20, 3, 10, 0, -1] {
        for (op, cmp) in [("rem_s", "eqz"), ("rem_s", "ne"), ("rem_u", "eqz")] {
            let test = if cmp == "eqz" {
                format!("(i64.eqz (i64.{op} (local.get 0) (i64.const {d})))")
            } else {
                format!("(i64.ne (i64.{op} (local.get 0) (i64.const {d})) (i64.const 0))")
            };
            let wasm = module(&format!(
                r#"(module (func (export "f") (param i64) (result i32) {test}))"#
            ));
            for x in I64S {
                agree(&wasm, &[Value::I64(x)], &format!("{op} {cmp} by {d}"));
            }
        }
        let wasm = module(&format!(
            r#"(module (func (export "f") (param i64) (result i64)
                 (drop (i64.div_s (local.get 0) (i64.const {d})))
                 (local.get 0)))"#
        ));
        for x in I64S {
            agree(&wasm, &[Value::I64(x)], &format!("dead div_s by {d}"));
        }
    }
}

#[test]
fn negated_comparisons_are_inverted_for_every_comparison() {
    for (ty, ops) in [
        (
            "i32",
            [
                "eq", "ne", "lt_s", "lt_u", "gt_s", "gt_u", "le_s", "le_u", "ge_s", "ge_u",
            ],
        ),
        (
            "i64",
            [
                "eq", "ne", "lt_s", "lt_u", "gt_s", "gt_u", "le_s", "le_u", "ge_s", "ge_u",
            ],
        ),
    ] {
        for op in ops {
            let wasm = module(&format!(
                r#"(module (func (export "f") (param {ty} {ty}) (result i32)
                     (if (result i32) (i32.eqz ({ty}.{op} (local.get 0) (local.get 1)))
                       (then (i32.const 10)) (else (i32.const 20)))))"#
            ));
            let a: &[i64] = &[0, 1, -1, 5, i64::from(i32::MIN), i64::from(i32::MAX)];
            for &x in a {
                for &y in a {
                    let (vx, vy) = if ty == "i32" {
                        (Value::I32(x as i32), Value::I32(y as i32))
                    } else {
                        (Value::I64(x), Value::I64(y))
                    };
                    agree(&wasm, &[vx, vy], &format!("not {ty}.{op}"));
                }
            }
        }
    }
}

#[test]
fn floats_in_registers_survive_calls_and_loops() {
    // A float that lives across a call must not sit in a register the callee
    // may overwrite; one that does not may.
    let wasm = module(
        r#"(module
          (func $g (param f64) (result f64)
            (f64.add (f64.mul (local.get 0) (f64.const 1.5)) (f64.const 0.25)))
          (func (export "f") (param f64 i32) (result f64)
            (local f64 f64 f64)
            (local.set 2 (f64.const 1.0))
            (local.set 3 (local.get 0))
            (block $done (loop $again
              (br_if $done (i32.eqz (local.get 1)))
              (local.set 4 (call $g (local.get 3)))
              (local.set 3 (f64.sub (f64.mul (local.get 4) (local.get 2)) (local.get 0)))
              (local.set 2 (f64.add (local.get 2) (f64.const 0.5)))
              (local.set 1 (i32.sub (local.get 1) (i32.const 1)))
              (br $again)))
            (f64.add (local.get 3) (local.get 2))))"#,
    );
    for x in [0.0, 1.0, -2.5, 1e10, f64::NAN, f64::INFINITY] {
        for n in [0, 1, 2, 7, 30] {
            agree(
                &wasm,
                &[Value::F64(x.to_bits()), Value::I32(n)],
                "float loop",
            );
        }
    }
}

#[test]
fn repeated_loads_and_tests_are_shared_only_when_nothing_changed_in_between() {
    // A load after a store to the same address must see the stored value; two
    // loads with nothing between them are one; a condition tested twice gives
    // the same branch; a local rewritten between two identical sums is not
    // reused.
    let wasm = module(
        r#"(module (memory 1)
          (func $touch (param i32 i32)
            (i32.store (local.get 1) (local.get 0))
            (if (i32.gt_u (local.get 0) (i32.const 4294967040))
              (then (call $touch (i32.const 0) (local.get 1)))))
          (func (export "f") (param i32 i32 i32) (result i32)
            (local i32 i32 i32 i32)
            (local.set 6 (i32.and (local.get 0) (i32.const 1020)))
            (i32.store (local.get 6) (local.get 0))
            (local.set 3 (i32.load (local.get 6)))
            (local.set 3 (i32.add (local.get 3) (i32.load (local.get 6))))
            (i32.store (local.get 6) (local.get 1))
            (local.set 3 (i32.add (local.get 3) (i32.load (local.get 6))))
            (call $touch (local.get 2) (local.get 6))
            (local.set 3 (i32.add (local.get 3) (i32.load (local.get 6))))
            (if (i32.lt_u (local.get 0) (local.get 1))
              (then
                (if (i32.lt_u (local.get 0) (local.get 1))
                  (then (local.set 3 (i32.add (local.get 3) (i32.const 1000))))
                  (else (local.set 3 (i32.add (local.get 3) (i32.const 2000)))))))
            (local.set 4 (i32.add (local.get 0) (local.get 1)))
            (local.set 0 (i32.add (local.get 0) (i32.const 1)))
            (local.set 5 (i32.add (local.get 0) (local.get 1)))
            (i32.add (i32.add (local.get 3) (local.get 4)) (i32.mul (local.get 5) (i32.const 3)))))"#,
    );
    for a in [0, 1, 5, -3] {
        for b in [0, 2, 5, -7] {
            for c in [0, 9, -1] {
                agree(
                    &wasm,
                    &[Value::I32(a), Value::I32(b), Value::I32(c)],
                    "shared loads",
                );
            }
        }
    }
}

#[test]
fn a_store_only_keeps_a_remembered_load_when_the_bytes_cannot_overlap() {
    // Same base register, different offsets: a store at +4 leaves a load of
    // +0 alone, but a store at +2 (overlapping its bytes), a store of another
    // width at +0, and a store through a different base do not. The answer
    // has to match the interpreter for every address pair, including bases
    // that make the "different" base land on the loaded bytes.
    let wasm = module(
        r#"(module (memory 1)
          (func (export "f") (param i32 i32) (result i32)
            (local i32 i32 i32 i32 i32)
            (local.set 0 (i32.and (local.get 0) (i32.const 1020)))
            (local.set 1 (i32.and (local.get 1) (i32.const 1020)))
            (i32.store (local.get 0) (i32.const 11))
            (local.set 2 (i32.load (local.get 0)))
            (i32.store offset=4 (local.get 0) (i32.const 22))
            (local.set 2 (i32.add (local.get 2) (i32.load (local.get 0))))
            (i32.store offset=2 (local.get 0) (i32.const 33))
            (local.set 2 (i32.add (local.get 2) (i32.load (local.get 0))))
            (i32.store8 (local.get 0) (i32.const 44))
            (local.set 2 (i32.add (local.get 2) (i32.load (local.get 0))))
            (i32.store (local.get 1) (i32.const 55))
            (local.set 2 (i32.add (local.get 2) (i32.load (local.get 0))))
            (i64.store offset=1 (local.get 0) (i64.const 77))
            (local.set 2 (i32.add (local.get 2) (i32.load (local.get 0))))
            (local.get 2)))"#,
    );
    for typed in [false, true] {
        for a in [0, 4, 8, 100, 1020] {
            for b in [0, 1, 2, 3, 4, 5, 6, 8, 100, 1020] {
                agree_with(
                    &wasm,
                    &[Value::I32(a), Value::I32(b)],
                    "store against remembered load",
                    typed,
                );
            }
        }
    }
}

#[test]
fn a_remembered_load_of_every_width_is_dropped_by_an_overlapping_store() {
    // Same base register, so only the byte ranges decide: an 8-byte load is
    // hit by a 4-byte store at +4, a 2-byte load by a 1-byte store at +1, and
    // a 1-byte load by a 4-byte store that ends on it. An 8-byte float load is
    // hit by an integer store (the plain lowering does not know the classes).
    let wasm = module(
        r#"(module (memory 1)
          (func (export "f") (param i32 i64) (result i64)
            (local i64)
            (local.set 0 (i32.and (local.get 0) (i32.const 960)))
            (i64.store (local.get 0) (local.get 1))
            (local.set 2 (i64.load (local.get 0)))
            (i32.store offset=4 (local.get 0) (i32.const 0x1234567))
            (local.set 2 (i64.add (local.get 2) (i64.load (local.get 0))))
            (i32.store16 offset=8 (local.get 0) (i32.const 0xABCD))
            (local.set 2 (i64.add (local.get 2) (i64.load16_u offset=8 (local.get 0))))
            (i32.store8 offset=9 (local.get 0) (i32.const 0x77))
            (local.set 2 (i64.add (local.get 2) (i64.load16_u offset=8 (local.get 0))))
            (i32.store8 offset=16 (local.get 0) (i32.const 0x55))
            (local.set 2 (i64.add (local.get 2) (i64.load8_u offset=16 (local.get 0))))
            (i32.store offset=14 (local.get 0) (i32.const -1))
            (local.set 2 (i64.add (local.get 2) (i64.load8_u offset=16 (local.get 0))))
            (f64.store offset=24 (local.get 0) (f64.const 1.5))
            (local.set 2 (i64.add (local.get 2) (i64.load offset=24 (local.get 0))))
            (i32.store offset=28 (local.get 0) (i32.const 7))
            (i64.add (local.get 2) (i64.load offset=24 (local.get 0)))))"#,
    );
    for a in [0, 8, 64, 960] {
        for x in [0i64, 1, -1, 0x1122_3344_5566_7788] {
            agree(
                &wasm,
                &[Value::I32(a), Value::I64(x)],
                "overlapping store of every width",
            );
        }
    }
}

#[test]
fn float_subtract_and_divide_keep_their_operand_order_whatever_registers_they_get() {
    // The result may share a register with either operand (the right one when
    // that operand dies here); `a - b` and `a / b` must not turn into `b - a`.
    let wasm = module(
        r#"(module
          (func (export "f") (param f64 f64 f64) (result f64)
            (f64.add
              (f64.sub (local.get 0) (f64.mul (local.get 1) (local.get 2)))
              (f64.div (local.get 1) (f64.add (local.get 0) (local.get 2)))))
          (func (export "g") (param f64 f64 f64) (result f64)
            (f64.sub
              (f64.div (local.get 0) (f64.add (local.get 1) (f64.const 0.25)))
              (f64.sub (local.get 2) (f64.mul (local.get 0) (local.get 1))))))"#,
    );
    for a in [0.5f64, -3.0, 7.25] {
        for b in [1.5f64, 2.0, -0.125] {
            for c in [4.0f64, -9.5, 0.75] {
                let args = [
                    Value::F64(a.to_bits()),
                    Value::F64(b.to_bits()),
                    Value::F64(c.to_bits()),
                ];
                agree_named(&wasm, "f", &args);
                agree_named(&wasm, "g", &args);
            }
        }
    }
}

#[test]
fn without_the_typed_assumption_a_float_store_still_invalidates_an_integer_load() {
    // The typed lowering may keep integer loads across float stores; the
    // ordinary one must not (the same bytes can be read as either).
    let wasm = module(
        r#"(module (memory 1)
          (func (export "f") (param i32 f64) (result i32)
            (local i32)
            (local.set 0 (i32.and (local.get 0) (i32.const 1016)))
            (i32.store (local.get 0) (i32.const 5))
            (local.set 2 (i32.load (local.get 0)))
            (f64.store (local.get 0) (local.get 1))
            (i32.add (local.get 2) (i32.load (local.get 0)))))"#,
    );
    for a in [0, 8, 1016] {
        for x in [0.0, 1.5, -3.25e300] {
            agree(
                &wasm,
                &[Value::I32(a), Value::F64(f64::to_bits(x))],
                "float store over integer load",
            );
        }
    }
}

#[test]
fn a_branch_on_a_non_boolean_does_not_make_its_value_one() {
    // `if x` takes the branch for any non-zero x; a later identical load of x
    // must still give x, not 1.
    let wasm = module(
        r#"(module (memory 1)
          (func (export "f") (param i32 i32) (result i32)
            (local i32)
            (local.set 2 (i32.and (local.get 0) (i32.const 1020)))
            (i32.store (local.get 2) (local.get 1))
            (if (result i32) (i32.load (local.get 2))
              (then (i32.add (i32.load (local.get 2)) (i32.const 100)))
              (else (i32.add (i32.load (local.get 2)) (i32.const 200))))))"#,
    );
    for a in [0, 4, 8, 1020] {
        for b in [0, 1, 2, 7, -1, 123456] {
            agree(&wasm, &[Value::I32(a), Value::I32(b)], "branch on a load");
        }
    }
}

#[test]
fn a_multiply_guarded_by_branches_becomes_one_overflow_test_and_only_that_shape() {
    let guarded = |zero_test: &str| {
        module(&format!(
            r#"(module (func (export "f") (param i64 i64) (result i64)
              (local $p i64)
              (local.set $p (i64.mul (local.get 0) (local.get 1)))
              (if {zero_test}
                (then
                  (if (i32.and (i64.eq (local.get 0) (i64.const -1))
                               (i64.eq (local.get 1) (i64.const -9223372036854775808)))
                    (then unreachable))
                  (if (i64.ne (i64.div_s (local.get $p) (local.get 0)) (local.get 1))
                    (then unreachable))))
              (local.get $p)))"#
        ))
    };
    let right = guarded("(i64.ne (local.get 0) (i64.const 0))");
    // The guards run when the first factor is zero: a division by zero traps
    // there, and nothing is checked otherwise. It must not be taken for a
    // multiply check.
    let wrong = guarded("(i64.eqz (local.get 0))");
    for a in I64S {
        for b in I64S {
            agree(&right, &[Value::I64(a), Value::I64(b)], "checked multiply");
            agree(&wrong, &[Value::I64(a), Value::I64(b)], "inverted guard");
        }
    }
}

fn call_count(wasm: &[u8]) -> usize {
    let bytes: &'static [u8] = Box::leak(wasm.to_vec().into_boxed_slice());
    let module = varde_wasm::decode(bytes).expect("decodes");
    let program = varde_aot::lower_x86_64(&module).expect("lowers");
    program
        .functions
        .iter()
        .flat_map(|f| &f.blocks)
        .flat_map(|b| &b.insts)
        .filter(|i| matches!(i.op, varde_aot::Op::Call(_)))
        .count()
}

#[test]
fn a_small_self_recursive_function_gets_one_copy_of_itself_and_still_agrees() {
    // fib calls itself twice; each call is replaced by a copy of the body, so
    // four calls are left (D153). A function that also calls another function
    // is left alone.
    let fib = module(
        r#"(module (func $fib (export "f") (param i32) (result i32)
             (if (result i32) (i32.lt_s (local.get 0) (i32.const 2))
               (then (local.get 0))
               (else (i32.add
                 (call $fib (i32.sub (local.get 0) (i32.const 1)))
                 (call $fib (i32.sub (local.get 0) (i32.const 2))))))))"#,
    );
    assert_eq!(
        call_count(&fib),
        4,
        "one level of the recursion is unrolled"
    );
    for n in -3..22 {
        agree(&fib, &[Value::I32(n)], &format!("fib {n}"));
    }
    // A recursion with a side effect on memory in each frame keeps its order.
    let count = module(
        r#"(module (memory 1)
             (func $f (export "f") (param i32) (result i32)
               (if (result i32) (i32.le_s (local.get 0) (i32.const 0))
                 (then (i32.load (i32.const 0)))
                 (else
                   (i32.store (i32.const 0) (i32.add (i32.load (i32.const 0)) (local.get 0)))
                   (call $f (i32.sub (local.get 0) (i32.const 1)))))))"#,
    );
    assert_eq!(
        call_count(&count),
        1,
        "one call site, one copy, one call left"
    );
    for n in -2..12 {
        agree(&count, &[Value::I32(n)], &format!("count {n}"));
    }
    let other = module(
        r#"(module
             (func $g (param i32) (result i32) (i32.add (local.get 0) (i32.const 1)))
             (func $f (export "f") (param i32) (result i32)
               (if (result i32) (i32.le_s (local.get 0) (i32.const 0))
                 (then (i32.const 0))
                 (else (call $g (call $f (i32.sub (local.get 0) (i32.const 1))))))))"#,
    );
    for n in -2..12 {
        agree(&other, &[Value::I32(n)], &format!("other {n}"));
    }
}
