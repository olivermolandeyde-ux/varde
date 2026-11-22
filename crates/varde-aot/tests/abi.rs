// SPDX-License-Identifier: Apache-2.0
//! D83: values that live across an external call must survive it.
//!
//! The internal Varde convention keeps `rbx`, `r10`, `r12`-`r14` across calls.
//! System V AMD64 lets an ordinary `extern "C"` function overwrite `r10`, and
//! every host function and the `memory.grow` hook is one. The emulator in
//! `support/emu.rs` models that: after a host call it fills every caller-saved
//! register and every SSE register with a recognisable pattern. These tests
//! keep many values live over such a call, so that every allocatable register
//! (including `r10`) holds one, and compare the sum with a model.

#[path = "support/emu.rs"]
#[allow(dead_code)]
mod emu_engine;

use emu_engine::*;
use varde_aot::runtime::{GROW, HEADER, HOST_TABLE};
use varde_aot::x86_64::{CALLEE_SAVED, INT_MAP, VOLATILE, compile};
use varde_aot::{Block, Const, Function, Inst, Op, Program, Reg, Terminator};
use varde_wasm::{FuncType, ValType};

const I32: ValType = ValType::I32;
const R10: u8 = 10;

fn inst(op: Op, src: &[u32], dst: u32) -> Inst {
    Inst {
        op,
        src: src.iter().map(|r| Reg(*r)).collect(),
        dst: vec![Reg(dst)],
        dst_ty: vec![I32],
    }
}

fn konst(v: i32, dst: u32) -> Inst {
    inst(Op::Const(Const::I32(v)), &[], dst)
}

fn function(index: u32, insts: Vec<Inst>, ret: u32) -> Function {
    Function {
        index,
        ty: FuncType {
            params: vec![],
            results: vec![I32],
        },
        entry: 0,
        blocks: vec![Block {
            params: vec![],
            param_types: vec![],
            insts,
            term: Terminator::Return(vec![Reg(ret)]),
        }],
    }
}

fn value(i: u32) -> i32 {
    1000 + 37 * i as i32
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Boundary {
    /// `memory.grow`: the hook in instance word 7.
    Grow,
    /// A call of an imported function through the host table.
    Host,
}

/// `n` constants, a call to the external boundary that uses constant `d` as its
/// argument, and then the sum of every constant and the call's result. Every
/// constant is live across the call.
fn pressure(index: u32, n: u32, d: u32, boundary: Boundary) -> Function {
    let mut insts: Vec<Inst> = (0..n).map(|i| konst(value(i), i)).collect();
    let result = n;
    insts.push(match boundary {
        Boundary::Grow => inst(Op::MemoryGrow, &[d], result),
        Boundary::Host => inst(Op::Call(0), &[d, (d + 1) % n], result),
    });
    let mut acc = result;
    for (t, i) in (n + 1..).zip(0..n) {
        insts.push(inst(Op::Num(0x6A), &[acc, i], t));
        acc = t;
    }
    function(index, insts, acc)
}

fn model(n: u32, d: u32, boundary: Boundary) -> u32 {
    let call = match boundary {
        Boundary::Grow => (value(d) as u32).wrapping_add(7),
        Boundary::Host => (value(d) as u32)
            .wrapping_add(value((d + 1) % n) as u32)
            .wrapping_add(7),
    };
    (0..n).fold(call, |a, i| a.wrapping_add(value(i) as u32))
}

fn host(_instance: &mut [u64], _memory: &mut Vec<u8>, args: &[u64]) -> u64 {
    // The arguments arrive in `rsi`, `rdx` (and `rcx`): add them and 7.
    args[0].wrapping_add(if args[1] < (1 << 32) { args[1] } else { 0 }) + 7
}

fn grow_host(_instance: &mut [u64], _memory: &mut Vec<u8>, args: &[u64]) -> u64 {
    args[0] + 7
}

/// True when the allocator puts a value that is live across the call in `r10`.
fn r10_holds_a_live_value(fun: &Function, n: u32) -> bool {
    let alloc = varde_aot::regalloc::allocate_pools(fun, CALLEE_SAVED, 0, VOLATILE);
    (0..n).any(|i| {
        alloc
            .regs
            .get(i as usize)
            .copied()
            .flatten()
            .is_some_and(|p| INT_MAP[p.0 as usize] == R10)
    })
}

fn run_boundary(program: &Program, entry: u32, boundary: Boundary) -> u64 {
    let imports = u32::from(boundary == Boundary::Host);
    let code = compile(program, imports).expect("encodes");
    let mut memory = vec![0u8; 4096];
    let mut instance = vec![0u64; HEADER + 1];
    match boundary {
        Boundary::Grow => instance[GROW] = HOST_BASE,
        Boundary::Host => {
            const TABLE_AT: usize = 64;
            memory[TABLE_AT..TABLE_AT + 8].copy_from_slice(&HOST_BASE.to_le_bytes());
            instance[HOST_TABLE] = TABLE_AT as u64;
        }
    }
    let hosts: [HostFn; 1] = [if boundary == Boundary::Grow {
        grow_host
    } else {
        host
    }];
    run_with_hosts(&code, entry, &[], &mut instance, &mut memory, &hosts).expect("runs")
}

#[test]
fn values_live_across_an_external_call_survive_a_system_v_host() {
    let mut r10_seen = 0;
    let mut checked = 0;
    for boundary in [Boundary::Grow, Boundary::Host] {
        for n in [6u32, 8, 9, 10, 12, 14] {
            for d in 0..n {
                let index = u32::from(boundary == Boundary::Host);
                let fun = pressure(index, n, d, boundary);
                if n >= 9 && r10_holds_a_live_value(&fun, n) {
                    r10_seen += 1;
                }
                let program = Program {
                    functions: vec![fun],
                };
                let got = run_boundary(&program, index, boundary) as u32;
                assert_eq!(got, model(n, d, boundary), "{boundary:?} n={n} d={d}");
                checked += 1;
            }
        }
    }
    // The test is only meaningful if `r10` actually carried a live value.
    assert!(r10_seen > 50, "r10 carried a live value in only {r10_seen}");
    assert!(checked > 100, "{checked}");
}

#[test]
fn a_callers_values_survive_a_callee_that_calls_an_external_function() {
    // Function 1 keeps twelve values live across a call of function 0, which
    // keeps twelve values live across `memory.grow`. Both frames use `r10`.
    let (n, d) = (12u32, 4u32);
    let callee = pressure(0, n, d, Boundary::Grow);
    let mut insts: Vec<Inst> = (0..n).map(|i| konst(value(i) ^ 0x55, i)).collect();
    insts.push(Inst {
        op: Op::Call(0),
        src: vec![],
        dst: vec![Reg(n)],
        dst_ty: vec![I32],
    });
    let mut acc = n;
    for (t, i) in (n + 1..).zip(0..n) {
        insts.push(inst(Op::Num(0x6A), &[acc, i], t));
        acc = t;
    }
    let caller = function(1, insts, acc);
    let program = Program {
        functions: vec![callee, caller],
    };
    let want = (0..n).fold(model(n, d, Boundary::Grow), |a, i| {
        a.wrapping_add((value(i) ^ 0x55) as u32)
    });
    assert_eq!(run_boundary(&program, 1, Boundary::Grow) as u32, want);
}

/// `mov r, imm64; mov rax, <host>; call rax; mov rax, r; ret`, by hand, so the
/// emulator's own behaviour is checked independently of the encoder.
fn probe(reg_mov: &[u8], read_back: &[u8]) -> u64 {
    let mut text = Vec::new();
    text.extend_from_slice(reg_mov);
    text.extend_from_slice(&[0x48, 0xB8]);
    text.extend_from_slice(&HOST_BASE.to_le_bytes());
    text.extend_from_slice(&[0x48, 0xFF, 0xD0]); // call rax, REX.W: a 64-bit address
    text.extend_from_slice(read_back);
    text.push(0xC3);
    let code = varde_aot::x86_64::Code {
        text,
        entries: vec![Some(0)],
        internal: vec![Some(0)],
    };
    let mut instance = vec![0u64; HEADER];
    let mut memory = vec![0u8; 64];
    let hosts: [HostFn; 1] = [grow_host];
    run_with_hosts(&code, 0, &[], &mut instance, &mut memory, &hosts).expect("runs")
}

#[test]
fn the_emulator_clobbers_caller_saved_registers_and_keeps_callee_saved_ones() {
    let imm = 0x1122_3344_5566_7788u64.to_le_bytes();
    // `mov r10, imm64` is `49 BA imm64`; `mov rax, r10` is `4C 89 D0`.
    let mut mov_r10 = vec![0x49, 0xBA];
    mov_r10.extend_from_slice(&imm);
    assert_eq!(probe(&mov_r10, &[0x4C, 0x89, 0xD0]), CLOBBER ^ 10);
    // `mov rbx, imm64` is `48 BB imm64`; `mov rax, rbx` is `48 89 D8`.
    let mut mov_rbx = vec![0x48, 0xBB];
    mov_rbx.extend_from_slice(&imm);
    assert_eq!(probe(&mov_rbx, &[0x48, 0x89, 0xD8]), 0x1122_3344_5566_7788);
    // `mov r12, imm64` is `49 BC imm64`; `mov rax, r12` is `4C 89 E0`.
    let mut mov_r12 = vec![0x49, 0xBC];
    mov_r12.extend_from_slice(&imm);
    assert_eq!(probe(&mov_r12, &[0x4C, 0x89, 0xE0]), 0x1122_3344_5566_7788);
}

#[test]
fn an_external_entry_returns_the_system_v_callee_saved_registers_intact() {
    // The host calls an export as an ordinary function, so `rbx`, `rbp`,
    // `r12`-`r14` and the instance register must come back unchanged, and the
    // stack must balance, however much of the generated code ran in between:
    // a body that keeps every allocatable register busy, calls Varde and host
    // functions, and traps.
    let preset: Vec<(usize, u64)> = [3usize, 5, 12, 13, 14]
        .iter()
        .map(|r| (*r, 0xCAFE_0000_0000_0000 | *r as u64))
        .collect();
    for boundary in [Boundary::Grow, Boundary::Host] {
        for n in [6u32, 12, 14] {
            let index = u32::from(boundary == Boundary::Host);
            let program = Program {
                functions: vec![pressure(index, n, 1, boundary)],
            };
            let imports = u32::from(boundary == Boundary::Host);
            let code = compile(&program, imports).expect("encodes");
            let mut memory = vec![0u8; 4096];
            let mut instance = vec![0u64; HEADER + 1];
            match boundary {
                Boundary::Grow => instance[GROW] = HOST_BASE,
                Boundary::Host => {
                    memory[64..72].copy_from_slice(&HOST_BASE.to_le_bytes());
                    instance[HOST_TABLE] = 64;
                }
            }
            let hosts: [HostFn; 1] = [if boundary == Boundary::Grow {
                grow_host
            } else {
                host
            }];
            let regs = run_and_dump(
                &code,
                index,
                &[],
                &preset,
                &mut instance,
                &mut memory,
                &hosts,
            )
            .expect("runs");
            for (r, v) in &preset {
                assert_eq!(regs[*r], *v, "{boundary:?} n={n}: register {r} changed");
            }
            assert_eq!(regs[15], 0, "the instance register changed");
            assert_eq!(regs[4], 0, "the stack is unbalanced");
        }
    }
}
