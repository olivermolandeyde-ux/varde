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
