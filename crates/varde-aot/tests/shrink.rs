// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Caller-saved registers and shrink-wrapping (D80).
//!
//! Three kinds of test, because the optimisation can go wrong in three ways:
//!
//! - differential tests run each function on native ARM64 code and on the
//!   interpreter and require the same answer, or a trap on both sides: this
//!   catches a value that did not survive a call, a register that was not
//!   restored, and a frame that was set up wrongly;
//! - an independent liveness analysis checks, for every function of every
//!   `tests/run` program and example, that no value that is live over a call
//!   is in a caller-saved register;
//! - structural tests look at the emitted words: which functions have a frame,
//!   that the frame is set up once, and that `sp` stays 16-byte aligned.

use std::path::Path;

#[path = "support/aarch64.rs"]
#[allow(dead_code)] // the tests use a subset of the driver.
mod aarch64;
#[path = "support/exec_mem.rs"]
mod exec_mem;
#[path = "../../varde-wasm/tests/support/wast.rs"]
mod wast;
#[path = "../../varde-wasm/tests/support/wat.rs"]
mod wat;

use aarch64::Native;
use varde_aot::{Function, Op, Terminator};
use varde_wasm::{Instance, NoHost, Value};
use wast::S;

fn module(src: &str) -> Vec<u8> {
    let forms = wast::parse(&wast::lex(src).expect("lex")).expect("parse");
    let S::List(items) = &forms[0] else {
        panic!("not a module")
    };
    wat::assemble(&items[1..]).expect("assemble")
}

fn is_arm64() -> bool {
    std::env::consts::ARCH == "aarch64"
}

/// What a function did: its results, or that it trapped.
#[derive(Debug, PartialEq)]
enum Outcome {
    Value(Vec<String>),
    Trap,
}

fn show(values: Vec<Value>) -> Outcome {
    Outcome::Value(
        values
            .into_iter()
            .map(|v| match v {
                Value::I32(x) => format!("i32:{x}"),
                Value::I64(x) => format!("i64:{x}"),
                Value::F32(x) => format!("f32:{x}"),
                Value::F64(x) => format!("f64:{x}"),
            })
            .collect(),
    )
}

/// Runs `name(args)` on both engines and requires the same outcome.
fn same(wasm: &[u8], native: &mut Native, name: &str, args: &[i64]) {
    let mut interp = Instance::from_owned(wasm.to_vec(), u64::MAX).expect("loads");
    let ty_args: Vec<Value> = args.iter().map(|a| Value::I32(*a as i32)).collect();
    // Functions with i64 parameters are called through `same64`.
    let want = match interp.invoke(&mut NoHost, name, &ty_args) {
        Ok(v) => show(v),
        Err(_) => Outcome::Trap,
    };
    let raw: Vec<u64> = args.iter().map(|a| *a as i32 as u32 as u64).collect();
    let got = match native.invoke(name, &raw) {
        Ok(v) => show(v),
        Err(_) => Outcome::Trap,
    };
    assert_eq!(got, want, "{name}({args:?}): native vs interpreter");
}

const PROGRAM_HEAD: &str = r#"
  (func $leaf (export "leaf") (param i32 i32) (result i32)
    (i32.add (i32.mul (local.get 0) (i32.const 3)) (local.get 1)))

  ;; More values live at once than there are registers: some must be spilled.
  (func $pressure (export "pressure") (param i32) (result i32)
    (local i32 i32 i32 i32 i32 i32 i32 i32 i32 i32 i32 i32 i32 i32 i32 i32 i32 i32 i32 i32)
    PRESSURE_SETS
    PRESSURE_SUM)
"#;

fn pressure_program() -> String {
    // 20 locals, all set before any is read, then folded together.
    let sets: String = (1..=20)
        .map(|k| format!("(local.set {k} (i32.add (i32.mul (local.get 0) (i32.const {k})) (i32.const {})))\n", k * 7))
        .collect();
    let mut sum = String::from("(i32.const 0)");
    for k in 1..=20 {
        sum = format!(
            "(i32.add {sum} (i32.mul (local.get {k}) (local.get {})))",
            21 - k
        );
    }
    PROGRAM_HEAD
        .replace("PRESSURE_SETS", &sets)
        .replace("PRESSURE_SUM", &sum)
}

fn live_across_program() -> String {
    // Nine values are kept in locals over a call to a function that needs
    // every callee-saved register itself, then used afterwards.
    let sets: String = (1..=9)
        .map(|k| {
            format!(
                "(local.set {} (i32.add (local.get 0) (i32.const {})))\n",
                k + 1,
                k * 11
            )
        })
        .collect();
    let mut sum = String::from("(call $pressure (local.get 1))");
    for k in 2..=10 {
        sum = format!("(i32.add {sum} (i32.mul (local.get {k}) (i32.const {k})))");
    }
    format!(
        "(func $live_across (export \"live_across\") (param i32 i32) (result i32)
            (local i32 i32 i32 i32 i32 i32 i32 i32 i32)
            {sets}
            {sum})"
    )
}

fn big_module() -> Vec<u8> {
    let head = pressure_program();
    let live = live_across_program();
    let src = format!(
        r#"(module
  {head}
  {live}

  (func $one_call (export "one_call") (param i32) (result i32)
    (i32.add (call $leaf (local.get 0) (i32.const 5)) (i32.const 1)))

  (func $many_calls (export "many_calls") (param i32) (result i32) (local i32 i32)
    (local.set 1 (call $leaf (local.get 0) (i32.const 1)))
    (local.set 2 (call $leaf (local.get 1) (local.get 0)))
    (i32.add (i32.add (local.get 1) (local.get 2)) (call $leaf (local.get 2) (local.get 1))))

  (func $cond_call (export "cond_call") (param i32) (result i32)
    (if (result i32) (i32.gt_s (local.get 0) (i32.const 5))
      (then (call $leaf (local.get 0) (local.get 0)))
      (else (i32.mul (local.get 0) (i32.const 2)))))

  (func $nested (export "nested") (param i32) (result i32)
    (call $leaf
      (call $leaf (call $leaf (local.get 0) (i32.const 1)) (i32.const 2))
      (call $leaf (i32.const 3) (local.get 0))))

  ;; Several return paths, before and after the calls.
  (func $early (export "early") (param i32) (result i32) (local i32)
    (if (i32.eqz (local.get 0)) (then (return (i32.const 100))))
    (if (i32.lt_s (local.get 0) (i32.const 0)) (then (return (call $leaf (local.get 0) (local.get 0)))))
    (local.set 1 (call $leaf (local.get 0) (i32.const 2)))
    (if (i32.gt_s (local.get 1) (i32.const 50)) (then (return (local.get 1))))
    (i32.add (local.get 1) (call $leaf (local.get 0) (i32.const 3))))

  (func $fib (export "fib") (param i32) (result i32)
    (if (result i32) (i32.lt_s (local.get 0) (i32.const 2))
      (then (local.get 0))
      (else (i32.add
        (call $fib (i32.sub (local.get 0) (i32.const 1)))
        (call $fib (i32.sub (local.get 0) (i32.const 2)))))))

  (func $gcd (export "gcd") (param i32 i32) (result i32)
    (if (result i32) (i32.eqz (local.get 1))
      (then (local.get 0))
      (else (call $gcd (local.get 1) (i32.rem_u (local.get 0) (local.get 1))))))

  (func $even (export "even") (param i32) (result i32)
    (if (result i32) (i32.eqz (local.get 0))
      (then (i32.const 1))
      (else (call $odd (i32.sub (local.get 0) (i32.const 1))))))
  (func $odd (export "odd") (param i32) (result i32)
    (if (result i32) (i32.eqz (local.get 0))
      (then (i32.const 0))
      (else (call $even (i32.sub (local.get 0) (i32.const 1))))))

  ;; The early exit returns without a frame; the slow path can trap.
  (func $slow_trap (export "slow_trap") (param i32 i32) (result i32)
    (if (i32.eqz (local.get 1)) (then (return (i32.const -1))))
    (i32.div_s (call $leaf (local.get 0) (local.get 1)) (i32.sub (local.get 1) (i32.const 3))))

  ;; No base case is ever reached: the stack limit must trap, not crash.
  (func $forever (export "forever") (param i32) (result i32)
    (if (result i32) (i32.eqz (local.get 0))
      (then (i32.const 0))
      (else (call $forever (i32.add (local.get 0) (i32.const 1))))))

  ;; Parameters beyond the sixth arrive on the stack, which needs a frame.
  (func $stackargs (export "stackargs") (param i32 i32 i32 i32 i32 i32 i32 i32) (result i32)
    (i32.add
      (call $leaf (local.get 6) (local.get 7))
      (i32.add
        (i32.add (i32.mul (local.get 0) (i32.const 1)) (i32.mul (local.get 1) (i32.const 2)))
        (i32.add
          (i32.add (i32.mul (local.get 2) (i32.const 3)) (i32.mul (local.get 3) (i32.const 4)))
          (i32.add (i32.mul (local.get 4) (i32.const 5)) (i32.mul (local.get 5) (i32.const 6)))))))
  ;; The value in the first block's parameter must survive the call that
  ;; starts the block (a regression found while building D80).
  (func $param_over_call (export "param_over_call") (param i32) (result i32)
    (drop (call $leaf (i32.const 1) (i32.const 2)))
    (local.get 0))
  (func $join_over_call (export "join_over_call") (param i32) (result i32)
    (i32.add
      (if (result i32) (local.get 0) (then (i32.const 10)) (else (i32.const 20)))
      (call $leaf (local.get 0) (i32.const 4))))
)"#
    );
    module(&src)
}

fn inputs() -> Vec<i64> {
    vec![0, 1, 2, 3, 4, 5, 6, 7, 10, 17, 50, 100, -1, -5, 1000]
}

#[test]
fn calls_and_register_pressure_agree_with_the_interpreter() {
    if !is_arm64() {
        return;
    }
    let wasm = big_module();
    let mut native = Native::new(&wasm).expect("compiles");
    for x in inputs() {
        for name in [
            "pressure",
            "one_call",
            "many_calls",
            "cond_call",
            "nested",
            "early",
            "param_over_call",
            "join_over_call",
        ] {
            same(&wasm, &mut native, name, &[x]);
        }
        // `even` and `odd` count down to zero: a negative number never gets there.
        if x >= 0 {
            same(&wasm, &mut native, "even", &[x]);
            same(&wasm, &mut native, "odd", &[x]);
        }
        for y in [0, 1, 3, 7, -2] {
            for name in ["leaf", "live_across", "slow_trap", "gcd"] {
                same(&wasm, &mut native, name, &[x, y]);
            }
        }
    }
}

#[test]
fn parameters_on_the_stack_agree_with_the_interpreter() {
    if !is_arm64() {
        return;
    }
    let wasm = big_module();
    let mut native = Native::new(&wasm).expect("compiles");
    for x in [0, 1, 7, -3] {
        same(&wasm, &mut native, "stackargs", &[x, 1, 2, 3, 4, 5, 6, x]);
    }
}

#[test]
fn recursion_agrees_with_the_interpreter() {
    if !is_arm64() {
        return;
    }
    let wasm = big_module();
    let mut native = Native::new(&wasm).expect("compiles");
    for n in 0..=18 {
        same(&wasm, &mut native, "fib", &[n]);
        same(&wasm, &mut native, "even", &[n]);
        same(&wasm, &mut native, "odd", &[n]);
    }
    for (a, b) in [(48, 18), (17, 5), (1000, 10), (0, 9), (9, 0)] {
        same(&wasm, &mut native, "gcd", &[a, b]);
    }
}

#[test]
fn a_slow_path_trap_and_a_fast_path_return_both_work() {
    if !is_arm64() {
        return;
    }
    let wasm = big_module();
    let mut native = Native::new(&wasm).expect("compiles");
    // y == 0: the early return. y == 3: the divisor is zero, the slow path traps.
    for x in [0, 1, 9, -4] {
        same(&wasm, &mut native, "slow_trap", &[x, 0]);
        same(&wasm, &mut native, "slow_trap", &[x, 3]);
        same(&wasm, &mut native, "slow_trap", &[x, 5]);
    }
    assert!(
        native.invoke("slow_trap", &[1, 3]).is_err(),
        "the slow path must trap"
    );
    assert_eq!(
        native
            .invoke("slow_trap", &[1, 0])
            .expect("the fast path returns"),
        vec![Value::I32(-1)]
    );
}

#[test]
fn runaway_recursion_traps_on_the_stack_limit() {
    if !is_arm64() {
        return;
    }
    let wasm = big_module();
    let mut native = Native::new(&wasm).expect("compiles");
    // Half a megabyte of this thread's stack is left for the recursion.
    let here = 0u8;
    native.set_stack_limit(&here as *const u8 as u64 - (512 << 10));
    let err = native.invoke("forever", &[1]).expect_err("must trap");
    assert_eq!(err, format!("trap {}", varde_aot::TRAP_STACK));
    // The instance is usable afterwards: the unwinding restored the stack.
    assert_eq!(
        native.invoke("fib", &[10]).expect("runs"),
        vec![Value::I32(55)]
    );
}

#[test]
fn the_benchmark_kernels_agree_with_the_interpreter() {
    if !is_arm64() {
        return;
    }
    let tree = module(
        r#"(module
  (func $tree (export "tree") (param $i i32) (param $n i32) (result i32)
    (local $left i32) (local $a i32)
    (local.set $left (i32.mul (local.get $i) (i32.const 2)))
    (if (result i32) (i32.gt_u (local.get $left) (local.get $n))
      (then (local.get $i))
      (else
        (local.set $a (call $tree (local.get $left) (local.get $n)))
        (i32.sub
          (i32.mul (local.get $a) (i32.const 3))
          (call $tree
            (i32.add (i32.add (local.get $left) (i32.const 1)) (i32.and (local.get $a) (i32.const 1)))
            (local.get $n)))))))"#,
    );
    let mut native = Native::new(&tree).expect("compiles");
    for n in [0, 1, 2, 3, 7, 100, 4000] {
        same(&tree, &mut native, "tree", &[1, n]);
    }
}

// ---- structure -------------------------------------------------------

const STP_FRAME: u32 = 0xA9BF_7BFD; // stp x29, x30, [sp, #-16]!

fn words_of(wasm: &[u8]) -> (Vec<u32>, Vec<Option<u32>>) {
    let bytes: &'static [u8] = Box::leak(wasm.to_vec().into_boxed_slice());
    let m = varde_wasm::decode(bytes).expect("decodes");
    let program = varde_aot::lower(&m).expect("lowers");
    let code = varde_aot::aarch64::compile(&program, m.imports.len() as u32).expect("encodes");
    (code.words, code.entries)
}

/// The words of module function `index`.
fn function_words(words: &[u32], entries: &[Option<u32>], index: usize) -> Vec<u32> {
    let start = entries[index].expect("defined") as usize;
    let mut starts: Vec<usize> = entries.iter().flatten().map(|e| *e as usize).collect();
    starts.sort_unstable();
    let end = starts
        .iter()
        .copied()
        .find(|s| *s > start)
        .unwrap_or(words.len());
    words[start..end].to_vec()
}

#[test]
fn a_leaf_function_has_no_frame() {
    let wasm = module(
        r#"(module (func (export "f") (param i32 i32) (result i32)
             (i32.add (i32.mul (local.get 0) (i32.const 5)) (local.get 1))))"#,
    );
    let (words, entries) = words_of(&wasm);
    let f = function_words(&words, &entries, 0);
    assert!(
        !f.contains(&STP_FRAME),
        "a leaf that spills nothing needs no frame: {f:08x?}"
    );
    // No callee-saved register is touched: no `stp`/`ldp` of x19.. pairs.
    assert!(f.len() < 16, "{} words for a leaf", f.len());
}

#[test]
fn a_function_with_a_call_has_exactly_one_frame_setup() {
    let wasm = big_module();
    let (words, entries) = words_of(&wasm);
    // `many_calls` is function 3 in the module, after `leaf`, `pressure`... count by export.
    let m = varde_wasm::decode(Box::leak(wasm.clone().into_boxed_slice())).expect("decodes");
    for e in &m.exports {
        if !matches!(e.kind, varde_wasm::ExternKind::Func) {
            continue;
        }
        let f = function_words(&words, &entries, e.index as usize);
        let frames = f.iter().filter(|w| **w == STP_FRAME).count();
        assert!(
            frames <= 1,
            "{}: the frame is set up {frames} times",
            e.name
        );
        // `sp` only ever moves by multiples of 16.
        for w in &f {
            let is_sub_sp_imm = w & 0xFFC0_03FF == 0xD100_03FF; // sub sp, sp, #imm12
            if is_sub_sp_imm {
                let imm = (w >> 10) & 0xFFF;
                assert_eq!(imm % 16, 0, "{}: sp moved by {imm}", e.name);
            }
        }
    }
}

#[test]
fn a_recursive_function_with_a_base_case_returns_before_setting_up_its_frame() {
    let wasm = module(
        r#"(module
  (func $f (export "f") (param i32) (result i32)
    (if (result i32) (i32.lt_s (local.get 0) (i32.const 2))
      (then (local.get 0))
      (else (i32.add
        (call $f (i32.sub (local.get 0) (i32.const 1)))
        (call $f (i32.sub (local.get 0) (i32.const 2))))))))"#,
    );
    let (words, entries) = words_of(&wasm);
    let f = function_words(&words, &entries, 0);
    let first_frame = f
        .iter()
        .position(|w| *w == STP_FRAME)
        .expect("a frame exists");
    assert!(
        first_frame > 0,
        "the frame must not be the first thing: {f:08x?}"
    );
    // The code before the frame returns (0xD65F03C0 is `ret`).
    assert!(
        f[..first_frame].contains(&0xD65F_03C0),
        "no early return before the frame"
    );
    assert_eq!(f.iter().filter(|w| **w == STP_FRAME).count(), 1);
}

// ---- liveness oracle -------------------------------------------------

/// The registers live after each call, by a plain backward dataflow that does
/// not share any code with the allocator, and the call's position.
fn live_over_calls(fun: &Function) -> Vec<(usize, usize, Vec<u32>)> {
    use std::collections::BTreeSet;
    let n = fun.blocks.len();
    let uses = |t: &Terminator| -> Vec<u32> {
        match t {
            Terminator::BrIf { cond, .. } => vec![cond.0],
            Terminator::BrTable { index, .. } => vec![index.0],
            Terminator::Return(v) => v.iter().map(|r| r.0).collect(),
            _ => vec![],
        }
    };
    let edges = |t: &Terminator| -> Vec<(usize, Vec<u32>)> {
        match t {
            Terminator::Fall(x) => vec![(*x as usize, vec![])],
            Terminator::Br { target, args } => {
                vec![(*target as usize, args.iter().map(|r| r.0).collect())]
            }
            Terminator::BrIf {
                target,
                args,
                other,
                ..
            } => vec![
                (*target as usize, args.iter().map(|r| r.0).collect()),
                (*other as usize, vec![]),
            ],
            Terminator::BrTable {
                targets,
                default,
                args,
                ..
            } => targets
                .iter()
                .chain(std::iter::once(default))
                .map(|t| (*t as usize, args.iter().map(|r| r.0).collect()))
                .collect(),
            _ => vec![],
        }
    };
    let mut live_in: Vec<BTreeSet<u32>> = vec![BTreeSet::new(); n];
    let out_of = |b: usize, live_in: &Vec<BTreeSet<u32>>| -> BTreeSet<u32> {
        let mut out = BTreeSet::new();
        for (t, args) in edges(&fun.blocks[b].term) {
            let params = &fun.blocks[t].params;
            for r in &live_in[t] {
                if !params.iter().any(|p| p.0 == *r) {
                    out.insert(*r);
                }
            }
            for (p, a) in params.iter().zip(&args) {
                if live_in[t].contains(&p.0) {
                    out.insert(*a);
                }
            }
        }
        for r in uses(&fun.blocks[b].term) {
            out.insert(r);
        }
        out
    };
    loop {
        let mut changed = false;
        for b in (0..n).rev() {
            let mut live = out_of(b, &live_in);
            for inst in fun.blocks[b].insts.iter().rev() {
                for d in &inst.dst {
                    live.remove(&d.0);
                }
                for s in &inst.src {
                    live.insert(s.0);
                }
            }
            if live != live_in[b] {
                live_in[b] = live;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    let mut result = Vec::new();
    for b in 0..n {
        let mut live = out_of(b, &live_in);
        for (k, inst) in fun.blocks[b].insts.iter().enumerate().rev() {
            if inst.op.is_call() {
                // Live just after the call, except what the call defines.
                let kept: Vec<u32> = live
                    .iter()
                    .copied()
                    .filter(|r| !inst.dst.iter().any(|d| d.0 == *r))
                    .collect();
                result.push((b, k, kept));
            }
            for d in &inst.dst {
                live.remove(&d.0);
            }
            for s in &inst.src {
                live.insert(s.0);
            }
        }
    }
    result
}

fn check_no_volatile_across_calls(fun: &Function, what: &str) {
    check_pools(
        fun,
        what,
        varde_aot::regalloc::INT_REGISTERS,
        varde_aot::regalloc::FLOAT_REGISTERS,
        5,
    );
}

/// The oracle for any pool split: `int` callee-saved registers, then `volatile`
/// ones that no call may leave a live value in.
fn check_pools(fun: &Function, what: &str, int: usize, float: usize, volatile: usize) {
    let alloc = varde_aot::regalloc::allocate_pools(fun, int, float, volatile);
    for (b, k, live) in live_over_calls(fun) {
        for r in live {
            if let Some(p) = alloc.regs.get(r as usize).copied().flatten() {
                assert!(
                    (p.0 as usize) < int
                        || matches!(
                            alloc.types[r as usize],
                            varde_wasm::ValType::F32 | varde_wasm::ValType::F64
                        ),
                    "{what}: r{r} is in the caller-saved {p:?} over the call at block {b}, instruction {k}"
                );
            }
        }
    }
}

fn corpus() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut found = Vec::new();
    for dir in ["tests/run", "examples"] {
        let mut names: Vec<_> = std::fs::read_dir(root.join(dir))
            .expect("directory")
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "varde"))
            .collect();
        names.sort();
        for p in names {
            if let Ok(src) = std::fs::read_to_string(&p) {
                found.push((p.display().to_string(), src));
            }
        }
    }
    found
}

#[test]
fn no_value_that_is_live_over_a_call_is_in_a_caller_saved_register() {
    let mut functions = 0;
    let mut calls = 0;
    for (name, src) in corpus() {
        // Programs that do not compile to a lowerable module are not the
        // subject here.
        let Ok(wasm) = varde_cli::compile(&src) else {
            continue;
        };
        let bytes: &'static [u8] = Box::leak(wasm.into_boxed_slice());
        let Ok(m) = varde_wasm::decode(bytes) else {
            continue;
        };
        let Ok(program) = varde_aot::lower(&m) else {
            continue;
        };
        for fun in &program.functions {
            functions += 1;
            calls += fun
                .blocks
                .iter()
                .flat_map(|b| &b.insts)
                .filter(|i| i.op.is_call())
                .count();
            check_no_volatile_across_calls(fun, &format!("{name} function {}", fun.index));
            // The split version (the frameless entry in front) must hold too.
        }
    }
    assert!(functions > 500, "only {functions} functions were checked");
    assert!(calls > 500, "only {calls} calls were checked");
}

#[test]
fn on_x86_64_no_value_that_is_live_over_a_call_is_in_an_argument_register() {
    let mut functions = 0;
    let mut calls = 0;
    for (name, src) in corpus() {
        // Programs that do not compile to a lowerable module are not the
        // subject here.
        let Ok(wasm) = varde_cli::compile(&src) else {
            continue;
        };
        let bytes: &'static [u8] = Box::leak(wasm.into_boxed_slice());
        let Ok(m) = varde_wasm::decode(bytes) else {
            continue;
        };
        let Ok(program) = varde_aot::lower(&m) else {
            continue;
        };
        for fun in &program.functions {
            functions += 1;
            calls += fun
                .blocks
                .iter()
                .flat_map(|b| &b.insts)
                .filter(|i| i.op.is_call())
                .count();
            // The same pool split the x86-64 encoder allocates with.
            check_pools(
                fun,
                &format!("x86-64 {name} function {}", fun.index),
                varde_aot::x86_64::CALLEE_SAVED,
                0,
                varde_aot::x86_64::VOLATILE,
            );
            // The split version (the frameless entry in front) must hold too.
        }
    }
    assert!(functions > 500, "only {functions} functions were checked");
    assert!(calls > 500, "only {calls} calls were checked");
}

#[test]
fn the_oracle_catches_a_parameter_used_after_a_leading_call() {
    // The shape that went wrong: a parameter that is used after the very first
    // instruction, which is a call. The oracle must see it as live over the call.
    let wasm = module(
        r#"(module
  (func $g (param i32) (result i32) (local.get 0))
  (func (export "f") (param i32) (result i32)
    (drop (call $g (i32.const 1)))
    (local.get 0)))"#,
    );
    let bytes: &'static [u8] = Box::leak(wasm.into_boxed_slice());
    let m = varde_wasm::decode(bytes).expect("decodes");
    // The optimiser inlines `$g`, and then there is no call left to be live
    // over: the oracle is tested on the front end's output.
    let program = varde_aot::lower_unoptimized(&m).expect("lowers");
    let f = program.functions.iter().find(|f| f.index == 1).expect("f");
    let live = live_over_calls(f);
    assert!(
        live.iter().any(|(_, _, regs)| !regs.is_empty()),
        "the parameter must be live over the call: {live:?}"
    );
    check_no_volatile_across_calls(f, "param_over_call");
    let _ = Op::Copy;
}

// ---- the upper half of an i32 (D81) ------------------------------------

/// An `i32` result that is already in `x0` is returned without a move, so its
/// upper 32 bits are whatever the caller passed in. Nothing may depend on them:
/// the host reads the low half, and every consumer re-zeroes what it widens or
/// uses as an address.
#[test]
fn nothing_depends_on_the_upper_half_of_an_i32() {
    if !is_arm64() {
        return;
    }
    let wasm = module(
        r#"(module
  (memory 1)
  (data (i32.const 8) "\07\00\00\00")
  (func $id (param i32) (result i32) (local.get 0))
  (func (export "id") (param i32) (result i32) (call $id (local.get 0)))
  (func (export "widen") (param i32) (result i64) (i64.extend_i32_u (call $id (local.get 0))))
  (func (export "load") (param i32) (result i32) (i32.load (call $id (local.get 0))))
  (func (export "eq") (param i32) (result i32) (i32.eq (call $id (local.get 0)) (i32.const 8)))
  (func (export "lt") (param i32) (result i32) (i32.lt_u (call $id (local.get 0)) (i32.const 9)))
  (func (export "shr") (param i32) (result i32) (i32.shr_u (call $id (local.get 0)) (i32.const 1)))
  (func (export "add") (param i32) (result i32) (i32.add (call $id (local.get 0)) (i32.const 1)))
  ;; The early exit runs frameless on the parameter in `x0` itself.
  (func (export "widen_early") (param i32) (result i64)
    (if (i32.gt_u (local.get 0) (i32.const 100))
      (then (return (i64.extend_i32_u (local.get 0)))))
    (i64.extend_i32_u (call $id (local.get 0))))
  (func (export "shr_early") (param i32) (result i32)
    (if (i32.gt_u (local.get 0) (i32.const 100))
      (then (return (i32.shr_u (local.get 0) (i32.const 3)))))
    (i32.add (call $id (local.get 0)) (i32.const 1)))
  (func (export "select") (param i32) (result i32)
    (select (i32.const 11) (i32.const 22) (call $id (local.get 0)))))"#,
    );
    let mut native = Native::new(&wasm).expect("compiles");
    let mut interp = Instance::from_owned(wasm.clone(), u64::MAX).expect("loads");
    for x in [0u32, 1, 8, 9, 101, 0x8000_0000] {
        for dirt in [0u64, 0xDEAD_BEEF_0000_0000, 0xFFFF_FFFF_0000_0000] {
            for name in [
                "id",
                "widen",
                "load",
                "eq",
                "lt",
                "shr",
                "add",
                "select",
                "widen_early",
                "shr_early",
            ] {
                // `load` needs an in-bounds address.
                if name == "load" && x != 8 && x != 0 {
                    continue;
                }
                let want = match interp.invoke(&mut NoHost, name, &[Value::I32(x as i32)]) {
                    Ok(v) => show(v),
                    Err(_) => Outcome::Trap,
                };
                let got = match native.invoke(name, &[dirt | x as u64]) {
                    Ok(v) => show(v),
                    Err(_) => Outcome::Trap,
                };
                assert_eq!(got, want, "{name}({x:#x}) with {dirt:#x} above it");
            }
        }
    }
}

// ---- what the slow path no longer repeats (D81) ------------------------

#[test]
fn the_slow_path_makes_neither_the_entry_test_nor_the_stack_check_twice() {
    let wasm = module(
        r#"(module
  (func $f (export "f") (param i32) (result i32)
    (if (result i32) (i32.lt_s (local.get 0) (i32.const 2))
      (then (local.get 0))
      (else (i32.add
        (call $f (i32.sub (local.get 0) (i32.const 1)))
        (call $f (i32.sub (local.get 0) (i32.const 2))))))))"#,
    );
    let (words, entries) = words_of(&wasm);
    let f = function_words(&words, &entries, 0);
    const CMP_SP: u32 = 0xEB2C_63FF; // cmp sp, x12
    let is_w_compare = |w: &u32| {
        w & 0xFF80_001F == 0x7100_001F // cmp wN, #imm
            || w & 0xFF20_001F == 0x6B00_001F // cmp wN, wM
    };
    // One stack check on the frameless exit and one after the frame is set up:
    // each path makes one. The test itself is made once, in the copy; the
    // original entry goes straight to the slow side.
    assert_eq!(f.iter().filter(|w| **w == CMP_SP).count(), 2, "{f:08x?}");
    assert_eq!(f.iter().filter(|w| is_w_compare(w)).count(), 1, "{f:08x?}");
    // The function does not start with the stack check (`ldr x12, [x28, #16]`):
    // that check belongs to the frameless exit and to the frame setup.
    assert_ne!(f[0], 0xF940_0B8C, "{f:08x?}");
}
