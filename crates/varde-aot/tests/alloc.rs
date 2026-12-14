// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V7 task 2: register allocation and frame layout.

use std::path::{Path, PathBuf};

use varde_aot::regalloc::{Allocation, Class, FLOAT_REGISTERS, INT_REGISTERS, allocate};
use varde_aot::{Function, Program, lower};
use varde_wasm::decode;

fn lower_source(src: &str) -> Program {
    let wasm = varde_cli::compile(src).expect("compiles");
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

/// Every value lives in exactly one place, and two live values never share a
/// register of the same class.
fn check(fun: &Function, a: &Allocation) {
    // A number that nothing defines (the optimiser dropped its instruction, or
    // the backend folded the constant into an immediate) has no home at all.
    let mut defined = vec![false; a.regs.len()];
    for block in &fun.blocks {
        for r in &block.params {
            defined[r.index()] = true;
        }
        for inst in &block.insts {
            for r in &inst.dst {
                defined[r.index()] = true;
            }
        }
    }
    assert_eq!(a.regs.len(), a.intervals.len());
    assert_eq!(a.slots.len(), a.intervals.len());
    assert_eq!(a.types.len(), a.intervals.len());
    for (i, &is_defined) in defined.iter().enumerate() {
        if !is_defined {
            assert!(
                a.regs[i].is_none() && a.slots[i].is_none(),
                "register {i} is never defined and must get no home"
            );
            continue;
        }
        assert!(
            a.regs[i].is_some() != a.slots[i].is_some(),
            "register {i} must be in a register or a slot, not both or neither"
        );
        if let Some(slot) = a.slots[i] {
            assert!(
                slot + 8 <= a.frame.slots,
                "slot {slot} is outside the frame"
            );
        }
    }
    assert_eq!(a.frame.size % 16, 0, "the frame must be 16-byte aligned");
    assert!(a.frame.size >= a.frame.slots);

    let mut per_class = [0usize; 2];
    for i in 0..a.intervals.len() {
        if let Some(reg) = a.regs[i] {
            let class = Class::of(a.types[i]);
            let limit = match class {
                Class::Int => INT_REGISTERS,
                Class::Float => FLOAT_REGISTERS,
            };
            assert!(
                (reg.0 as usize) < limit,
                "physical register {} is outside the {class:?} file",
                reg.0
            );
            per_class[class as usize] += 1;
        }
    }
    // Distinct registers are assigned at the same time; the count of
    // assignments may exceed the file, but never the file size at one point.
    let _ = per_class;

    for i in 0..a.intervals.len() {
        for j in i + 1..a.intervals.len() {
            if !a.intervals[i].overlaps(&a.intervals[j]) {
                continue;
            }
            if Class::of(a.types[i]) != Class::of(a.types[j]) {
                continue;
            }
            if let (Some(x), Some(y)) = (a.regs[i], a.regs[j]) {
                assert_ne!(
                    x, y,
                    "registers {i} and {j} share {x:?} while both are live: {:?} and {:?}",
                    a.intervals[i], a.intervals[j]
                );
            }
        }
    }
    // Sanity: an interval ends after it starts.
    for (i, interval) in a.intervals.iter().enumerate() {
        assert!(
            interval.start <= interval.end,
            "register {i} has an empty range"
        );
    }
    let _ = fun;
}

#[test]
fn every_run_function_allocates() {
    let files = run_sources();
    assert!(files.len() >= 40, "only {} run tests found", files.len());
    for file in &files {
        let src = std::fs::read_to_string(file).expect("readable source");
        let wasm = varde_cli::compile(&src)
            .unwrap_or_else(|e| panic!("{}: compile failed: {e:?}", file.display()));
        let module = decode(&wasm).expect("decodes");
        let program = lower(&module).expect("lowers");
        for fun in &program.functions {
            check(fun, &allocate(fun));
        }
    }
}

/// A helper with `n` values that all stay live until the final sum.
fn many_values(n: usize) -> String {
    let mut s = String::from("fn main() {\n");
    for i in 0..n {
        s.push_str(&format!("    var v{i} = {i}\n"));
    }
    s.push_str("    var sum = 0\n");
    for i in 0..n {
        s.push_str(&format!("    sum += v{i}\n"));
    }
    s.push_str("    print(\"\\(sum)\")\n}\n");
    s
}

#[test]
fn more_live_values_than_registers_spill() {
    let program = lower_source(&many_values(40));
    let spilling: Vec<&Function> = program
        .functions
        .iter()
        .filter(|f| {
            let a = allocate(f);
            a.spilled() > 0
        })
        .collect();
    assert!(
        !spilling.is_empty(),
        "40 values that are all live at once should spill with {INT_REGISTERS} integer registers"
    );
    for fun in &program.functions {
        check(fun, &allocate(fun));
    }
}

#[test]
fn small_functions_do_not_spill() {
    // A phonebook of a function: `print` pulls in the formatting runtime,
    // which legitimately needs more than the nine integer registers.
    let program = lower_source(
        "fn leggTil(a: Int, b: Int) -> Int {\n    a + b\n}\n\nfn ganger(a: Int, b: Int) -> Int {\n    a * b\n}\n\nfn main() {\n}\n",
    );
    for fun in &program.functions {
        let a = allocate(fun);
        assert_eq!(a.spilled(), 0, "a small function should fit in registers");
        check(fun, &a);
    }
}

#[test]
fn spilled_values_get_distinct_slots() {
    let program = lower_source(&many_values(60));
    for fun in &program.functions {
        let a = allocate(fun);
        let mut slots: Vec<u32> = a.slots.iter().flatten().copied().collect();
        slots.sort_unstable();
        slots.dedup();
        assert_eq!(
            slots.len(),
            a.spilled(),
            "two spilled values share a frame slot"
        );
        check(fun, &a);
    }
}

/// A loop variable with several definitions may give its register to the
/// result of the instruction that last reads it (`x = x + 1` in place), but
/// only when nothing writes the variable while that result is live (D152).
mod loop_variable_reuse {
    use varde_aot::regalloc::{allocate_coalescing, allocate_reusing};
    use varde_aot::{Block, Const, Function, Inst, Op, Reg, Terminator};
    use varde_wasm::{FuncType, ValType};

    fn konst(v: i32, dst: u32) -> Inst {
        Inst {
            op: Op::Const(Const::I32(v)),
            src: Vec::new(),
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::I32],
        }
    }

    fn add(a: u32, b: u32, dst: u32) -> Inst {
        Inst {
            op: Op::Num(0x6A),
            src: vec![Reg(a), Reg(b)],
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::I32],
        }
    }

    fn copy(src: u32, dst: u32) -> Inst {
        Inst {
            op: Op::Copy,
            src: vec![Reg(src)],
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::I32],
        }
    }

    fn function(insts: Vec<Inst>, result: u32) -> Function {
        Function {
            index: 0,
            ty: FuncType {
                params: vec![],
                results: vec![ValType::I32],
            },
            entry: 0,
            blocks: vec![Block {
                params: vec![],
                param_types: vec![],
                insts,
                term: Terminator::Return(vec![Reg(result)]),
            }],
        }
    }

    fn shares(f: &Function, a: u32, b: u32) -> bool {
        let alloc = allocate_reusing(f, 4, 0, 0, 0, &|i| matches!(i.op, Op::Num(0x6A)));
        let (x, y) = (alloc.regs[a as usize], alloc.regs[b as usize]);
        assert!(x.is_some() && y.is_some(), "both live in registers");
        x == y
    }

    #[test]
    fn the_result_takes_the_register_of_a_variable_that_is_written_again_after_it() {
        // r1 = 5; r2 = r1 + r3 (r1 dies here); r1 = r2; return r1. r1 has two
        // definitions, r2 one.
        let f = function(vec![konst(5, 1), konst(1, 3), add(1, 3, 2), copy(2, 1)], 1);
        assert!(shares(&f, 1, 2), "r2 reuses r1's register");
    }

    #[test]
    fn a_write_to_the_variable_while_the_result_is_live_blocks_the_reuse() {
        // r2 = r1 + r3; r1 = 100 (while r2 is live); return r2 + r1.
        let f = function(
            vec![
                konst(5, 1),
                konst(1, 3),
                add(1, 3, 2),
                konst(100, 1),
                add(2, 1, 4),
            ],
            4,
        );
        assert!(!shares(&f, 1, 2), "r2 and r1 are live together");
    }
    #[test]
    fn a_block_parameter_that_is_the_variable_blocks_the_reuse_too() {
        // b0: r1 = 5; r3 = 1; r2 = r1 + r3; jump b1(r3). b1(r1): return r2 + r1.
        // r2 is live into b1, where r1 is defined again as a parameter.
        let b0 = Block {
            params: vec![],
            param_types: vec![],
            insts: vec![konst(5, 1), konst(1, 3), add(1, 3, 2)],
            term: Terminator::Br {
                target: 1,
                args: vec![Reg(3)],
            },
        };
        let b1 = Block {
            params: vec![Reg(1)],
            param_types: vec![ValType::I32],
            insts: vec![add(2, 1, 4)],
            term: Terminator::Return(vec![Reg(4)]),
        };
        let f = Function {
            index: 0,
            ty: FuncType {
                params: vec![],
                results: vec![ValType::I32],
            },
            entry: 0,
            blocks: vec![b0, b1],
        };
        assert!(!shares(&f, 1, 2), "r2 is live where r1 is written again");
    }
    #[test]
    fn a_block_parameter_takes_the_register_of_the_argument_the_fast_path_passes() {
        // b0: r1 = 5; r9 = 1; branch to b1 (fast) or b2 (slow, a call result).
        // b1: jump b3(r1). b2: r2 = r1 + r1; jump b3(r2).
        // b3(r4): r5 = r4 + r4; r1 = r4; return r5 + r4. r1 is written again
        // in b3, so the parameter may share its register.
        let b0 = Block {
            params: vec![],
            param_types: vec![],
            insts: vec![konst(5, 1), konst(1, 9)],
            term: Terminator::BrIf {
                cond: Reg(9),
                target: 1,
                args: vec![],
                other: 2,
            },
        };
        let b1 = Block {
            params: vec![],
            param_types: vec![],
            insts: vec![],
            term: Terminator::Br {
                target: 3,
                args: vec![Reg(1)],
            },
        };
        let b2 = Block {
            params: vec![],
            param_types: vec![],
            insts: vec![konst(7, 2)],
            term: Terminator::Br {
                target: 3,
                args: vec![Reg(2)],
            },
        };
        let b3 = Block {
            params: vec![Reg(4)],
            param_types: vec![ValType::I32],
            insts: vec![add(4, 4, 5), copy(4, 1), add(5, 4, 6)],
            term: Terminator::Return(vec![Reg(6)]),
        };
        let f = Function {
            index: 0,
            ty: FuncType {
                params: vec![],
                results: vec![ValType::I32],
            },
            entry: 0,
            blocks: vec![b0, b1, b2, b3],
        };
        let alloc = allocate_coalescing(&f, 4, 0, 0, 0, &|i| matches!(i.op, Op::Num(0x6A)));
        assert_eq!(alloc.regs[4], alloc.regs[1], "r4 shares r1's register");
        // Without the parameter rule they stay apart.
        let alloc = allocate_reusing(&f, 4, 0, 0, 0, &|i| matches!(i.op, Op::Num(0x6A)));
        assert_ne!(alloc.regs[4], alloc.regs[1]);
    }
    #[test]
    fn a_value_computed_from_a_copy_of_the_variable_does_not_overwrite_it() {
        // r4 = r1 + r3 may share r1's register (r1 is written again from r4
        // right after); r5 = r4 + r3 must not, because r1 (a copy of r4) is
        // still needed when r5 is born.
        let f = function(
            vec![
                konst(5, 1),
                konst(1, 3),
                add(1, 3, 4),
                copy(4, 1),
                add(4, 3, 5),
                add(1, 5, 6),
            ],
            6,
        );
        assert!(shares(&f, 1, 4), "r4 shares r1's register");
        assert!(!shares(&f, 1, 5), "r5 does not overwrite r1");
    }
    #[test]
    fn two_parameters_that_live_at_once_never_share_the_variable_register() {
        // b0: r1 = 5; jump b1(r1, r1). b1(r4, r5): r6 = r4 + r5; r1 = r6;
        // return r1. Both parameters want r1's register, but they are live
        // together, so at most one gets it.
        let b0 = Block {
            params: vec![],
            param_types: vec![],
            insts: vec![konst(5, 1)],
            term: Terminator::Br {
                target: 1,
                args: vec![Reg(1), Reg(1)],
            },
        };
        let b1 = Block {
            params: vec![Reg(4), Reg(5)],
            param_types: vec![ValType::I32, ValType::I32],
            insts: vec![add(4, 5, 6), copy(6, 1)],
            term: Terminator::Return(vec![Reg(1)]),
        };
        let f = Function {
            index: 0,
            ty: FuncType {
                params: vec![],
                results: vec![ValType::I32],
            },
            entry: 0,
            blocks: vec![b0, b1],
        };
        let alloc = allocate_coalescing(&f, 4, 0, 0, 0, &|i| matches!(i.op, Op::Num(0x6A)));
        assert_ne!(alloc.regs[4], alloc.regs[5], "r4 and r5 are live together");
    }
}
