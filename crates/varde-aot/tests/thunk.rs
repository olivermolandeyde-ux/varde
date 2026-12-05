// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! D66: the x86-64 external entry thunk and the internal entry.
//!
//! The external convention is the documented stack-based one: the caller pushes
//! the arguments, last first, and calls; results come back in `rax` (and `rdx`,
//! `rcx`, ...) and `xmm0`.. . The internal convention is private to the
//! generated code. These tests enter through the external entry the way a host
//! does, and compare against a model written in Rust.

#[path = "support/emu.rs"]
#[allow(dead_code)]
mod emu_engine;

use emu_engine::*;
use varde_aot::x86_64::{Code, compile};
use varde_aot::{Block, Const, Function, Inst, Op, Program, Reg, Terminator};
use varde_wasm::{FuncType, ValType};

const I64: ValType = ValType::I64;
const F64: ValType = ValType::F64;
const I32: ValType = ValType::I32;

fn inst(op: Op, src: &[u32], dst: u32, ty: ValType) -> Inst {
    Inst {
        op,
        src: src.iter().map(|r| Reg(*r)).collect(),
        dst: vec![Reg(dst)],
        dst_ty: vec![ty],
    }
}

fn const_of(ty: ValType, w: i64, dst: u32) -> Inst {
    let c = match ty {
        ValType::I32 => Const::I32(w as i32),
        ValType::I64 => Const::I64(w),
        _ => Const::F64((w as f64).to_bits()),
    };
    inst(Op::Const(c), &[], dst, ty)
}

fn function(
    index: u32,
    params: &[ValType],
    results: &[ValType],
    insts: Vec<Inst>,
    ret: Vec<u32>,
) -> Function {
    Function {
        index,
        ty: FuncType {
            params: params.to_vec(),
            results: results.to_vec(),
        },
        entry: 0,
        blocks: vec![Block {
            params: (0..params.len() as u32).map(Reg).collect(),
            param_types: params.to_vec(),
            insts,
            term: Terminator::Return(ret.into_iter().map(Reg).collect()),
        }],
    }
}

/// `sum over params of class `ty` of (position + 1) * param`, as a function of
/// all the parameters, so a value that lands in the wrong place changes it.
fn weighted(index: u32, params: &[ValType], ty: ValType) -> Function {
    let (mul, add) = match ty {
        ValType::I32 => (0x6C, 0x6A),
        ValType::I64 => (0x7E, 0x7C),
        _ => (0xA2, 0xA0),
    };
    let n = params.len() as u32;
    let mut insts = vec![const_of(ty, 0, n)];
    let mut acc = n;
    let mut next = n + 1;
    for (i, p) in params.iter().enumerate() {
        if *p != ty {
            continue;
        }
        insts.push(const_of(ty, i as i64 + 1, next));
        insts.push(inst(Op::Num(mul), &[i as u32, next], next + 1, ty));
        insts.push(inst(Op::Num(add), &[acc, next + 1], next + 2, ty));
        acc = next + 2;
        next += 3;
    }
    function(index, params, &[ty], insts, vec![acc])
}

fn args_for(params: &[ValType]) -> Vec<u64> {
    params
        .iter()
        .enumerate()
        .map(|(i, p)| match p {
            ValType::F64 => (0.5 + 3.0 * i as f64).to_bits(),
            // Distinct, with bits above 32 set so a width mistake shows.
            ValType::I64 => 0x1_0000_0000 * (i as u64 + 1) + 7 * i as u64 + 1,
            _ => 100 + i as u64,
        })
        .collect()
}

fn model(params: &[ValType], args: &[u64], ty: ValType) -> u64 {
    match ty {
        ValType::F64 => {
            let mut acc = 0.0f64;
            for (i, p) in params.iter().enumerate() {
                if *p == F64 {
                    acc += (i as f64 + 1.0) * f64::from_bits(args[i]);
                }
            }
            acc.to_bits()
        }
        ValType::I64 => {
            let mut acc = 0u64;
            for (i, p) in params.iter().enumerate() {
                if *p == I64 {
                    acc = acc.wrapping_add((i as u64 + 1).wrapping_mul(args[i]));
                }
            }
            acc
        }
        _ => {
            let mut acc = 0u32;
            for (i, p) in params.iter().enumerate() {
                if *p == I32 {
                    acc = acc.wrapping_add((i as u32 + 1).wrapping_mul(args[i] as u32));
                }
            }
            acc as u64
        }
    }
}

fn call(code: &Code, func: u32, args: &[u64]) -> Result<(u64, u64), String> {
    let mut instance = vec![0u64; 64];
    let mut memory = vec![0u8; 1 << 12];
    run_bits(code, func, args, &mut instance, &mut memory, &[])
}

/// The parameter lists the tests cover: every class mix from zero to twelve
/// values, including more than six of one class (the stack-passed ones).
fn signatures() -> Vec<Vec<ValType>> {
    let mut all = vec![Vec::new()];
    for n in 1..=12 {
        all.push(vec![I64; n]);
        all.push(vec![F64; n]);
        all.push((0..n).map(|i| if i % 2 == 0 { I64 } else { F64 }).collect());
        all.push((0..n).map(|i| if i % 2 == 0 { F64 } else { I64 }).collect());
        all.push((0..n).map(|i| if i < n / 2 { I64 } else { F64 }).collect());
        all.push((0..n).map(|i| if i < n / 2 { F64 } else { I64 }).collect());
        all.push((0..n).map(|i| if i % 3 == 0 { F64 } else { I64 }).collect());
        all.push(vec![I32; n]);
        all.push((0..n).map(|i| if i % 2 == 0 { I32 } else { F64 }).collect());
    }
    all
}

#[test]
fn the_external_entry_takes_stack_arguments_for_every_signature() {
    let mut checked = 0;
    for params in signatures() {
        let funs: Vec<Function> = [I32, I64, F64]
            .iter()
            .enumerate()
            .filter(|(_, t)| params.contains(t))
            .map(|(k, t)| weighted(k as u32, &params, *t))
            .collect();
        let tys: Vec<ValType> = [I32, I64, F64]
            .into_iter()
            .filter(|t| params.contains(t))
            .collect();
        if funs.is_empty() {
            continue;
        }
        // The function index is the position in `funs`, so renumber.
        let funs: Vec<Function> = funs
            .into_iter()
            .enumerate()
            .map(|(i, mut f)| {
                f.index = i as u32;
                f
            })
            .collect();
        let code = compile(&Program { functions: funs }, 0).expect("encodes");
        let args = args_for(&params);
        for (i, ty) in tys.iter().enumerate() {
            let (rax, xmm0) = call(&code, i as u32, &args).expect("runs");
            let want = model(&params, &args, *ty);
            let got = if *ty == F64 {
                xmm0
            } else if *ty == I32 {
                rax & 0xFFFF_FFFF
            } else {
                rax
            };
            assert_eq!(got, want, "{params:?} {ty:?}");
            checked += 1;
        }
    }
    assert!(checked > 150, "{checked}");
}

#[test]
fn the_external_and_internal_entries_are_distinct_and_explicit() {
    let params = [I64, I64];
    let funs = vec![weighted(0, &params, I64), weighted(1, &params, I64)];
    let code = compile(&Program { functions: funs }, 0).expect("encodes");
    assert_eq!(code.entries[0], Some(0), "the first thunk starts the code");
    for i in 0..2 {
        let (e, b) = (code.entries[i].unwrap(), code.internal[i].unwrap());
        assert!(e < b, "the thunk comes before the body");
        assert!((b as usize) < code.text.len());
    }
    assert!(code.internal[0].unwrap() <= code.entries[1].unwrap());
}

/// A caller of `weighted` that forwards its own parameters unchanged.
fn forwarder(callee: u32, index: u32, params: &[ValType], ty: ValType) -> Function {
    let n = params.len() as u32;
    let call = Inst {
        op: Op::Call(callee),
        src: (0..n).map(Reg).collect(),
        dst: vec![Reg(n)],
        dst_ty: vec![ty],
    };
    function(index, params, &[ty], vec![call], vec![n])
}

#[test]
fn a_direct_call_forwards_every_signature_and_bypasses_the_thunk() {
    let mut checked = 0;
    for params in signatures() {
        if params.len() > MAX_CALL_VALUES {
            continue;
        }
        for ty in [I32, I64, F64] {
            if !params.contains(&ty) {
                continue;
            }
            let funs = vec![weighted(0, &params, ty), forwarder(0, 1, &params, ty)];
            let code = compile(&Program { functions: funs }, 0).expect("encodes");
            // Entry 1 is the forwarder. Some `call rel32` in its body targets
            // the body of function 0, and none targets its thunk.
            let at = code.internal[1].unwrap() as usize;
            let targets: Vec<u32> = (at..code.text.len().saturating_sub(4))
                .filter(|i| code.text[*i] == 0xE8)
                .map(|i| {
                    let rel = i32::from_le_bytes(code.text[i + 1..i + 5].try_into().unwrap());
                    ((i + 5) as i64 + rel as i64) as u32
                })
                .collect();
            assert!(targets.contains(&code.internal[0].unwrap()), "{params:?}");
            assert!(!targets.contains(&code.entries[0].unwrap()), "{params:?}");
            let args = args_for(&params);
            let (rax, xmm0) = call_entry(&code, 1, &args);
            let want = model(&params, &args, ty);
            let got = if ty == F64 {
                xmm0
            } else if ty == I32 {
                rax & 0xFFFF_FFFF
            } else {
                rax
            };
            assert_eq!(got, want, "{params:?} {ty:?}");
            checked += 1;
        }
    }
    assert!(checked > 120, "{checked}");
}

fn call_entry(code: &Code, func: u32, args: &[u64]) -> (u64, u64) {
    call(code, func, args).expect("runs")
}

/// The most values an internal call carries today.
const MAX_CALL_VALUES: usize = 12;

#[test]
fn a_trap_in_the_callee_comes_back_through_the_thunk() {
    // 7 / 0 traps; the thunk must hand the trap to the host unchanged.
    let div = function(
        0,
        &[I32, I32],
        &[I32],
        vec![inst(Op::Num(0x6D), &[0, 1], 2, I32)],
        vec![2],
    );
    let code = compile(
        &Program {
            functions: vec![div],
        },
        0,
    )
    .expect("encodes");
    assert_eq!(call(&code, 0, &[14, 2]).expect("runs").0 & 0xFFFF_FFFF, 7);
    let err = call(&code, 0, &[7, 0]).expect_err("must trap");
    assert!(err.contains("trap"), "{err}");
}

/// The convention written out independently of the encoder: integers in
/// `rdi`, `rsi`, `rdx`, `rcx`, `r8`, `r9`, floats in `xmm0`..`xmm5`, everything
/// else on the stack in parameter order.
fn split_internal(params: &[ValType], args: &[u64]) -> (Vec<u64>, Vec<u64>, Vec<u64>) {
    let (mut ints, mut floats, mut stack) = (Vec::new(), Vec::new(), Vec::new());
    for (p, a) in params.iter().zip(args) {
        if *p == F64 || *p == ValType::F32 {
            if floats.len() < 6 {
                floats.push(*a);
            } else {
                stack.push(*a);
            }
        } else if ints.len() < 6 {
            ints.push(*a);
        } else {
            stack.push(*a);
        }
    }
    (ints, floats, stack)
}

#[test]
fn the_thunk_and_the_internal_entry_agree_for_every_signature() {
    let mut checked = 0;
    for params in signatures() {
        for ty in [I32, I64, F64] {
            if !params.contains(&ty) {
                continue;
            }
            let code = compile(
                &Program {
                    functions: vec![weighted(0, &params, ty)],
                },
                0,
            )
            .expect("encodes");
            let args = args_for(&params);
            let (ints, floats, stack) = split_internal(&params, &args);
            let mut instance = vec![0u64; 64];
            let mut memory = vec![0u8; 1 << 12];
            let internal = run_internal(
                &code,
                0,
                Entry::Internal {
                    ints: &ints,
                    floats: &floats,
                    stack: &stack,
                },
                &mut instance,
                &mut memory,
            )
            .expect("runs");
            let external = call(&code, 0, &args).expect("runs");
            let pick = |(a, b): (u64, u64)| {
                if ty == F64 {
                    b
                } else if ty == I32 {
                    a & 0xFFFF_FFFF
                } else {
                    a
                }
            };
            assert_eq!(pick(internal), pick(external), "{params:?} {ty:?}");
            assert_eq!(
                pick(internal),
                model(&params, &args, ty),
                "{params:?} {ty:?}"
            );
            checked += 1;
        }
    }
    assert!(checked > 150, "{checked}");
}

/// Nine or more values live across a call occupy every allocatable register,
/// including `rsi`, `rdi`, `r8` and `r9`, which the callee overwrites with its
/// arguments. Every one of them must survive.
fn pressure_program(callee_params: &[ValType], indirect: bool) -> (Program, u32) {
    let n = callee_params.len() as u32;
    let live = 12u32;
    // Reg 0..live: constants; the call; then everything is summed.
    let mut insts: Vec<Inst> = (0..live)
        .map(|i| const_of(I64, 1_000_003 * (i as i64 + 1), i))
        .collect();
    let mut next = live;
    let mut args: Vec<u32> = Vec::new();
    for (i, p) in callee_params.iter().enumerate() {
        match p {
            ValType::F64 => insts.push(const_of(F64, i as i64 + 2, next)),
            _ => insts.push(inst(
                Op::Num(0x7C),
                &[i as u32 % live, (i as u32 + 1) % live],
                next,
                I64,
            )),
        }
        args.push(next);
        next += 1;
    }
    let result = next;
    if indirect {
        let index = next + 1;
        insts.push(const_of(I32, 0, index));
        args.push(index);
        insts.push(Inst {
            op: Op::CallIndirect { ty: 0, table: 0 },
            src: args.iter().map(|r| Reg(*r)).collect(),
            dst: vec![Reg(result)],
            dst_ty: vec![I64],
        });
        next += 1;
    } else {
        insts.push(Inst {
            op: Op::Call(0),
            src: args.iter().map(|r| Reg(*r)).collect(),
            dst: vec![Reg(result)],
            dst_ty: vec![I64],
        });
    }
    let mut acc = result;
    for (t, i) in (next + 1..).zip(0..live) {
        insts.push(inst(Op::Num(0x7C), &[acc, i], t, I64));
        acc = t;
    }
    let caller = function(1, &[], &[I64], insts, vec![acc]);
    let _ = n;
    (
        Program {
            functions: vec![weighted(0, callee_params, I64), caller],
        },
        live,
    )
}

fn pressure_model(params: &[ValType], live: u32) -> u64 {
    let c = |i: u32| 1_000_003u64 * (i as u64 + 1);
    let args: Vec<u64> = params
        .iter()
        .enumerate()
        .map(|(i, p)| match p {
            ValType::F64 => (i as f64 + 2.0).to_bits(),
            _ => c(i as u32 % live).wrapping_add(c((i as u32 + 1) % live)),
        })
        .collect();
    let mut sum = model(params, &args, I64);
    for i in 0..live {
        sum = sum.wrapping_add(c(i));
    }
    sum
}

#[test]
fn values_in_the_argument_registers_survive_direct_calls() {
    for params in signatures() {
        if params.is_empty() || !params.contains(&I64) || params.len() > 12 {
            continue;
        }
        let (program, live) = pressure_program(&params, false);
        let code = compile(&program, 0).expect("encodes");
        let (rax, _) = call(&code, 1, &[]).expect("runs");
        assert_eq!(rax, pressure_model(&params, live), "{params:?}");
    }
}

#[test]
fn values_in_the_argument_registers_survive_indirect_calls() {
    for params in signatures() {
        if params.is_empty() || !params.contains(&I64) || params.len() > 6 {
            continue;
        }
        let (program, live) = pressure_program(&params, true);
        let code = compile(&program, 0).expect("encodes");
        // The table holds the external entry of function 0, type index 0.
        let mut memory = vec![0u8; 4096];
        let mut instance = vec![0u64; 1024];
        instance[4] = 1024;
        instance[5] = 1;
        memory[1024..1032].copy_from_slice(&0u64.to_le_bytes());
        memory[1032..1040].copy_from_slice(&(code.entries[0].unwrap() as u64).to_le_bytes());
        let (rax, _) = run_bits(&code, 1, &[], &mut instance, &mut memory, &[]).expect("runs");
        assert_eq!(rax, pressure_model(&params, live), "{params:?}");
    }
}

#[test]
fn runaway_recursion_traps_through_the_thunk() {
    // f(n) = f(n + 1): the stack limit stops it instead of the emulator stack.
    let rec = function(
        0,
        &[I64],
        &[I64],
        vec![
            const_of(I64, 1, 1),
            inst(Op::Num(0x7C), &[0, 1], 2, I64),
            Inst {
                op: Op::Call(0),
                src: vec![Reg(2)],
                dst: vec![Reg(3)],
                dst_ty: vec![I64],
            },
        ],
        vec![3],
    );
    let code = compile(
        &Program {
            functions: vec![rec],
        },
        0,
    )
    .expect("encodes");
    let mut instance = vec![0u64; 64];
    instance[2] = (STACK - 4096) as u64;
    let mut memory = vec![0u8; 1 << 12];
    let err = run_bits(&code, 0, &[0], &mut instance, &mut memory, &[]).expect_err("must trap");
    assert!(
        err.contains(&format!("trap {}", varde_aot::TRAP_STACK)),
        "{err}"
    );
}
