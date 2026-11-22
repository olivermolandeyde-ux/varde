// SPDX-License-Identifier: Apache-2.0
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
    assert!(checked > 60, "{checked}");
}

fn call_entry(code: &Code, func: u32, args: &[u64]) -> (u64, u64) {
    call(code, func, args).expect("runs")
}

/// The most values an internal call carries today.
const MAX_CALL_VALUES: usize = 6;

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
