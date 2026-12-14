// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Dead-store elimination in the block graph (`src/dce.rs`): what it removes
//! and what it must keep. Behaviour is covered by the specification corpus and
//! the fuzz tests, which run every function through the pass.

#[path = "../../varde-wasm/tests/support/wast.rs"]
mod wast;
#[path = "../../varde-wasm/tests/support/wat.rs"]
mod wat;

use varde_aot::{Op, Program, Terminator};
use wast::S;

fn lower(src: &str) -> Program {
    let forms = wast::parse(&wast::lex(src).expect("lex")).expect("parse");
    let S::List(items) = &forms[0] else {
        panic!("not a module")
    };
    let wasm = wat::assemble(&items[1..]).expect("assemble");
    let bytes: &'static [u8] = Box::leak(wasm.into_boxed_slice());
    let module = varde_wasm::decode(bytes).expect("decode");
    // The pass under test is the dead-store elimination of the front end; the
    // optimiser would fold these tiny functions away and hide it.
    varde_aot::lower_unoptimized(&module).expect("lowers")
}

fn consts(program: &Program) -> usize {
    program.functions[0]
        .blocks
        .iter()
        .flat_map(|b| &b.insts)
        .filter(|i| matches!(i.op, Op::Const(_)))
        .count()
}

#[test]
fn a_local_that_is_never_read_costs_no_instruction() {
    let program = lower(
        r#"(module (func (export "f") (param i32) (result i32) (local i32 i32)
             (local.get 0)))"#,
    );
    assert_eq!(consts(&program), 0, "{:#?}", program.functions[0].blocks[0]);
}

#[test]
fn a_local_that_is_read_keeps_its_initial_value() {
    // The zero is observable: the local is read before any write.
    let program = lower(
        r#"(module (func (export "f") (param i32) (result i32) (local i32)
             (i32.add (local.get 0) (local.get 1))))"#,
    );
    assert_eq!(consts(&program), 1);
}

#[test]
fn a_trapping_instruction_is_kept_even_when_its_result_is_unused() {
    let program = lower(
        r#"(module (func (export "f") (param i32 i32)
             (drop (i32.div_s (local.get 0) (local.get 1)))))"#,
    );
    let kept = program.functions[0]
        .blocks
        .iter()
        .flat_map(|b| &b.insts)
        .any(|i| matches!(i.op, Op::Num(0x6D)));
    assert!(kept, "division by zero must still trap");
}

#[test]
fn a_loop_keeps_the_values_that_cross_its_back_edge() {
    let program = lower(
        r#"(module (func (export "f") (param $n i32) (result i32) (local $s i32)
             (block (loop
               (br_if 1 (i32.eqz (local.get $n)))
               (local.set $s (i32.add (local.get $s) (local.get $n)))
               (local.set $n (i32.sub (local.get $n) (i32.const 1)))
               (br 0)))
             (local.get $s)))"#,
    );
    // `$s` starts at zero and is read on the first iteration.
    assert!(consts(&program) >= 1);
    let returns = program.functions[0]
        .blocks
        .iter()
        .any(|b| matches!(&b.term, Terminator::Return(v) if v.len() == 1));
    assert!(returns);
}
