// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Hand-built IR programs for the x86-64 ABI tests (D83, D84, D85). The emulator
//! tests (`abi.rs`) and the native tests (`native_x86.rs`) build the same
//! programs and compare against the same models.

#![allow(dead_code)]

use varde_aot::{Block, Const, Function, Inst, Op, Program, Reg, Terminator};
use varde_wasm::{FuncType, ValType};

pub const I32: ValType = ValType::I32;

pub fn inst(op: Op, src: &[u32], dst: u32) -> Inst {
    Inst {
        op,
        src: src.iter().map(|r| Reg(*r)).collect(),
        dst: vec![Reg(dst)],
        dst_ty: vec![I32],
    }
}

pub fn konst(v: i32, dst: u32) -> Inst {
    inst(Op::Const(Const::I32(v)), &[], dst)
}

pub fn function(index: u32, insts: Vec<Inst>, ret: u32) -> Function {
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

pub fn value(i: u32) -> i32 {
    1000 + 37 * i as i32
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Boundary {
    /// `memory.grow`: the hook in instance word 7.
    Grow,
    /// A call of an imported function through the host table.
    Host,
}

/// `n` constants, a call to the external boundary that uses constant `d` as its
/// argument, and then the sum of every constant and the call's result. Every
/// constant is live across the call.
pub fn pressure(index: u32, n: u32, d: u32, boundary: Boundary) -> Function {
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

pub fn model(n: u32, d: u32, boundary: Boundary) -> u32 {
    let call = match boundary {
        Boundary::Grow => (value(d) as u32).wrapping_add(7),
        Boundary::Host => (value(d) as u32)
            .wrapping_add(value((d + 1) % n) as u32)
            .wrapping_add(7),
    };
    (0..n).fold(call, |a, i| a.wrapping_add(value(i) as u32))
}

pub fn typed_const(ty: ValType, w: i64, dst: u32) -> Inst {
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

pub fn typed(op: u8, src: &[u32], dst: u32, ty: ValType) -> Inst {
    Inst {
        op: Op::Num(op),
        src: src.iter().map(|r| Reg(*r)).collect(),
        dst: vec![Reg(dst)],
        dst_ty: vec![ty],
    }
}

pub fn with_params(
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
pub fn weighted_sum(params: &[ValType], ty: ValType, start: u32) -> (Vec<Inst>, u32, u32) {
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
pub fn with_external_call(
    index: u32,
    params: &[ValType],
    boundary: Boundary,
    ty: ValType,
) -> Function {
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
pub fn external_answer(boundary: Boundary, ty: ValType) -> u64 {
    if ty == ValType::I64 && boundary == Boundary::Host {
        7 + 9 + 7
    } else {
        0
    }
}

pub fn args_for(params: &[ValType]) -> Vec<u64> {
    params
        .iter()
        .enumerate()
        .map(|(i, p)| match p {
            ValType::F64 => (0.5 + 3.0 * i as f64).to_bits(),
            _ => 0x1_0000_0000 * (i as u64 + 1) + 7 * i as u64 + 1,
        })
        .collect()
}

pub fn weighted_model(params: &[ValType], args: &[u64], ty: ValType) -> u64 {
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
pub fn alignment_signatures() -> Vec<Vec<ValType>> {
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

/// `f(n) = n == 0 ? host(5, 5) : f(n - 1) + host(n, n)`: an external call at
/// every level of a recursion.
pub fn recursive_program() -> Program {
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
