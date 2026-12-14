// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V7 task 3: the x86-64 encoder, tested on hand-built IR.
//!
//! Varde's own output pulls in the runtime helpers, which touch memory, so the
//! end-to-end tests have to wait for task 4. These programs exercise the
//! encoder itself: constants, arithmetic, branches and calls.

use varde_aot::x86_64::{Asm, RBP, RSP, compile};
use varde_aot::{Block, Const, Function, Inst, Op, Program, Reg, Terminator};
use varde_wasm::{FuncType, ValType};

fn function(index: u32, params: &[ValType], results: &[ValType], blocks: Vec<Block>) -> Function {
    Function {
        index,
        ty: FuncType {
            params: params.to_vec(),
            results: results.to_vec(),
        },
        entry: 0,
        blocks,
    }
}

fn block(insts: Vec<Inst>, term: Terminator) -> Block {
    Block {
        params: Vec::new(),
        param_types: Vec::new(),
        insts,
        term,
    }
}

fn konst(v: i32, dst: u32) -> Inst {
    Inst {
        op: Op::Const(Const::I32(v)),
        src: Vec::new(),
        dst: vec![Reg(dst)],
        dst_ty: vec![ValType::I32],
    }
}

#[test]
fn encodes_a_function_that_returns_42() {
    let program = Program {
        functions: vec![function(
            0,
            &[],
            &[ValType::I32],
            vec![block(
                vec![
                    konst(40, 0),
                    konst(2, 1),
                    Inst {
                        op: Op::Num(0x6A),
                        src: vec![Reg(0), Reg(1)],
                        dst: vec![Reg(2)],
                        dst_ty: vec![ValType::I32],
                    },
                ],
                Terminator::Return(vec![Reg(2)]),
            )],
        )],
    };
    let code = compile(&program, 0).expect("encodes");
    assert_eq!(code.entries, vec![Some(0)]);
    // The function starts with its entry thunk; the body follows it. The body
    // opens with `push rbp; mov rbp, rsp`: the prologue.
    let body = code.internal[0].expect("the body") as usize;
    assert!(body > 0, "the thunk comes first");
    assert_eq!(&code.text[body..body + 4], &[0x55, 0x48, 0x89, 0xE5]);
    // `mov r32, 40` is `B8+r imm32`, in whichever register the allocator chose.
    assert!(
        code.text
            .windows(5)
            .any(|w| (0xB8..=0xBF).contains(&w[0]) && w[1..] == [40, 0, 0, 0])
    );
    // The 2 is only ever the right operand of the add, so it is an immediate:
    // `add r32, imm8` (`83 /0 ib`) and no `mov` of 2 at all.
    assert!(
        code.text
            .windows(3)
            .any(|w| w[0] == 0x83 && w[1] & 0xF8 == 0xC0 && w[2] == 2),
        "no add with an immediate: {:02X?}",
        code.text
    );
    assert!(
        !code
            .text
            .windows(5)
            .any(|w| (0xB8..=0xBF).contains(&w[0]) && w[1..] == [2, 0, 0, 0]),
        "the constant 2 was materialised"
    );
    assert_eq!(*code.text.last().unwrap(), 0xC3);
}

#[test]
fn encodes_a_branch() {
    let program = Program {
        functions: vec![function(
            0,
            &[ValType::I32],
            &[ValType::I32],
            vec![
                Block {
                    params: vec![Reg(0)],
                    param_types: vec![ValType::I32],
                    insts: Vec::new(),
                    term: Terminator::BrIf {
                        cond: Reg(0),
                        target: 1,
                        args: Vec::new(),
                        other: 2,
                    },
                },
                block(vec![konst(1, 1)], Terminator::Return(vec![Reg(1)])),
                block(vec![konst(2, 2)], Terminator::Return(vec![Reg(2)])),
            ],
        )],
    };
    let code = compile(&program, 0).expect("encodes");
    // `je rel32` is `0F 84`.
    assert!(
        code.text.windows(2).any(|w| w == [0x0F, 0x84]),
        "the condition should become a conditional jump"
    );
}

#[test]
fn encodes_a_call_and_patches_it() {
    let caller = function(
        0,
        &[],
        &[ValType::I32],
        vec![block(
            vec![
                konst(7, 0),
                Inst {
                    op: Op::Call(1),
                    src: vec![Reg(0)],
                    dst: vec![Reg(1)],
                    dst_ty: vec![ValType::I32],
                },
            ],
            Terminator::Return(vec![Reg(1)]),
        )],
    );
    let callee = function(
        1,
        &[ValType::I32],
        &[ValType::I32],
        vec![Block {
            params: vec![Reg(0)],
            param_types: vec![ValType::I32],
            insts: Vec::new(),
            term: Terminator::Return(vec![Reg(0)]),
        }],
    );
    let program = Program {
        functions: vec![caller, callee],
    };
    let code = compile(&program, 0).expect("encodes");
    // The thunk of the caller comes first; the call is in the body.
    let from = code.internal[0].unwrap() as usize;
    let at = from
        + code.text[from..]
            .iter()
            .position(|b| *b == 0xE8)
            .expect("a call instruction");
    let rel = i32::from_le_bytes([
        code.text[at + 1],
        code.text[at + 2],
        code.text[at + 3],
        code.text[at + 4],
    ]);
    let target = at as i64 + 5 + rel as i64;
    // A direct call bypasses the thunk and enters the body.
    assert_eq!(target as u32, code.internal[1].unwrap());
    assert_ne!(code.internal[1], code.entries[1]);
}

#[test]
fn prologue_and_epilogue_share_the_frame_pointer() {
    let mut asm = Asm::new();
    asm.push_r(RBP);
    asm.mov_rr(RBP, RSP, true);
    asm.push_r(3);
    asm.pop_r(3);
    asm.reset_rsp(8);
    asm.pop_r(RBP);
    asm.ret();
    assert_eq!(
        asm.text,
        [
            0x55, 0x48, 0x89, 0xE5, 0x53, 0x5B, 0x48, 0x8D, 0x65, 0xF8, 0x5D, 0xC3
        ]
    );
}
