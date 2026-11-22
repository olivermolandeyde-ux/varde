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
    // The driver enters with `rsp` = 8 mod 16, so one `push` makes the call
    // System V-aligned (D84).
    text.push(0x50); // push rax
    text.extend_from_slice(&[0x48, 0xB8]);
    text.extend_from_slice(&HOST_BASE.to_le_bytes());
    text.extend_from_slice(&[0x48, 0xFF, 0xD0]); // call rax, REX.W: a 64-bit address
    text.push(0x59); // pop rcx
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
            let (regs, _) = run_and_dump(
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

// ---- stack alignment (D84) ------------------------------------------------
//
// System V AMD64 wants `rsp` to be a multiple of 16 immediately before every
// `call`. The emulator checks that for every call that leaves the generated
// code (and logs `rsp`), and these tests check the log again on their own.

fn typed_const(ty: ValType, w: i64, dst: u32) -> Inst {
    let c = match ty {
        ValType::I32 => Const::I32(w as i32),
        ValType::I64 => Const::I64(w),
        _ => Const::F64((w as f64).to_bits()),
    };
    Inst {
        op: Op::Const(c),
        src: vec![],
        dst: vec![Reg(dst)],
        dst_ty: vec![ty],
    }
}

fn typed(op: u8, src: &[u32], dst: u32, ty: ValType) -> Inst {
    Inst {
        op: Op::Num(op),
        src: src.iter().map(|r| Reg(*r)).collect(),
        dst: vec![Reg(dst)],
        dst_ty: vec![ty],
    }
}

fn with_params(
    index: u32,
    params: &[ValType],
    ty: ValType,
    insts: Vec<Inst>,
    ret: u32,
) -> Function {
    Function {
        index,
        ty: FuncType {
            params: params.to_vec(),
            results: vec![ty],
        },
        entry: 0,
        blocks: vec![Block {
            params: (0..params.len() as u32).map(Reg).collect(),
            param_types: params.to_vec(),
            insts,
            term: Terminator::Return(vec![Reg(ret)]),
        }],
    }
}

/// `sum of (position + 1) * parameter` over the parameters of class `ty`,
/// starting at register `start`. Returns the instructions, the register that
/// holds the sum and the next free register.
fn weighted_sum(params: &[ValType], ty: ValType, start: u32) -> (Vec<Inst>, u32, u32) {
    let (mul, add) = if ty == ValType::F64 {
        (0xA2, 0xA0)
    } else {
        (0x7E, 0x7C)
    };
    let mut insts = vec![typed_const(ty, 0, start)];
    let (mut acc, mut next) = (start, start + 1);
    for (i, p) in params.iter().enumerate() {
        if *p != ty {
            continue;
        }
        insts.push(typed_const(ty, i as i64 + 1, next));
        insts.push(typed(mul, &[i as u32, next], next + 1, ty));
        insts.push(typed(add, &[acc, next + 1], next + 2, ty));
        acc = next + 2;
        next += 3;
    }
    (insts, acc, next)
}

/// A function that makes one external call (a host call or `memory.grow`) with
/// all its parameters live across it, and returns the weighted sum of its
/// `ty` parameters (plus the host's answer for `I64` host calls).
fn with_external_call(index: u32, params: &[ValType], boundary: Boundary, ty: ValType) -> Function {
    let n = params.len() as u32;
    let mut insts = vec![
        typed_const(ValType::I64, 7, n),
        typed_const(ValType::I64, 9, n + 1),
        typed_const(I32, 3, n + 2),
    ];
    insts.push(match boundary {
        Boundary::Host => Inst {
            op: Op::Call(0),
            src: vec![Reg(n), Reg(n + 1)],
            dst: vec![Reg(n + 3)],
            dst_ty: vec![ValType::I64],
        },
        Boundary::Grow => Inst {
            op: Op::MemoryGrow,
            src: vec![Reg(n + 2)],
            dst: vec![Reg(n + 3)],
            dst_ty: vec![I32],
        },
    });
    let (sum, mut acc, next) = weighted_sum(params, ty, n + 4);
    insts.extend(sum);
    if ty == ValType::I64 && boundary == Boundary::Host {
        insts.push(typed(0x7C, &[acc, n + 3], next, ty));
        acc = next;
    }
    with_params(index, params, ty, insts, acc)
}

/// What the external call of `with_external_call` contributes to an `I64` sum.
fn external_answer(boundary: Boundary, ty: ValType) -> u64 {
    if ty == ValType::I64 && boundary == Boundary::Host {
        7 + 9 + 7
    } else {
        0
    }
}

fn args_for(params: &[ValType]) -> Vec<u64> {
    params
        .iter()
        .enumerate()
        .map(|(i, p)| match p {
            ValType::F64 => (0.5 + 3.0 * i as f64).to_bits(),
            _ => 0x1_0000_0000 * (i as u64 + 1) + 7 * i as u64 + 1,
        })
        .collect()
}

fn weighted_model(params: &[ValType], args: &[u64], ty: ValType) -> u64 {
    if ty == ValType::F64 {
        let mut acc = 0.0f64;
        for (i, p) in params.iter().enumerate() {
            if *p == ValType::F64 {
                acc += (i as f64 + 1.0) * f64::from_bits(args[i]);
            }
        }
        acc.to_bits()
    } else {
        let mut acc = 0u64;
        for (i, p) in params.iter().enumerate() {
            if *p == ValType::I64 {
                acc = acc.wrapping_add((i as u64 + 1).wrapping_mul(args[i]));
            }
        }
        acc
    }
}

/// Parameter lists with zero, one and many stack-passed arguments, integers,
/// floats and both.
fn alignment_signatures() -> Vec<Vec<ValType>> {
    let (i, f) = (ValType::I64, ValType::F64);
    vec![
        vec![],
        vec![i],
        vec![f],
        vec![i; 6],
        vec![i; 7],
        vec![f; 7],
        vec![i; 10],
        (0..9).map(|k| if k % 2 == 0 { i } else { f }).collect(),
        (0..14).map(|k| if k % 2 == 0 { i } else { f }).collect(),
        [vec![i; 9], vec![f; 8]].concat(),
    ]
}

struct Setup {
    code: varde_aot::x86_64::Code,
    memory: Vec<u8>,
    instance: Vec<u64>,
    hosts: [HostFn; 1],
}

/// Builds a module whose function 0 is the import (for `Host`), and sets the
/// instance up so that both `Host` calls and `memory.grow` reach the hook.
fn setup(program: &Program, boundary: Boundary, table_entry: Option<u32>) -> Setup {
    let code = compile(program, u32::from(boundary == Boundary::Host)).expect("encodes");
    let mut memory = vec![0u8; 4096];
    let mut instance = vec![0u64; HEADER + 1];
    match boundary {
        Boundary::Grow => instance[GROW] = HOST_BASE,
        Boundary::Host => {
            memory[64..72].copy_from_slice(&HOST_BASE.to_le_bytes());
            instance[HOST_TABLE] = 64;
        }
    }
    if let Some(func) = table_entry {
        // Slot 0 of the indirect table: type 0 and the external entry.
        instance[4] = 1024;
        instance[5] = 1;
        memory[1024..1032].copy_from_slice(&0u64.to_le_bytes());
        let at = code.entries[func as usize].expect("code");
        memory[1032..1040].copy_from_slice(&(at as u64).to_le_bytes());
    }
    let hosts: [HostFn; 1] = [if boundary == Boundary::Grow {
        grow_host
    } else {
        host
    }];
    Setup {
        code,
        memory,
        instance,
        hosts,
    }
}

/// Runs `func` through its external entry, with the host entering `skew` bytes
/// off System V alignment, and checks what must hold of any run: every external
/// call was aligned (the emulator fails the run otherwise, and the log is
/// checked again here), at least `min_calls` of them happened, the stack and the
/// System V callee-saved registers are intact. Returns `rax` and `xmm0`.
fn run_checked(s: &mut Setup, func: u32, args: &[u64], skew: u64, min_calls: usize) -> (u64, u64) {
    let preset: Vec<(usize, u64)> = [3usize, 5, 12, 13, 14]
        .iter()
        .map(|r| (*r, 0xCAFE_0000_0000_0000 | *r as u64))
        .collect();
    let _ = take_external_calls();
    let (regs, xmm0) = run_dump_skewed(
        &s.code,
        func,
        args,
        skew,
        &preset,
        &mut s.instance,
        &mut s.memory,
        &s.hosts,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let calls = take_external_calls();
    assert!(
        calls.len() >= min_calls,
        "only {} external calls",
        calls.len()
    );
    for rsp in &calls {
        assert_eq!(rsp % 16, 0, "rsp {rsp:#x} before an external call");
    }
    for (r, v) in &preset {
        assert_eq!(regs[*r], *v, "register {r} changed");
    }
    assert_eq!(regs[15], 0, "the instance register changed");
    assert_eq!(regs[4], 0, "the stack is unbalanced");
    (regs[0], xmm0)
}

#[test]
fn external_calls_are_aligned_for_every_argument_count_and_entry_alignment() {
    let mut runs = 0;
    for boundary in [Boundary::Host, Boundary::Grow] {
        for params in alignment_signatures() {
            for ty in [ValType::I64, ValType::F64] {
                let index = u32::from(boundary == Boundary::Host);
                let program = Program {
                    functions: vec![with_external_call(index, &params, boundary, ty)],
                };
                let args = args_for(&params);
                // A host that keeps System V alignment, and one that does not.
                for skew in [0u64, 8] {
                    let mut s = setup(&program, boundary, None);
                    let (rax, xmm0) = run_checked(&mut s, index, &args, skew, 1);
                    let want = weighted_model(&params, &args, ty)
                        .wrapping_add(external_answer(boundary, ty));
                    let got = if ty == ValType::F64 { xmm0 } else { rax };
                    assert_eq!(got, want, "{boundary:?} {params:?} {ty:?} skew {skew}");
                    runs += 1;
                }
            }
        }
    }
    assert!(runs >= 80, "{runs}");
}

#[test]
fn aligned_calls_survive_internal_calls_with_stack_arguments() {
    // `outer` forwards its parameters (stack-passed ones included) to `inner`,
    // which makes the external call, so the alignment at the call must not
    // depend on how many arguments were pushed on the way.
    let mut runs = 0;
    for boundary in [Boundary::Host, Boundary::Grow] {
        for params in alignment_signatures() {
            let ty = if params.contains(&ValType::I64) {
                ValType::I64
            } else {
                ValType::F64
            };
            let base = u32::from(boundary == Boundary::Host);
            let inner = with_external_call(base, &params, boundary, ty);
            let n = params.len() as u32;
            let outer = with_params(
                base + 1,
                &params,
                ty,
                vec![Inst {
                    op: Op::Call(base),
                    src: (0..n).map(Reg).collect(),
                    dst: vec![Reg(n)],
                    dst_ty: vec![ty],
                }],
                n,
            );
            let program = Program {
                functions: vec![inner, outer],
            };
            let args = args_for(&params);
            for skew in [0u64, 8] {
                let mut s = setup(&program, boundary, None);
                let (rax, xmm0) = run_checked(&mut s, base + 1, &args, skew, 1);
                let want =
                    weighted_model(&params, &args, ty).wrapping_add(external_answer(boundary, ty));
                assert_eq!(
                    if ty == ValType::F64 { xmm0 } else { rax },
                    want,
                    "{params:?}"
                );
                runs += 1;
            }
        }
    }
    assert!(runs >= 40, "{runs}");
}

#[test]
fn aligned_calls_survive_indirect_calls() {
    let mut runs = 0;
    for boundary in [Boundary::Host, Boundary::Grow] {
        for params in alignment_signatures() {
            if params.len() > 6 {
                continue; // the indirect-call encoder carries at most six values
            }
            let ty = if params.contains(&ValType::I64) {
                ValType::I64
            } else {
                ValType::F64
            };
            let base = u32::from(boundary == Boundary::Host);
            let inner = with_external_call(base, &params, boundary, ty);
            let n = params.len() as u32;
            let mut insts = vec![typed_const(I32, 0, n + 1)];
            let mut src: Vec<Reg> = (0..n).map(Reg).collect();
            src.push(Reg(n + 1));
            insts.push(Inst {
                op: Op::CallIndirect { ty: 0, table: 0 },
                src,
                dst: vec![Reg(n + 2)],
                dst_ty: vec![ty],
            });
            let mut caller = with_params(base + 1, &params, ty, insts, n + 2);
            caller.blocks[0].params = (0..n).map(Reg).collect();
            let program = Program {
                functions: vec![inner, caller],
            };
            let args = args_for(&params);
            for skew in [0u64, 8] {
                let mut s = setup(&program, boundary, Some(base));
                let (rax, xmm0) = run_checked(&mut s, base + 1, &args, skew, 1);
                let want =
                    weighted_model(&params, &args, ty).wrapping_add(external_answer(boundary, ty));
                assert_eq!(
                    if ty == ValType::F64 { xmm0 } else { rax },
                    want,
                    "{params:?}"
                );
                runs += 1;
            }
        }
    }
    assert!(runs >= 16, "{runs}");
}

/// `f(n) = n == 0 ? host(5, 5) : f(n - 1) + host(n, n)`: an external call at
/// every level of a recursion.
fn recursive_program() -> Program {
    let i64t = ValType::I64;
    let f = Function {
        index: 1,
        ty: FuncType {
            params: vec![i64t],
            results: vec![i64t],
        },
        entry: 0,
        blocks: vec![
            Block {
                params: vec![Reg(0)],
                param_types: vec![i64t],
                insts: vec![],
                term: Terminator::BrIf {
                    cond: Reg(0),
                    target: 1,
                    args: vec![Reg(0)],
                    other: 2,
                },
            },
            Block {
                params: vec![Reg(1)],
                param_types: vec![i64t],
                insts: vec![
                    typed_const(i64t, 1, 2),
                    typed(0x7D, &[1, 2], 3, i64t),
                    Inst {
                        op: Op::Call(1),
                        src: vec![Reg(3)],
                        dst: vec![Reg(4)],
                        dst_ty: vec![i64t],
                    },
                    Inst {
                        op: Op::Call(0),
                        src: vec![Reg(1), Reg(1)],
                        dst: vec![Reg(5)],
                        dst_ty: vec![i64t],
                    },
                    typed(0x7C, &[4, 5], 6, i64t),
                ],
                term: Terminator::Return(vec![Reg(6)]),
            },
            Block {
                params: vec![],
                param_types: vec![],
                insts: vec![
                    typed_const(i64t, 5, 7),
                    typed_const(i64t, 5, 8),
                    Inst {
                        op: Op::Call(0),
                        src: vec![Reg(7), Reg(8)],
                        dst: vec![Reg(9)],
                        dst_ty: vec![i64t],
                    },
                ],
                term: Terminator::Return(vec![Reg(9)]),
            },
        ],
    };
    Program { functions: vec![f] }
}

#[test]
fn nested_external_calls_in_a_recursion_are_all_aligned() {
    let program = recursive_program();
    for depth in [0u64, 1, 2, 3, 6, 9] {
        for skew in [0u64, 8] {
            let mut s = setup(&program, Boundary::Host, None);
            let (rax, _) = run_checked(&mut s, 1, &[depth], skew, depth as usize + 1);
            let want: u64 = 17 + (1..=depth).map(|n| 2 * n + 7).sum::<u64>();
            assert_eq!(rax, want, "depth {depth} skew {skew}");
            // One external call per level, plus the base case.
        }
    }
}

#[test]
fn the_emulator_rejects_a_misaligned_external_call_on_its_own() {
    // `call` with and without a `push rax` in front. The first leaves `rsp` a
    // multiple of 16 (the driver enters with `rsp` = 8 mod 16, as a System V
    // host would); the second does not. This checks the emulator's validator
    // without any generated code involved.
    let mut aligned = vec![0x50, 0x48, 0xB8]; // push rax; mov rax, imm64
    aligned.extend_from_slice(&HOST_BASE.to_le_bytes());
    aligned.extend_from_slice(&[0x48, 0xFF, 0xD0, 0x59, 0xC3]); // call rax; pop rcx; ret
    let mut misaligned = vec![0x48, 0xB8];
    misaligned.extend_from_slice(&HOST_BASE.to_le_bytes());
    misaligned.extend_from_slice(&[0x48, 0xFF, 0xD0, 0xC3]);
    for (text, ok) in [(aligned, true), (misaligned, false)] {
        let code = varde_aot::x86_64::Code {
            text,
            entries: vec![Some(0)],
            internal: vec![Some(0)],
        };
        let mut instance = vec![0u64; HEADER];
        let mut memory = vec![0u8; 64];
        let hosts: [HostFn; 1] = [grow_host];
        let r = run_with_hosts(&code, 0, &[], &mut instance, &mut memory, &hosts);
        match (ok, r) {
            (true, Ok(_)) => {}
            (false, Err(e)) => assert!(e.contains("misaligned"), "{e}"),
            (ok, r) => panic!("aligned={ok} gave {r:?}"),
        }
    }
}
