// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V7 task 1: every program Varde compiles lowers to basic blocks, and the
//! graph has the invariants the backends rely on.

use std::path::{Path, PathBuf};

use varde_aot::{Block, Function, Program, Terminator, lower};
use varde_wasm::decode;

fn compile(src: &str) -> Vec<u8> {
    varde_cli::compile(src).expect("compiles")
}

fn lower_source(src: &str) -> Program {
    let wasm = compile(src);
    let module = decode(&wasm).expect("decodes");
    lower(&module).expect("lowers")
}

fn run_sources() -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/run");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .expect("tests/run exists")
        .map(|e| e.expect("entry").path())
        .filter(|p| p.extension().is_some_and(|e| e == "varde"))
        .collect();
    files.sort();
    files
}

/// Every edge targets an existing block and passes exactly its parameters;
/// a return passes exactly the function's results.
fn check_function(fun: &Function) {
    assert!(!fun.blocks.is_empty());
    assert_eq!(fun.entry, 0);
    for block in &fun.blocks {
        let params = |id: u32| {
            fun.blocks
                .get(id as usize)
                .unwrap_or_else(|| panic!("block {id} does not exist"))
                .params
                .len()
        };
        match &block.term {
            Terminator::Fall(t) => assert_eq!(params(*t), 0, "Fall to a block with values"),
            Terminator::Br { target, args } => assert_eq!(args.len(), params(*target)),
            Terminator::BrIf {
                target,
                args,
                other,
                ..
            } => {
                assert_eq!(args.len(), params(*target));
                assert_eq!(params(*other), 0);
            }
            Terminator::BrTable {
                targets,
                default,
                args,
                ..
            } => {
                for t in targets {
                    assert_eq!(args.len(), params(*t));
                }
                assert_eq!(args.len(), params(*default));
            }
            Terminator::Return(args) => assert_eq!(args.len(), fun.ty.results.len()),
            Terminator::Unreachable => {}
        }
        check_insts(block, fun);
    }
}

/// Every register is in range, every instruction writes as many registers as
/// it claims types for, and a numeric instruction has its operands.
fn check_insts(block: &Block, fun: &Function) {
    let max = fun
        .blocks
        .iter()
        .flat_map(|b| {
            b.params
                .iter()
                .chain(b.insts.iter().flat_map(|i| i.dst.iter()))
        })
        .map(|r| r.0)
        .max()
        .unwrap_or(0);
    for inst in &block.insts {
        assert_eq!(inst.dst.len(), inst.dst_ty.len());
        for r in inst.src.iter().chain(inst.dst.iter()) {
            assert!(r.0 <= max, "register {} was never defined", r.0);
        }
        if let varde_aot::Op::Num(op) = inst.op {
            let arity = match op {
                0x45 | 0x50 => 1,
                0x46..=0x4f | 0x51..=0x66 => 2,
                0x67..=0x69 => 1,
                0x6a..=0x78 => 2,
                0x79..=0x7b => 1,
                0x7c..=0x8a => 2,
                0x8b..=0x91 => 1,
                0x92..=0x98 => 2,
                0x99..=0x9f => 1,
                0xa0..=0xa6 => 2,
                0xa7..=0xc4 => 1,
                other => panic!("unexpected numeric opcode 0x{other:02x}"),
            };
            assert_eq!(inst.src.len(), arity, "0x{op:02x}");
        }
    }
}

fn has_back_edge(fun: &Function) -> bool {
    fun.blocks.iter().enumerate().any(|(i, b)| match &b.term {
        Terminator::Br { target, .. } => (*target as usize) <= i,
        Terminator::BrIf { target, other, .. } => (*target as usize) <= i || (*other as usize) <= i,
        Terminator::BrTable {
            targets, default, ..
        } => targets.iter().chain([default]).any(|t| (*t as usize) <= i),
        _ => false,
    })
}

#[test]
fn every_run_test_lowers_to_blocks() {
    let files = run_sources();
    assert!(files.len() >= 40, "only {} run tests found", files.len());
    for file in &files {
        let src = std::fs::read_to_string(file).expect("readable source");
        let wasm = varde_cli::compile(&src)
            .unwrap_or_else(|e| panic!("{}: compile failed: {e:?}", file.display()));
        let module = decode(&wasm).expect("decodes");
        let program = lower(&module).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        assert_eq!(
            program.functions.len(),
            module.codes.len(),
            "{}: not every function was lowered",
            file.display()
        );
        for fun in &program.functions {
            check_function(fun);
        }
    }
}

#[test]
fn control_flow_becomes_a_cfg() {
    // The bound is a parameter, so the loop cannot be unrolled away.
    let program = lower_source(
        "fn tel(n: Int) -> Int {\n    var i = 0\n    while i < n { i += 1 }\n    i\n}\n\nfn main() {\n    print(\"\\(tel(3))\")\n}\n",
    );
    // `tel` is one of several functions (the compiler also emits runtime
    // helpers), so the loop is looked for across all of them.
    assert!(
        program.functions.iter().any(has_back_edge),
        "the while loop has no back edge"
    );
    assert!(
        program.functions.iter().any(|f| f
            .blocks
            .iter()
            .any(|b| matches!(b.term, Terminator::BrIf { .. }))),
        "no conditional branch was lowered"
    );
    for fun in &program.functions {
        check_function(fun);
    }
}

#[test]
fn entry_block_takes_the_parameters() {
    let program = lower_source(
        "fn leggTil(a: Int, b: Int) -> Int {\n    a + b\n}\n\nfn main() {\n    print(\"\\(leggTil(1, 2))\")\n}\n",
    );
    let fun = program
        .functions
        .iter()
        .find(|f| f.ty.params.len() == 2)
        .expect("the two-parameter function is lowered");
    assert_eq!(fun.entry, 0);
    assert_eq!(fun.blocks[0].params.len(), 2);
    assert_eq!(fun.blocks[0].param_types, vec![varde_wasm::ValType::I32; 2]);
    check_function(fun);
}
