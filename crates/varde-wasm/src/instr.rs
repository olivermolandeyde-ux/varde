// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Instructions (D37): one enum with immediates already decoded. The 128
//! numeric operations (0x45–0xC4) share one form; the validator gives them
//! their types and the interpreter their behaviour.

use alloc::vec::Vec;

use crate::ValType;

/// `align` and `offset` after every load and store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemArg {
    pub align: u32,
    pub offset: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadOp {
    I32,
    I64,
    F32,
    F64,
    I32S8,
    I32U8,
    I32S16,
    I32U16,
    I64S8,
    I64U8,
    I64S16,
    I64U16,
    I64S32,
    I64U32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreOp {
    I32,
    I64,
    F32,
    F64,
    I32_8,
    I32_16,
    I64_8,
    I64_16,
    I64_32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockType {
    Empty,
    Value(ValType),
}

/// A numeric opcode, checked to be in 0x45–0xC4.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct NumOp(u8);

impl NumOp {
    /// The opcode byte, as the specification writes it.
    pub fn raw(self) -> u8 {
        self.0
    }
}

impl core::fmt::Debug for NumOp {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "NumOp(0x{:02x})", self.0)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Instr {
    Unreachable,
    Nop,
    Block(BlockType),
    Loop(BlockType),
    If(BlockType),
    Else,
    End,
    Br(u32),
    BrIf(u32),
    BrTable {
        labels: Vec<u32>,
        default: u32,
    },
    Return,
    Call(u32),
    CallIndirect {
        ty: u32,
        table: u32,
    },
    Drop,
    Select,
    LocalGet(u32),
    LocalSet(u32),
    LocalTee(u32),
    GlobalGet(u32),
    GlobalSet(u32),
    Load(LoadOp, MemArg),
    Store(StoreOp, MemArg),
    MemorySize,
    MemoryGrow,
    MemoryCopy,
    MemoryFill,
    I32Const(i32),
    I64Const(i64),
    F32Const(u32),
    F64Const(u64),
    /// A numeric opcode (0x45–0xC4).
    Num(NumOp),
    /// A saturating truncation (`0xFC` 0–7).
    TruncSat(u32),
}

impl NumOp {
    pub(crate) fn new(byte: u8) -> Self {
        Self(byte)
    }
}
