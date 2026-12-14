// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! ARM64 code generation (V7 task 5, D43–D44).
//!
//! Same IR, same allocation and the same calling convention as x86-64:
//! arguments in `x0`..`x5` and `d0`..`d5` with the seventh and later on the
//! stack in 16-byte slots, results in the same registers, every allocatable
//! register callee-saved, and the instance pointer in `x28` (D61)
//! (`[x28]` = memory base, `[x28+8]` = size in bytes, globals from `[x28+16]`).
//!
//! Two differences from x86-64 are worth knowing. The instruction cache has to
//! be flushed after the code is written (the tests do that), and ARM64 returns
//! a value instead of faulting on division by zero, so both the zero divisor
//! and the `INT_MIN / -1` overflow are checked explicitly. Registers `x9`–`x13`
//! are scratch and are never live across a call.
//!
//! A trap writes a code to instance word 3 and jumps to the function's trap
//! stub, which restores the frame and returns; every call site checks the code,
//! so a trap unwinds like a return and the host reads the code.

use alloc::vec;
use alloc::vec::Vec;

use crate::regalloc::{self, Allocation};
use crate::{
    Const, Function, Op, Program, Reg, TRAP_BOUNDS, TRAP_DIV_ZERO, TRAP_INDIRECT,
    TRAP_INDIRECT_TYPE, TRAP_INT_OVERFLOW, TRAP_STACK, TRAP_UNREACHABLE, Terminator, Unsupported,
};
use varde_wasm::ValType;
use varde_wasm::instr::{LoadOp, MemArg, StoreOp};

pub const SCRATCH: u8 = 9;
pub const SCRATCH2: u8 = 10;
pub const SCRATCH3: u8 = 11;
pub const SCRATCH4: u8 = 12;
pub const SCRATCH5: u8 = 13;
pub const INSTANCE: u8 = 28;
pub const FP: u8 = 29;
pub const LR: u8 = 30;
pub const SP: u8 = 31;
pub const ZR: u8 = 31;

/// Allocatable integer registers, in `PhysReg` order. `x19`–`x27` are
/// callee-saved in the platform ABI too, so our convention needs no surprises.
pub const INT_MAP: [u8; regalloc::INT_REGISTERS + VOLATILE + ARG_PINS] = [
    19, 20, 21, 22, 23, 24, 25, 26, 27, 6, 7, 8, 14, 15, 0, 1, 2, 3, 4, 5,
];
/// How many caller-saved integer registers follow the callee-saved ones in
/// `INT_MAP` (D80): `x6`, `x7`, `x8`, `x14` and `x15`. A call destroys them, so
/// the allocator only gives them to values that are not live over a call.
pub const VOLATILE: usize = 5;
/// `INT_MAP` also names `x0`–`x5`, after the pools, for parameters that stay in
/// the register they arrive in (the frameless entry of a shrink-wrapped
/// function). The allocator never hands these out.
const ARG_PINS: usize = 6;

/// Allocatable float registers, in `PhysReg` order: `d6`-`d19`. `d0`-`d5` are
/// reserved for results, because the epilogue restores the saved registers
/// after the results have been written. The same numbers mean different
/// registers per class, which is what the allocator expects.
pub const FLOAT_MAP: [u8; regalloc::FLOAT_REGISTERS] =
    [6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19];
/// Where a call returns its float results.
const FRESULT: [u8; 6] = [0, 1, 2, 3, 4, 5];
/// Scratch float registers; never allocated and never live across a call.
const FSCRATCH: u8 = 31;
const FSCRATCH2: u8 = 30;

const RESULT_REGS: [u8; 6] = [0, 1, 2, 3, 4, 5];
/// Where a call passes its integer arguments, and where the first six float
/// arguments go (D61). They are the result registers: an argument is dead once
/// the call has read it, and the callee writes its results at the end, so one
/// set of registers serves both directions. None of them is allocatable, so
/// filling one can never destroy a value another argument still has to read.
const ARG_REGS: [u8; 6] = RESULT_REGS;
const ARG_FREGS: [u8; 6] = FRESULT;
/// Byte offset of the first global in the instance. The words before it are
/// shared with the runtime and with x86-64: 0 the memory base, 1 the size in
/// bytes, 2 the lowest stack address the code may use (0 disables the check),
/// 3 the trap code, 4 the address of the indirect-call table, 5 its length,
/// 6 the host-call table and 7 the grow hook. An indirect table entry is 16
/// bytes: a type index and a code address. A host table entry is the address
/// of one host function.
const GLOBALS: u32 = 64;
const LIMIT: u32 = 16;
const TRAP_SLOT: u32 = 24;
const TABLE: u32 = 32;
const TABLE_LEN: u32 = 40;
const HOST_TABLE: u32 = 48;
const GROW: u32 = 56;

/// Where a host function takes its arguments: the instance in `x0`, the
/// module's own values from `x1` (D51).
const HOST_ARGS: [u8; 5] = [1, 2, 3, 4, 5];

const EQ: u8 = 0;
const NE: u8 = 1;
const HS: u8 = 2;
const LO: u8 = 3;
const HI: u8 = 8;
const LS: u8 = 9;
const GT: u8 = 12;
const GE: u8 = 10;
const LE: u8 = 13;

/// The whole program's machine code, as words.
#[derive(Debug, Clone, Default)]
pub struct Code {
    pub words: Vec<u32>,
    /// Entry word offset of each defined function, by module function index.
    pub entries: Vec<Option<u32>>,
}

impl Code {
    pub fn bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.words.len() * 4);
        for w in &self.words {
            out.extend_from_slice(&w.to_le_bytes());
        }
        out
    }
}

#[derive(Default)]
pub struct Asm {
    pub words: Vec<u32>,
    labels: Vec<Option<usize>>,
    fixups: Vec<(usize, u32, bool)>,
    calls: Vec<(usize, u32)>,
    cond_fixups: Vec<(usize, u32)>,
    cbz_fixups: Vec<(usize, u32, u8)>,
}

impl Asm {
    pub fn new() -> Self {
        Self::default()
    }

    fn emit(&mut self, w: u32) {
        self.words.push(w);
    }

    pub fn mov_imm(&mut self, rd: u8, v: u64, wide: bool) {
        let base = if wide { 0xD280_0000u32 } else { 0x5280_0000 };
        let msk = if wide { 0xF280_0000u32 } else { 0x7280_0000 };
        self.emit(base | (((v & 0xFFFF) as u32) << 5) | rd as u32);
        for hw in 1..if wide { 4 } else { 2 } {
            let part = ((v >> (16 * hw)) & 0xFFFF) as u32;
            if part != 0 {
                self.emit(msk | (hw << 21) | (part << 5) | rd as u32);
            }
        }
    }

    pub fn mov_reg(&mut self, rd: u8, rm: u8, wide: bool) {
        let base = if wide { 0xAA00_0000u32 } else { 0x2A00_0000 };
        self.emit(base | ((rm as u32) << 16) | (ZR as u32) << 5 | rd as u32);
    }

    fn add_imm(&mut self, rd: u8, rn: u8, imm: u32, sub: bool, wide: bool) {
        let base = match (sub, wide) {
            (false, true) => 0x9100_0000u32,
            (true, true) => 0xD100_0000,
            (false, false) => 0x1100_0000,
            (true, false) => 0x5100_0000,
        };
        self.emit(base | ((imm & 0xFFF) << 10) | ((rn as u32) << 5) | rd as u32);
    }

    /// `rd = rn ± imm`, using the immediate form when it fits.
    fn add_imm_big(&mut self, rd: u8, rn: u8, imm: u32, sub: bool) {
        if imm <= 0xFFF {
            self.add_imm(rd, rn, imm, sub, true);
        } else {
            self.mov_imm(SCRATCH5, imm as u64, true);
            let base = if sub { 0xCB00_0000u32 } else { 0x8B00_0000 };
            self.emit(base | ((SCRATCH5 as u32) << 16) | ((rn as u32) << 5) | rd as u32);
        }
    }

    fn add_reg(&mut self, rd: u8, rn: u8, rm: u8, sub: bool, wide: bool) {
        let base = match (sub, wide) {
            (false, true) => 0x8B00_0000u32,
            (true, true) => 0xCB00_0000,
            (false, false) => 0x0B00_0000,
            (true, false) => 0x4B00_0000,
        };
        self.emit(base | ((rm as u32) << 16) | ((rn as u32) << 5) | rd as u32);
    }

    fn logic_reg(&mut self, kind: u32, rd: u8, rn: u8, rm: u8, wide: bool) {
        let base = match (kind, wide) {
            (0, true) => 0x8A00_0000u32,
            (0, false) => 0x0A00_0000,
            (1, true) => 0xAA00_0000,
            (1, false) => 0x2A00_0000,
            (2, true) => 0xCA00_0000,
            _ => 0x4A00_0000,
        };
        self.emit(base | ((rm as u32) << 16) | ((rn as u32) << 5) | rd as u32);
    }

    fn mul(&mut self, rd: u8, rn: u8, rm: u8, wide: bool) {
        let base = if wide { 0x9B00_0000u32 } else { 0x1B00_0000 };
        self.emit(
            base | ((rm as u32) << 16) | ((ZR as u32) << 10) | ((rn as u32) << 5) | rd as u32,
        );
    }

    fn msub(&mut self, rd: u8, rn: u8, rm: u8, ra: u8, wide: bool) {
        let base = if wide { 0x9B00_8000u32 } else { 0x1B00_8000 };
        self.emit(
            base | ((rm as u32) << 16) | ((ra as u32) << 10) | ((rn as u32) << 5) | rd as u32,
        );
    }

    fn divide(&mut self, rd: u8, rn: u8, rm: u8, signed: bool, wide: bool) {
        let base = match (signed, wide) {
            (true, true) => 0x9AC0_0C00u32,
            (true, false) => 0x1AC0_0C00,
            (false, true) => 0x9AC0_0800,
            (false, false) => 0x1AC0_0800,
        };
        self.emit(base | ((rm as u32) << 16) | ((rn as u32) << 5) | rd as u32);
    }

    /// `clz`: the number of leading zero bits, the whole width for zero.
    fn clz(&mut self, rd: u8, rn: u8, wide: bool) {
        let base = if wide { 0xDAC0_1000u32 } else { 0x5AC0_1000 };
        self.emit(base | ((rn as u32) << 5) | rd as u32);
    }

    /// `rbit`: reverses the bits, which turns `clz` into `ctz`.
    fn rbit(&mut self, rd: u8, rn: u8, wide: bool) {
        let base = if wide { 0xDAC0_0000u32 } else { 0x5AC0_0000 };
        self.emit(base | ((rn as u32) << 5) | rd as u32);
    }

    fn cmp_reg(&mut self, rn: u8, rm: u8, wide: bool) {
        let base = if wide { 0xEB00_001Fu32 } else { 0x6B00_001F };
        self.emit(base | ((rm as u32) << 16) | ((rn as u32) << 5));
    }

    fn cmp_zero(&mut self, rn: u8, wide: bool) {
        let base = if wide { 0xF100_001Fu32 } else { 0x7100_001F };
        self.emit(base | ((rn as u32) << 5));
    }

    /// `stp rt, rt2, [rn, #offset]`: two registers in one instruction.
    fn stp(&mut self, rt: u8, rt2: u8, rn: u8, offset: u32) {
        self.emit(
            0xA900_0000
                | ((offset / 8) << 15)
                | ((rt2 as u32) << 10)
                | ((rn as u32) << 5)
                | rt as u32,
        );
    }

    fn ldp(&mut self, rt: u8, rt2: u8, rn: u8, offset: u32) {
        self.emit(
            0xA940_0000
                | ((offset / 8) << 15)
                | ((rt2 as u32) << 10)
                | ((rn as u32) << 5)
                | rt as u32,
        );
    }

    /// `add`/`sub rd, rn, rm, lsl #shift`, which turns a multiply by 2^k + 1
    /// into a single instruction.
    fn add_reg_shift(&mut self, rd: u8, rn: u8, rm: u8, shift: u32, sub: bool, wide: bool) {
        let base = match (sub, wide) {
            (false, true) => 0x8B00_0000u32,
            (true, true) => 0xCB00_0000,
            (false, false) => 0x0B00_0000,
            _ => 0x4B00_0000,
        };
        self.emit(
            base | ((rm as u32) << 16) | ((shift & 0x3F) << 10) | ((rn as u32) << 5) | rd as u32,
        );
    }

    /// `cmp rn, #imm`, the immediate form of the same subtraction.
    fn cmp_imm(&mut self, rn: u8, imm: u32, wide: bool) {
        let base = if wide { 0xF100_001Fu32 } else { 0x7100_001F };
        self.emit(base | ((imm & 0xFFF) << 10) | ((rn as u32) << 5));
    }

    /// `and`/`orr`/`eor rd, rn, #imm`. The logical operations have no plain
    /// immediate form, only the bitmask encoding `bitmask` searches for.
    fn logic_imm(&mut self, kind: u32, rd: u8, rn: u8, imm: (u32, u32, u32), wide: bool) {
        let (n, immr, imms) = imm;
        let base = match (kind, wide) {
            (0, true) => 0x9200_0000u32,
            (0, false) => 0x1200_0000,
            (1, true) => 0xB200_0000,
            (1, false) => 0x3200_0000,
            (2, true) => 0xD200_0000,
            _ => 0x5200_0000,
        };
        self.emit(base | (n << 22) | (immr << 16) | (imms << 10) | ((rn as u32) << 5) | rd as u32);
    }

    /// `lsl rd, rn, #shift` in 32 bits, from the UBFM form.
    fn lsl_imm_w(&mut self, rd: u8, rn: u8, shift: u32) {
        let immr = (32 - shift) & 31;
        let imms = 31 - shift;
        self.emit(0x5300_0000 | (immr << 16) | (imms << 10) | ((rn as u32) << 5) | rd as u32);
    }

    fn cset(&mut self, rd: u8, cond: u8, wide: bool) {
        let base = if wide { 0x9A80_0400u32 } else { 0x1A80_0400 };
        self.emit(
            base | ((ZR as u32) << 16)
                | (((cond ^ 1) as u32) << 12)
                | ((ZR as u32) << 5)
                | rd as u32,
        );
    }

    fn csel(&mut self, rd: u8, rn: u8, rm: u8, cond: u8, wide: bool) {
        let base = if wide { 0x9A80_0000u32 } else { 0x1A80_0000 };
        self.emit(
            base | ((rm as u32) << 16) | ((cond as u32) << 12) | ((rn as u32) << 5) | rd as u32,
        );
    }

    fn shift_reg(&mut self, kind: u32, rd: u8, rn: u8, rm: u8, wide: bool) {
        let base = match (kind, wide) {
            (0, true) => 0x9AC0_2000u32, // lslv
            (0, false) => 0x1AC0_2000,
            (1, true) => 0x9AC0_2400, // lsrv
            (1, false) => 0x1AC0_2400,
            (2, true) => 0x9AC0_2800, // asrv
            (2, false) => 0x1AC0_2800,
            (3, true) => 0x9AC0_2C00, // rorv
            _ => 0x1AC0_2C00,
        };
        self.emit(base | ((rm as u32) << 16) | ((rn as u32) << 5) | rd as u32);
    }

    fn ldr_imm(&mut self, rt: u8, rn: u8, offset: u32, bytes: u32, kind: u32) {
        let scale = bytes.trailing_zeros();
        self.emit(kind | ((offset >> scale) << 10) | ((rn as u32) << 5) | rt as u32);
    }

    fn ldr(&mut self, rt: u8, rn: u8, offset: u32, bytes: u32) {
        let base = match bytes {
            8 => 0xF940_0000u32,
            4 => 0xB940_0000,
            2 => 0x7940_0000,
            _ => 0x3940_0000,
        };
        self.ldr_imm(rt, rn, offset, bytes, base);
    }

    fn str(&mut self, rt: u8, rn: u8, offset: u32, bytes: u32) {
        let base = match bytes {
            8 => 0xF900_0000u32,
            4 => 0xB900_0000,
            2 => 0x7900_0000,
            _ => 0x3900_0000,
        };
        self.ldr_imm(rt, rn, offset, bytes, base);
    }

    /// Sign-extending loads, by source width; the destination is 32 or 64 bits.
    fn ldr_signed(&mut self, rt: u8, rn: u8, bytes: u32, wide: bool) {
        let base = match (bytes, wide) {
            (1, true) => 0x3980_0000u32,
            (1, false) => 0x39C0_0000,
            (2, true) => 0x7980_0000,
            (2, false) => 0x79C0_0000,
            _ => 0xB980_0000, // ldrsw
        };
        self.ldr_imm(rt, rn, 0, if bytes == 4 { 4 } else { bytes }, base);
    }

    /// `fmov Dd, Xn`: the bit pattern of a float, moved from an integer.
    fn fmov_d_x(&mut self, rd: u8, rn: u8) {
        self.emit(0x9E67_0000 | ((rn as u32) << 5) | rd as u32);
    }

    /// `fmov Xd, Dn`.
    fn fmov_x_d(&mut self, rd: u8, rn: u8) {
        self.emit(0x9E66_0000 | ((rn as u32) << 5) | rd as u32);
    }

    /// `fmov Dd, Dn`.
    fn fmov_d(&mut self, rd: u8, rn: u8) {
        self.emit(0x1E60_4000 | ((rn as u32) << 5) | rd as u32);
    }

    fn ldr_d(&mut self, rt: u8, rn: u8, offset: u32) {
        self.emit(0xFD40_0000 | ((offset >> 3) << 10) | ((rn as u32) << 5) | rt as u32);
    }

    fn str_d(&mut self, rt: u8, rn: u8, offset: u32) {
        self.emit(0xFD00_0000 | ((offset >> 3) << 10) | ((rn as u32) << 5) | rt as u32);
    }

    /// A two-operand scalar float instruction, given its single-precision
    /// base: setting bit 22 gives the double form. An `s` register is the low
    /// half of the `d` register with the same number, so the allocator's float
    /// registers serve both widths.
    fn fp2(&mut self, single: bool, base: u32, rd: u8, rn: u8, rm: u8) {
        let base = if single { base } else { base | 0x0040_0000 };
        self.emit(base | ((rm as u32) << 16) | ((rn as u32) << 5) | rd as u32);
    }

    /// A one-operand scalar float instruction.
    fn fp1(&mut self, single: bool, base: u32, rd: u8, rn: u8) {
        let base = if single { base } else { base | 0x0040_0000 };
        self.emit(base | ((rn as u32) << 5) | rd as u32);
    }

    /// `fcmp Sn, Sm` and `fcmp Dn, Dm`.
    fn fcmp(&mut self, single: bool, rn: u8, rm: u8) {
        let base = if single { 0x1E20_2000u32 } else { 0x1E60_2000 };
        self.emit(base | ((rm as u32) << 16) | ((rn as u32) << 5));
    }

    /// `fmov Sd, Wn` and `fmov Wd, Sn`: the bits of a single.
    fn fmov_s_w(&mut self, rd: u8, rn: u8) {
        self.emit(0x1E27_0000 | ((rn as u32) << 5) | rd as u32);
    }

    fn fmov_w_s(&mut self, rd: u8, rn: u8) {
        self.emit(0x1E26_0000 | ((rn as u32) << 5) | rd as u32);
    }

    fn ldr_s(&mut self, rt: u8, rn: u8) {
        self.emit(0xBD40_0000 | ((rn as u32) << 5) | rt as u32);
    }

    fn str_s(&mut self, rt: u8, rn: u8) {
        self.emit(0xBD00_0000 | ((rn as u32) << 5) | rt as u32);
    }

    /// `fcmp Dn, Dm`, which sets the flags the `cset` conditions read.
    /// `scvtf`/`ucvtf` and `fcvtzs`/`fcvtzu` from a double, `w` for a 32-bit
    /// integer. `fcvt*` saturates instead of trapping, so the range is checked
    /// before every truncation.
    fn scvtf_d_w(&mut self, rd: u8, rn: u8) {
        self.emit(0x1E62_0000 | ((rn as u32) << 5) | rd as u32);
    }

    fn scvtf_d_x(&mut self, rd: u8, rn: u8) {
        self.emit(0x9E62_0000 | ((rn as u32) << 5) | rd as u32);
    }

    fn ucvtf_d_w(&mut self, rd: u8, rn: u8) {
        self.emit(0x1E63_0000 | ((rn as u32) << 5) | rd as u32);
    }

    fn ucvtf_d_x(&mut self, rd: u8, rn: u8) {
        self.emit(0x9E63_0000 | ((rn as u32) << 5) | rd as u32);
    }

    /// `scvtf`/`ucvtf` into a single: the 64-bit forms round directly to
    /// single precision instead of rounding to a double first.
    fn scvtf_s_w(&mut self, rd: u8, rn: u8) {
        self.emit(0x1E22_0000 | ((rn as u32) << 5) | rd as u32);
    }

    fn ucvtf_s_w(&mut self, rd: u8, rn: u8) {
        self.emit(0x1E23_0000 | ((rn as u32) << 5) | rd as u32);
    }

    fn scvtf_s_x(&mut self, rd: u8, rn: u8) {
        self.emit(0x9E22_0000 | ((rn as u32) << 5) | rd as u32);
    }

    fn ucvtf_s_x(&mut self, rd: u8, rn: u8) {
        self.emit(0x9E23_0000 | ((rn as u32) << 5) | rd as u32);
    }

    fn fcvtzs_w_d(&mut self, rd: u8, rn: u8) {
        self.emit(0x1E78_0000 | ((rn as u32) << 5) | rd as u32);
    }

    fn fcvtzs_x_d(&mut self, rd: u8, rn: u8) {
        self.emit(0x9E78_0000 | ((rn as u32) << 5) | rd as u32);
    }

    fn fcvtzu_w_d(&mut self, rd: u8, rn: u8) {
        self.emit(0x1E79_0000 | ((rn as u32) << 5) | rd as u32);
    }

    fn fcvtzu_x_d(&mut self, rd: u8, rn: u8) {
        self.emit(0x9E79_0000 | ((rn as u32) << 5) | rd as u32);
    }

    fn fcmp_d(&mut self, rn: u8, rm: u8) {
        self.emit(0x1E60_2000 | ((rm as u32) << 16) | ((rn as u32) << 5));
    }

    fn b(&mut self) -> usize {
        let at = self.words.len();
        self.emit(0x1400_0000);
        at
    }

    fn b_cond(&mut self, cond: u8) -> usize {
        let at = self.words.len();
        self.emit(0x5400_0000 | cond as u32);
        at
    }

    fn bl(&mut self) -> usize {
        let at = self.words.len();
        self.emit(0x9400_0000);
        at
    }

    pub fn ret(&mut self) {
        self.emit(0xD65F_03C0);
    }

    /// `sxtw rd, rn`: sign-extend the low 32 bits.
    fn sxtw(&mut self, rd: u8, rn: u8) {
        self.emit(0x9340_7C00 | ((rn as u32) << 5) | rd as u32);
    }

    /// `sxtb rd, rn`: sign-extend the low 8 bits, into 32 or 64 bits.
    fn sxtb(&mut self, rd: u8, rn: u8, wide: bool) {
        let base = if wide { 0x9340_1C00 } else { 0x1300_1C00 };
        self.emit(base | ((rn as u32) << 5) | rd as u32);
    }

    /// `sxth rd, rn`: sign-extend the low 16 bits.
    fn sxth(&mut self, rd: u8, rn: u8, wide: bool) {
        let base = if wide { 0x9340_3C00 } else { 0x1300_3C00 };
        self.emit(base | ((rn as u32) << 5) | rd as u32);
    }

    /// `fcvt`: between the two float widths, `to_single` being demotion.
    fn fcvt(&mut self, to_single: bool, rd: u8, rn: u8) {
        let base = if to_single { 0x1E62_4000 } else { 0x1E22_C000 };
        self.emit(base | ((rn as u32) << 5) | rd as u32);
    }

    /// `lsl rd, rn, #shift` (64-bit), from the UBFM form.
    fn lsl_imm(&mut self, rd: u8, rn: u8, shift: u32) {
        let immr = (64 - shift) & 63;
        let imms = 63 - shift;
        self.emit(0xD340_0000 | (immr << 16) | (imms << 10) | ((rn as u32) << 5) | rd as u32);
    }

    /// `blr rn`: an indirect call, overwriting the link register.
    fn blr(&mut self, rn: u8) {
        self.emit(0xD63F_0000 | ((rn as u32) << 5));
    }

    /// `lsr rd, rn, #shift` (64-bit).
    fn lsr_imm(&mut self, rd: u8, rn: u8, shift: u32) {
        self.emit(0xD340_0000 | (shift << 16) | (63 << 10) | ((rn as u32) << 5) | rd as u32);
    }

    fn label(&mut self) -> u32 {
        self.labels.push(None);
        (self.labels.len() - 1) as u32
    }

    fn place(&mut self, label: u32) {
        self.labels[label as usize] = Some(self.words.len());
    }

    fn b_label(&mut self, label: u32) {
        let at = self.b();
        self.fixups.push((at, label, false));
    }

    fn b_cond_label(&mut self, cond: u8, label: u32) {
        let at = self.b_cond(cond);
        self.cond_fixups.push((at, label));
    }

    /// `cbz rt, label`.
    fn cbz_x(&mut self, rt: u8, label: u32) {
        let at = self.words.len();
        self.emit(0xB400_0000 | rt as u32);
        self.cbz_fixups.push((at, label, rt));
    }

    /// `cbnz rt, label`. The patch in `resolve` only rewrites the offset, so
    /// sharing `cbz_fixups` keeps the opcode.
    fn cbnz_x(&mut self, rt: u8, label: u32) {
        let at = self.words.len();
        self.emit(0xB500_0000 | rt as u32);
        self.cbz_fixups.push((at, label, rt));
    }

    /// Patches a relative branch: `bits` wide, starting at `shift`.
    /// `b`/`bl` keep the offset in the low bits, `b.cond`/`cbz` at bit 5.
    fn patch(&mut self, at: usize, target: usize, base: u32, bits: u32, shift: u32) {
        let rel = (target as i64 - at as i64) as i32 as u32;
        let mask = (1u32 << bits) - 1;
        let imm = (rel & mask) << shift;
        self.words[at] = (self.words[at] & !(mask << shift)) | base | imm;
    }

    fn resolve(&mut self) {
        for (at, label, is_bl) in core::mem::take(&mut self.fixups) {
            let target = self.labels[label as usize].expect("a label was never placed");
            self.patch(
                at,
                target,
                if is_bl { 0x9400_0000 } else { 0x1400_0000 },
                26,
                0,
            );
        }
        for (at, label) in core::mem::take(&mut self.cond_fixups) {
            let target = self.labels[label as usize].expect("a label was never placed");
            self.patch(at, target, 0x5400_0000, 19, 5);
        }
        for (at, label, rt) in core::mem::take(&mut self.cbz_fixups) {
            let target = self.labels[label as usize].expect("a label was never placed");
            // Rt lives in bits 0..4, the offset in bits 5..23.
            self.patch(at, target, 0xB400_0000 | rt as u32, 19, 5);
        }
    }
}

#[derive(Clone, Copy)]
enum Loc {
    Reg(u8),
    /// A float register, named by its `d` number.
    FReg(u8),
    Slot(i32),
}

/// A register the function saves in its prologue, and its class.
#[derive(Clone, Copy)]
struct Saved {
    reg: u8,
    float: bool,
}

#[derive(Clone, Copy)]
struct Ctx<'a> {
    alloc: &'a Allocation,
    saved: &'a [Saved],
    total: i32,
    /// The trap stub at the end of the function.
    trap: u32,
    /// The value of every register an integer constant defines, so an
    /// operation can fold it into an immediate field (D60).
    consts: &'a [Option<i64>],
    /// Constants whose only use folded them; they are not materialised.
    elided: &'a [bool],
    /// Whether the frame is set up here. Where it is not, a return is a plain
    /// `ret`.
    framed: bool,
}

impl Ctx<'_> {
    fn ty_of(&self, r: Reg) -> ValType {
        self.alloc.types[r.0 as usize]
    }

    fn is_float(&self, r: Reg) -> bool {
        matches!(self.ty_of(r), ValType::F32 | ValType::F64)
    }

    fn loc(&self, r: Reg) -> Loc {
        match (self.alloc.reg(r), self.alloc.slot(r)) {
            (Some(phys), _) => {
                if self.is_float(r) {
                    Loc::FReg(FLOAT_MAP[phys.0 as usize])
                } else {
                    Loc::Reg(INT_MAP[phys.0 as usize])
                }
            }
            (None, Some(slot)) => {
                Loc::Slot(-self.total + 8 * self.saved.len() as i32 + slot as i32)
            }
            (None, None) => unreachable!("a register with no home"),
        }
    }

    fn wide(&self, r: Reg) -> bool {
        self.alloc.types[r.0 as usize] == ValType::I64
    }

    fn address_of(&self, asm: &mut Asm, offset: i32) -> u8 {
        let abs = (-offset) as u32;
        asm.add_imm_big(SCRATCH, FP, abs, true);
        SCRATCH
    }

    /// Loads a float into `v`, which must be one of the scratch registers.
    fn read_float_into(&self, asm: &mut Asm, r: Reg, v: u8) {
        match self.loc(r) {
            Loc::FReg(x) => {
                if x != v {
                    asm.fmov_d(v, x);
                }
            }
            Loc::Slot(off) => {
                let base = self.address_of(asm, off);
                asm.ldr_d(v, base, 0);
            }
            Loc::Reg(_) => unreachable!("an integer home for a float"),
        }
    }

    fn write_float(&self, asm: &mut Asm, r: Reg, v: u8) {
        match self.loc(r) {
            Loc::FReg(x) => {
                if x != v {
                    asm.fmov_d(x, v);
                }
            }
            Loc::Slot(off) => {
                asm.fmov_x_d(SCRATCH2, v);
                let base = self.address_of(asm, off);
                asm.str(SCRATCH2, base, 0, 8);
            }
            Loc::Reg(_) => unreachable!("an integer home for a float"),
        }
    }

    fn read(&self, asm: &mut Asm, r: Reg, scratch: u8) -> u8 {
        assert!(!self.is_float(r), "a float read with the integer path");
        match self.loc(r) {
            Loc::Reg(x) => x,
            Loc::FReg(_) => unreachable!("a float register on the integer path"),
            Loc::Slot(off) => {
                let base = self.address_of(asm, off);
                asm.ldr(scratch, base, 0, if self.wide(r) { 8 } else { 4 });
                scratch
            }
        }
    }

    fn write(&self, asm: &mut Asm, r: Reg, src: u8) {
        assert!(
            !self.is_float(r),
            "a float written with the integer path: reg {} is {:?}",
            r.0,
            self.ty_of(r)
        );
        match self.loc(r) {
            Loc::Reg(x) => {
                if x != src {
                    asm.mov_reg(x, src, self.wide(r));
                }
            }
            Loc::FReg(_) => unreachable!("a float register on the integer path"),
            Loc::Slot(off) => {
                let base = self.address_of(asm, off);
                asm.str(src, base, 0, if self.wide(r) { 8 } else { 4 });
            }
        }
    }
}

/// Encodes every function of a lowered program.
pub fn compile(program: &Program, imports: u32) -> Result<Code, Unsupported> {
    let mut asm = Asm::new();
    let mut entries = vec![None; program.functions.len() + imports as usize];
    for fun in &program.functions {
        entries[fun.index as usize] = Some(asm.words.len() as u32);
        encode_function(&mut asm, fun, imports)?;
    }
    asm.resolve();
    for (at, index) in core::mem::take(&mut asm.calls) {
        let target = entries
            .get(index as usize)
            .copied()
            .flatten()
            .ok_or(Unsupported::new("a call of a function with no code"))?;
        asm.patch(at, target as usize, 0x9400_0000, 26, 0);
    }
    Ok(Code {
        words: asm.words,
        entries,
    })
}

/// What the shrink-wrapping pass may have changed about a function: the
/// function to emit, its allocation, and the block that starts the framed
/// region (`None` when the whole function is framed or frameless).
struct Plan<'a> {
    fun: alloc::borrow::Cow<'a, Function>,
    alloc: Allocation,
    frame_block: Option<usize>,
}

/// True when every register `r` of the frameless region (the blocks before
/// `frame_block`, and the arguments its last block hands on) lives in a
/// caller-saved integer register: such code touches no callee-saved register,
/// no frame slot and no stack.
fn region_is_frameless(fun: &Function, alloc: &Allocation, frame_block: usize) -> bool {
    let ok = |r: &Reg| {
        !matches!(alloc.types[r.index()], ValType::F32 | ValType::F64)
            && alloc
                .reg(*r)
                .is_some_and(|p| p.0 as usize >= regalloc::INT_REGISTERS)
    };
    let block_ok = |b: &crate::Block| {
        b.params.iter().all(ok)
            && b.insts
                .iter()
                .all(|i| i.src.iter().all(ok) && i.dst.iter().all(ok))
            && match &b.term {
                Terminator::Return(values) => values.iter().all(ok),
                Terminator::Br { args, .. } => args.iter().all(ok),
                Terminator::BrIf { cond, args, .. } => ok(cond) && args.iter().all(ok),
                _ => false,
            }
    };
    fun.blocks[..=frame_block].iter().all(block_ok)
}

fn plan(fun: &Function) -> Plan<'_> {
    let allocate = |f: &Function| {
        regalloc::allocate_pools(
            f,
            regalloc::INT_REGISTERS,
            regalloc::FLOAT_REGISTERS,
            VOLATILE,
        )
    };
    if let Some(split) = crate::shrink::split(fun) {
        let mut alloc = allocate(&split.fun);
        // The entry's parameters stay where they arrive. Nothing in the
        // frameless region writes `x0`–`x5` before it returns, and the move
        // into the original entry (after the frame is set up) reads them.
        let params = &split.fun.blocks[0].params;
        for (i, p) in params.iter().enumerate() {
            alloc.regs[p.index()] = Some(regalloc::PhysReg(
                (regalloc::INT_REGISTERS + VOLATILE + i) as u8,
            ));
        }
        if region_is_frameless(&split.fun, &alloc, split.frame_block) {
            return Plan {
                frame_block: Some(split.frame_block),
                alloc,
                fun: alloc::borrow::Cow::Owned(split.fun),
            };
        }
    }
    Plan {
        alloc: allocate(fun),
        fun: alloc::borrow::Cow::Borrowed(fun),
        frame_block: None,
    }
}

/// Saves the frame pointer, the link register and the callee-saved registers,
/// and traps when the stack is below the runtime's limit. Returns the label of
/// the out-of-line overflow stub, which the caller places after the epilogue.
fn emit_frame_setup(asm: &mut Asm, ctx: &Ctx) -> u32 {
    asm.emit(0xA9BF_7BFD); // stp x29, x30, [sp, #-16]!
    asm.emit(0x9100_03FD); // mov x29, sp
    if ctx.total > 0 {
        asm.add_imm_big(SP, SP, ctx.total as u32, true);
    }
    let mut i = 0;
    while i < ctx.saved.len() {
        let s = ctx.saved[i];
        // Integer registers are sorted first, so neighbours pair up; a pair is
        // one store instead of two.
        if !s.float
            && let Some(next) = ctx.saved.get(i + 1).filter(|n| !n.float)
        {
            asm.stp(s.reg, next.reg, SP, (8 * i) as u32);
            i += 2;
            continue;
        }
        if s.float {
            asm.str_d(s.reg, SP, (8 * i) as u32);
        } else {
            asm.str(s.reg, SP, (8 * i) as u32, 8);
        }
        i += 1;
    }
    emit_stack_check(asm)
}

/// `sp` must stay above the limit the runtime installed; runaway recursion
/// traps instead of walking into the guard page. Returns the label of the
/// out-of-line overflow stub, which the caller places after its epilogue, so
/// the common case falls through without a taken branch.
fn emit_stack_check(asm: &mut Asm) -> u32 {
    asm.ldr(SCRATCH4, INSTANCE, LIMIT, 8);
    // cmp sp, x12: the shifted-register form cannot name `sp`, the extended one can.
    asm.emit(0xEB20_63FF | (SCRATCH4 as u32) << 16);
    let overflow = asm.label();
    asm.b_cond_label(LS, overflow);
    overflow
}

/// Moves the incoming arguments to the homes of the entry block's parameters.
fn emit_entry_params(asm: &mut Asm, ctx: &Ctx, fun: &Function) {
    let (mut ints, mut floats, mut slot) = (0usize, 0usize, 0usize);
    for p in &fun.blocks[fun.entry as usize].params {
        if ctx.is_float(*p) {
            if floats < ARG_FREGS.len() {
                ctx.write_float(asm, *p, ARG_FREGS[floats]);
                floats += 1;
            } else {
                let at = (16 + 16 * slot) as u32;
                asm.ldr(SCRATCH2, FP, at, 8);
                asm.fmov_d_x(FSCRATCH, SCRATCH2);
                ctx.write_float(asm, *p, FSCRATCH);
                slot += 1;
            }
        } else if ints < ARG_REGS.len() {
            ctx.write(asm, *p, ARG_REGS[ints]);
            ints += 1;
        } else {
            let at = (16 + 16 * slot) as u32;
            asm.ldr(SCRATCH2, FP, at, if ctx.wide(*p) { 8 } else { 4 });
            ctx.write(asm, *p, SCRATCH2);
            slot += 1;
        }
    }
}

fn encode_function(asm: &mut Asm, source: &Function, imports: u32) -> Result<(), Unsupported> {
    let Plan {
        fun,
        alloc,
        frame_block,
    } = plan(source);
    let fun: &Function = &fun;
    let mut saved: Vec<Saved> = Vec::new();
    for (i, p) in alloc.regs.iter().enumerate() {
        let Some(p) = p else { continue };
        let float = matches!(alloc.types[i], ValType::F32 | ValType::F64);
        // The caller-saved registers are not ours to preserve.
        if !float && p.0 as usize >= regalloc::INT_REGISTERS {
            continue;
        }
        let reg = if float {
            FLOAT_MAP[p.0 as usize]
        } else {
            INT_MAP[p.0 as usize]
        };
        if !saved.iter().any(|s| s.reg == reg && s.float == float) {
            saved.push(Saved { reg, float });
        }
    }
    saved.sort_unstable_by_key(|s| (s.float, s.reg));
    let total = (((8 * saved.len() + alloc.frame.size as usize) + 15) & !15) as i32;
    // A function that calls nothing, keeps nothing in a callee-saved register
    // and spills nothing needs no frame at all: no `sp` adjustment, no saves,
    // no stack check (it cannot recurse), and `ret` is its whole epilogue.
    // Stack-passed parameters are read through the frame pointer, so they need
    // the frame.
    let has_call = fun
        .blocks
        .iter()
        .any(|b| b.insts.iter().any(|i| i.op.is_call()));
    let all_in_regs = {
        let params = &fun.blocks[fun.entry as usize].params;
        let floats = params
            .iter()
            .filter(|p| matches!(alloc.types[p.index()], ValType::F32 | ValType::F64))
            .count();
        floats <= ARG_FREGS.len() && params.len() - floats <= ARG_REGS.len()
    };
    let frameless = frame_block.is_none()
        && !has_call
        && saved.is_empty()
        && alloc.frame.size == 0
        && all_in_regs;
    let trap_label = asm.label();
    let (consts, elided) = const_tables(fun, alloc.types.len());
    let framed = Ctx {
        alloc: &alloc,
        saved: &saved,
        total,
        trap: trap_label,
        consts: &consts,
        elided: &elided,
        framed: true,
    };
    // The blocks before the frame is set up run with the plain epilogue.
    let bare = Ctx {
        framed: false,
        total: 0,
        saved: &[],
        ..framed
    };

    // The stub that ends a trap in the frameless part: nothing to unwind.
    let bare_exit = asm.label();
    let mut overflow = None;
    let mut bare_overflow = None;
    let start = if frameless || frame_block.is_some() {
        // A frameless function makes the same check a framed one makes, so a
        // call with too little stack traps whether or not the optimiser
        // removed the frame. A shrink-wrapped function checks where it leaves
        // without a frame (the start of its early exit, below) and, on the
        // other path, in `emit_frame_setup`, exactly as it did unwrapped: the
        // frame check covers the entry check there, so making both would only
        // cost the common slow path three instructions.
        if frameless {
            bare_overflow = Some(emit_stack_check(asm));
        }
        &bare
    } else {
        overflow = Some(emit_frame_setup(asm, &framed));
        &framed
    };
    emit_entry_params(asm, start, fun);

    let mut labels: Vec<u32> = Vec::new();
    for _ in &fun.blocks {
        labels.push(asm.label());
    }
    let (uses, defs) = count_uses(fun, alloc.types.len());
    for (b, block) in fun.blocks.iter().enumerate() {
        asm.place(labels[b]);
        // Block 1 of a shrink-wrapped function is the first block of the
        // frameless early exit, entered only from the copied test.
        if frame_block.is_some() && b == 1 {
            bare_overflow = Some(emit_stack_check(asm));
        }
        if frame_block == Some(b) {
            overflow = Some(emit_frame_setup(asm, &framed));
        }
        let ctx = if frameless || frame_block.is_some_and(|f| b < f) {
            &bare
        } else {
            &framed
        };
        // A comparison that only feeds the `br_if` after it sets the flags and
        // the branch reads them: no `cset`, no register, no second `cmp`.
        let fused = fusable(ctx, block, &uses, &defs);
        for (k, inst) in block.insts.iter().enumerate() {
            match fused {
                Some((at, _)) if at == k => {
                    let Op::Num(op) = inst.op else {
                        unreachable!("only a numeric comparison is fused")
                    };
                    let wide = (0x50..=0x5A).contains(&op) || ctx.wide(inst.src[0]);
                    compare_flags(asm, ctx, inst, wide);
                }
                _ => encode_inst(asm, ctx, inst, imports)?,
            }
        }
        let next = (b + 1 < fun.blocks.len()).then_some(b as u32 + 1);
        encode_term(
            asm,
            ctx,
            fun,
            &block.term,
            &labels,
            next,
            fused.map(|(_, cc)| cc),
        )?;
    }
    // The one exit every trap uses. The frame is intact at every trap site, so
    // the ordinary epilogue unwinds correctly from anywhere. A frameless
    // function has nothing to unwind: its exit is `ret`.
    asm.place(trap_label);
    epilogue(asm, if frameless { &bare } else { &framed });
    if let Some(overflow) = overflow {
        asm.place(overflow);
        trap(asm, TRAP_STACK, trap_label);
    }
    if let Some(overflow) = bare_overflow {
        asm.place(overflow);
        trap(
            asm,
            TRAP_STACK,
            if frameless { trap_label } else { bare_exit },
        );
    }
    asm.place(bare_exit);
    asm.ret();
    Ok(())
}

fn encode_inst(
    asm: &mut Asm,
    ctx: &Ctx,
    inst: &crate::Inst,
    imports: u32,
) -> Result<(), Unsupported> {
    match &inst.op {
        Op::Const(c) => {
            // A constant that an operation folded into its immediate field and
            // that nothing else reads needs no instruction (D60).
            if ctx
                .elided
                .get(inst.dst[0].index())
                .copied()
                .unwrap_or(false)
            {
                return Ok(());
            }
            let (v, wide) = match c {
                Const::I32(v) => (*v as u32 as u64, false),
                Const::I64(v) => (*v as u64, true),
                Const::F32(bits) => {
                    asm.mov_imm(SCRATCH2, *bits as u64, false);
                    asm.fmov_s_w(FSCRATCH, SCRATCH2);
                    ctx.write_float(asm, inst.dst[0], FSCRATCH);
                    return Ok(());
                }
                Const::F64(bits) => {
                    asm.mov_imm(SCRATCH2, *bits, true);
                    asm.fmov_d_x(FSCRATCH, SCRATCH2);
                    ctx.write_float(asm, inst.dst[0], FSCRATCH);
                    return Ok(());
                }
            };
            // A materialised constant costs a `movz`/`movk` pair; writing it
            // straight into the home register saves the copy through scratch.
            match ctx.loc(inst.dst[0]) {
                Loc::Reg(x) => asm.mov_imm(x, v, wide),
                _ => {
                    asm.mov_imm(SCRATCH2, v, wide);
                    ctx.write(asm, inst.dst[0], SCRATCH2);
                }
            }
        }
        Op::Copy => {
            if ctx.is_float(inst.src[0]) {
                ctx.read_float_into(asm, inst.src[0], FSCRATCH);
                ctx.write_float(asm, inst.dst[0], FSCRATCH);
            } else {
                let v = ctx.read(asm, inst.src[0], SCRATCH2);
                ctx.write(asm, inst.dst[0], v);
            }
        }
        Op::Num(op) => encode_num(asm, ctx, inst, *op)?,
        Op::Select => {
            if ctx.is_float(inst.dst[0]) {
                // `select a b cond` keeps `a` when `cond` is not zero. The
                // float values stay in their own registers, so a branch is
                // cheaper than moving them through the integer file.
                let cond = ctx.read(asm, inst.src[2], SCRATCH2);
                let from_b = asm.label();
                let done = asm.label();
                asm.cbz_x(cond, from_b);
                ctx.read_float_into(asm, inst.src[0], FSCRATCH);
                asm.b_label(done);
                asm.place(from_b);
                ctx.read_float_into(asm, inst.src[1], FSCRATCH);
                asm.place(done);
                ctx.write_float(asm, inst.dst[0], FSCRATCH);
                return Ok(());
            }
            let wide = ctx.wide(inst.dst[0]);
            let a = ctx.read(asm, inst.src[0], SCRATCH2);
            asm.mov_reg(SCRATCH3, a, wide);
            let b = ctx.read(asm, inst.src[1], SCRATCH4);
            let cond = ctx.read(asm, inst.src[2], SCRATCH2);
            asm.cmp_zero(cond, false);
            asm.csel(SCRATCH3, SCRATCH3, b, NE, wide);
            ctx.write(asm, inst.dst[0], SCRATCH3);
        }
        Op::GlobalGet(i) => {
            let dst = inst.dst[0];
            if ctx.is_float(dst) {
                asm.ldr(SCRATCH2, INSTANCE, GLOBALS + 8 * *i, 8);
                asm.fmov_d_x(FSCRATCH, SCRATCH2);
                ctx.write_float(asm, dst, FSCRATCH);
            } else {
                asm.ldr(
                    SCRATCH2,
                    INSTANCE,
                    GLOBALS + 8 * *i,
                    if ctx.wide(dst) { 8 } else { 4 },
                );
                ctx.write(asm, dst, SCRATCH2);
            }
        }
        Op::GlobalSet(i) => {
            if ctx.is_float(inst.src[0]) {
                ctx.read_float_into(asm, inst.src[0], FSCRATCH);
                asm.fmov_x_d(SCRATCH2, FSCRATCH);
                asm.str(SCRATCH2, INSTANCE, GLOBALS + 8 * *i, 8);
            } else {
                let v = ctx.read(asm, inst.src[0], SCRATCH2);
                asm.str(
                    v,
                    INSTANCE,
                    GLOBALS + 8 * *i,
                    if ctx.wide(inst.src[0]) { 8 } else { 4 },
                );
            }
        }
        Op::Call(index) => encode_call(asm, ctx, inst, *index, imports)?,
        Op::Unreachable => trap(asm, TRAP_UNREACHABLE, ctx.trap),
        Op::TruncSat(n) => trunc_sat(asm, ctx, inst, *n),
        Op::Load(op, mem) => encode_load(asm, ctx, inst, *op, mem)?,
        Op::Store(op, mem) => encode_store(asm, ctx, inst, *op, mem)?,
        Op::MemorySize => {
            asm.ldr(SCRATCH2, INSTANCE, 8, 8);
            asm.lsr_imm(SCRATCH2, SCRATCH2, 16);
            ctx.write(asm, inst.dst[0], SCRATCH2);
        }
        Op::MemoryGrow => {
            // The host owns the allocation, so growth goes through the hook in
            // instance word 7 (D52); without one the grow fails with -1.
            let delta = match inst.src.first() {
                Some(v) => ctx.read(asm, *v, SCRATCH2),
                None => return Err(Unsupported::new("a grow without a delta")),
            };
            asm.ldr(SCRATCH5, INSTANCE, GROW, 8);
            let no_hook = asm.label();
            asm.cbz_x(SCRATCH5, no_hook);
            asm.mov_reg(1, delta, false);
            asm.mov_reg(0, INSTANCE, true);
            asm.blr(SCRATCH5);
            let done = asm.label();
            asm.b_label(done);
            asm.place(no_hook);
            asm.mov_imm(0, 0xFFFF_FFFF, false);
            asm.place(done);
            ctx.write(asm, inst.dst[0], 0);
        }
        Op::MemoryCopy => encode_memory_copy(asm, ctx, inst)?,
        Op::MemoryFill => encode_memory_fill(asm, ctx, inst)?,
        Op::CallIndirect { ty, table } => encode_call_indirect(asm, ctx, inst, *ty, *table)?,
    }
    Ok(())
}

/// Sets the flags for an integer comparison (`cmp a, b` or `cmp a, #imm`).
fn compare_flags(asm: &mut Asm, ctx: &Ctx, inst: &crate::Inst, wide: bool) {
    let a = ctx.read(asm, inst.src[0], SCRATCH2);
    match bin_const(ctx, inst).and_then(imm12) {
        Some(imm) => asm.cmp_imm(a, imm, wide),
        None => {
            let b = ctx.read(asm, inst.src[1], SCRATCH3);
            asm.cmp_reg(a, b, wide);
        }
    }
}

/// The position and condition code of a comparison that a `br_if` can branch
/// on directly instead of going through a 0/1 register: an integer comparison
/// whose only reader is the terminator, followed in its block only by copies
/// and constants (they are `mov`s, which leave the flags alone; the front end
/// writes the locals back in exactly that place).
fn fusable(ctx: &Ctx, block: &crate::Block, uses: &[u32], defs: &[u32]) -> Option<(usize, u8)> {
    let Terminator::BrIf { cond, .. } = &block.term else {
        return None;
    };
    let at = block
        .insts
        .iter()
        .rposition(|i| !matches!(i.op, Op::Copy | Op::Const(_)))?;
    let inst = &block.insts[at];
    let Op::Num(op) = inst.op else { return None };
    let cc = compare(op)?;
    if inst.dst.first() != Some(cond)
        || ctx.is_float(inst.src[0])
        || uses[cond.index()] != 1
        || defs[cond.index()] != 1
    {
        return None;
    }
    Some((at, cc))
}

/// How many times each register is read and written in the function.
fn count_uses(fun: &Function, n: usize) -> (Vec<u32>, Vec<u32>) {
    let (mut uses, mut defs) = (vec![0u32; n], vec![0u32; n]);
    let mut read = |r: &crate::Reg| {
        if let Some(c) = uses.get_mut(r.index()) {
            *c += 1;
        }
    };
    for b in &fun.blocks {
        for i in &b.insts {
            i.src.iter().for_each(&mut read);
        }
        match &b.term {
            Terminator::Br { args, .. } => args.iter().for_each(&mut read),
            Terminator::BrIf { cond, args, .. } => {
                read(cond);
                args.iter().for_each(&mut read);
            }
            Terminator::BrTable { index, args, .. } => {
                read(index);
                args.iter().for_each(&mut read);
            }
            Terminator::Return(values) => values.iter().for_each(&mut read),
            _ => {}
        }
        for p in &b.params {
            defs[p.index()] += 1;
        }
        for i in &b.insts {
            for d in &i.dst {
                defs[d.index()] += 1;
            }
        }
    }
    (uses, defs)
}

fn compare(op: u8) -> Option<u8> {
    Some(match op {
        0x46 | 0x51 => EQ,
        0x47 | 0x52 => NE,
        0x48 | 0x53 => 11, // lt
        0x49 | 0x54 => 3,  // lo
        0x4A | 0x55 => GT,
        0x4B | 0x56 => HI,
        0x4C | 0x57 => LE,
        0x4D | 0x58 => LS,
        0x4E | 0x59 => 10, // ge
        0x4F | 0x5A => 2,  // hs
        _ => return None,
    })
}

fn encode_num(asm: &mut Asm, ctx: &Ctx, inst: &crate::Inst, op: u8) -> Result<(), Unsupported> {
    let dst = inst.dst[0];
    if (0x5B..=0x66).contains(&op) || (0x8B..=0xA6).contains(&op) {
        return encode_float_num(asm, ctx, inst, op);
    }
    if (0xA8..=0xBF).contains(&op) && op != 0xAC && op != 0xAD {
        return encode_convert(asm, ctx, inst, op);
    }
    if ctx.is_float(inst.src[0]) || ctx.is_float(dst) {
        return Err(Unsupported::new("this float operation"));
    }
    let wide = match op {
        0x50..=0x5A | 0x79..=0x8A => true,
        _ => ctx.wide(inst.src[0]),
    };
    if let Some(cond) = compare(op) {
        compare_flags(asm, ctx, inst, wide);
        asm.cset(SCRATCH2, cond, false);
        ctx.write(asm, dst, SCRATCH2);
        return Ok(());
    }
    // A constant in the second operand becomes an immediate, and the `Const`
    // itself disappears when this was its only use (D60).
    if let Some(f) = bin_const(ctx, inst).and_then(|v| fold(op, v, wide)) {
        let a = ctx.read(asm, inst.src[0], SCRATCH2);
        let out = match ctx.loc(dst) {
            Loc::Reg(x) => x,
            _ => SCRATCH2,
        };
        match f {
            Fold::Add(imm) => asm.add_imm(out, a, imm, false, wide),
            Fold::Sub(imm) => asm.add_imm(out, a, imm, true, wide),
            Fold::Logic(kind, imm) => asm.logic_imm(kind, out, a, imm, wide),
            Fold::Lsl(shift) => {
                if wide {
                    asm.lsl_imm(out, a, shift);
                } else {
                    asm.lsl_imm_w(out, a, shift);
                }
            }
            Fold::MulAdd(shift) => asm.add_reg_shift(out, a, a, shift, false, wide),
        }
        ctx.write(asm, dst, out);
        return Ok(());
    }
    match op {
        0x45 | 0x50 => {
            let a = ctx.read(asm, inst.src[0], SCRATCH2);
            asm.cmp_zero(a, wide);
            asm.cset(SCRATCH2, EQ, false);
            ctx.write(asm, dst, SCRATCH2);
        }
        0x6A | 0x7C => logic_bin(asm, ctx, inst, 1, wide),
        0x6B | 0x7D => logic_bin(asm, ctx, inst, 0, wide),
        0x6C | 0x7E => mul_bin(asm, ctx, inst, wide),
        0x71 | 0x83 => logic_bin(asm, ctx, inst, 3, wide),
        0x72 | 0x84 => logic_bin(asm, ctx, inst, 2, wide),
        0x73 | 0x85 => logic_bin(asm, ctx, inst, 4, wide),
        0x74 | 0x86 => shift_bin(asm, ctx, inst, 0, wide),
        0x75 | 0x87 => shift_bin(asm, ctx, inst, 2, wide),
        0x76 | 0x88 => shift_bin(asm, ctx, inst, 1, wide),
        0x77 | 0x89 => rotate(asm, ctx, inst, true, wide),
        0x78 | 0x8A => shift_bin(asm, ctx, inst, 3, wide),
        0x6D | 0x7F => divmod(asm, ctx, inst, true, true, wide),
        0x6E | 0x80 => divmod(asm, ctx, inst, false, true, wide),
        0x6F | 0x81 => divmod(asm, ctx, inst, true, false, wide),
        0x70 | 0x82 => divmod(asm, ctx, inst, false, false, wide),
        0xA7 => {
            let a = ctx.read(asm, inst.src[0], SCRATCH2);
            asm.mov_reg(SCRATCH2, a, false);
            ctx.write(asm, dst, SCRATCH2);
        }
        0xAC => {
            let a = ctx.read(asm, inst.src[0], SCRATCH2);
            asm.sxtw(SCRATCH2, a);
            ctx.write(asm, dst, SCRATCH2);
        }
        0xAD => {
            let a = ctx.read(asm, inst.src[0], SCRATCH2);
            asm.mov_reg(SCRATCH2, a, false);
            ctx.write(asm, dst, SCRATCH2);
        }
        // The sign extensions have their own instructions.
        0xC0 => {
            let a = ctx.read(asm, inst.src[0], SCRATCH2);
            asm.sxtb(SCRATCH2, a, false);
            ctx.write(asm, dst, SCRATCH2);
        }
        0xC1 => {
            let a = ctx.read(asm, inst.src[0], SCRATCH2);
            asm.sxth(SCRATCH2, a, false);
            ctx.write(asm, dst, SCRATCH2);
        }
        0xC2 => {
            let a = ctx.read(asm, inst.src[0], SCRATCH2);
            asm.sxtb(SCRATCH2, a, true);
            ctx.write(asm, dst, SCRATCH2);
        }
        0xC3 => {
            let a = ctx.read(asm, inst.src[0], SCRATCH2);
            asm.sxth(SCRATCH2, a, true);
            ctx.write(asm, dst, SCRATCH2);
        }
        0xC4 => {
            let a = ctx.read(asm, inst.src[0], SCRATCH2);
            asm.sxtw(SCRATCH2, a);
            ctx.write(asm, dst, SCRATCH2);
        }
        0x67 | 0x79 => {
            let a = ctx.read(asm, inst.src[0], SCRATCH2);
            asm.clz(SCRATCH2, a, wide);
            ctx.write(asm, dst, SCRATCH2);
        }
        0x68 | 0x7A => {
            let a = ctx.read(asm, inst.src[0], SCRATCH2);
            asm.rbit(SCRATCH2, a, wide);
            asm.clz(SCRATCH2, SCRATCH2, wide);
            ctx.write(asm, dst, SCRATCH2);
        }
        0x69 | 0x7B => {
            let a = ctx.read(asm, inst.src[0], SCRATCH2);
            asm.mov_reg(SCRATCH2, a, wide);
            popcnt_swar(asm, SCRATCH2, SCRATCH3, SCRATCH4, wide);
            ctx.write(asm, dst, SCRATCH2);
        }
        _ => return Err(Unsupported::new("this numeric operation")),
    }
    Ok(())
}

/// `and`, `or`, `xor` and `add`/`sub` share the "two registers in, one out"
/// shape: kind 0 = sub, 1 = add, 2 = or, 3 = and, 4 = xor.
/// `popcnt` from the mask-and-add sequence, which needs no optional
/// instructions: the value is folded down six times and the byte sum is
/// scaled out by the last multiply.
fn popcnt_swar(asm: &mut Asm, x: u8, mask: u8, tmp: u8, wide: bool) {
    let (m1, m2, m3, m4, shift) = if wide {
        (
            0x5555_5555_5555_5555u64,
            0x3333_3333_3333_3333,
            0x0F0F_0F0F_0F0F_0F0F,
            0x0101_0101_0101_0101,
            56,
        )
    } else {
        (0x5555_5555u64, 0x3333_3333, 0x0F0F_0F0F, 0x0101_0101, 24)
    };
    asm.mov_imm(mask, m1, wide);
    asm.lsr_imm(tmp, x, 1);
    asm.logic_reg(0, tmp, tmp, mask, wide);
    asm.add_reg(x, x, tmp, true, wide);
    asm.mov_imm(mask, m2, wide);
    asm.lsr_imm(tmp, x, 2);
    asm.logic_reg(0, x, x, mask, wide);
    asm.logic_reg(0, tmp, tmp, mask, wide);
    asm.add_reg(x, x, tmp, false, wide);
    asm.mov_imm(mask, m3, wide);
    asm.lsr_imm(tmp, x, 4);
    asm.add_reg(x, x, tmp, false, wide);
    asm.logic_reg(0, x, x, mask, wide);
    asm.mov_imm(mask, m4, wide);
    asm.mul(x, x, mask, wide);
    asm.lsr_imm(x, x, shift);
}

/// The register an instruction writes its integer result into: the value's own
/// register when it has one, otherwise the scratch register that the store to
/// its frame slot reads (D60).
fn out_reg(ctx: &Ctx, dst: Reg) -> u8 {
    match ctx.loc(dst) {
        Loc::Reg(x) => x,
        _ => SCRATCH2,
    }
}

fn logic_bin(asm: &mut Asm, ctx: &Ctx, inst: &crate::Inst, kind: u32, wide: bool) {
    let a = ctx.read(asm, inst.src[0], SCRATCH2);
    let b = ctx.read(asm, inst.src[1], SCRATCH3);
    let out = out_reg(ctx, inst.dst[0]);
    match kind {
        0 => asm.add_reg(out, a, b, true, wide),
        1 => asm.add_reg(out, a, b, false, wide),
        2 => asm.logic_reg(1, out, a, b, wide),
        3 => asm.logic_reg(0, out, a, b, wide),
        _ => asm.logic_reg(2, out, a, b, wide),
    }
    ctx.write(asm, inst.dst[0], out);
}

/// kind: 0 = lsl, 1 = lsr, 2 = asr, 3 = ror.
fn shift_bin(asm: &mut Asm, ctx: &Ctx, inst: &crate::Inst, kind: u32, wide: bool) {
    let a = ctx.read(asm, inst.src[0], SCRATCH2);
    let b = ctx.read(asm, inst.src[1], SCRATCH3);
    let out = out_reg(ctx, inst.dst[0]);
    asm.shift_reg(kind, out, a, b, wide);
    ctx.write(asm, inst.dst[0], out);
}

fn mul_bin(asm: &mut Asm, ctx: &Ctx, inst: &crate::Inst, wide: bool) {
    let a = ctx.read(asm, inst.src[0], SCRATCH2);
    let b = ctx.read(asm, inst.src[1], SCRATCH3);
    let out = out_reg(ctx, inst.dst[0]);
    asm.mul(out, a, b, wide);
    ctx.write(asm, inst.dst[0], out);
}

/// The immediate an operation folded a constant operand into.
#[derive(Clone, Copy)]
enum Fold {
    Add(u32),
    Sub(u32),
    /// `and`, `orr` or `eor`, with the bitmask encoding.
    Logic(u32, (u32, u32, u32)),
    Lsl(u32),
    /// A multiply by 2^k + 1, which is `a + (a << k)`.
    MulAdd(u32),
}

/// The constant in a binary operation's second operand, if it has one.
fn bin_const(ctx: &Ctx, inst: &crate::Inst) -> Option<i64> {
    let r = *inst.src.get(1)?;
    ctx.consts.get(r.index()).copied().flatten()
}

/// A 12-bit immediate, which `add`, `sub` and `cmp` accept.
fn imm12(v: i64) -> Option<u32> {
    (0..=0xFFF).contains(&v).then_some(v as u32)
}

/// How `op` can fold the constant `v` into an immediate field, if at all.
fn fold(op: u8, v: i64, wide: bool) -> Option<Fold> {
    match op {
        // `a + (-1)` is `a - 1`, and `a - (-1)` is `a + 1`.
        0x6A | 0x7C => match (imm12(v), imm12(-v)) {
            (Some(imm), _) => Some(Fold::Add(imm)),
            (None, Some(imm)) => Some(Fold::Sub(imm)),
            _ => None,
        },
        0x6B | 0x7D => match (imm12(v), imm12(-v)) {
            (Some(imm), _) => Some(Fold::Sub(imm)),
            (None, Some(imm)) => Some(Fold::Add(imm)),
            _ => None,
        },
        0x71 | 0x83 => bitmask(v, wide).map(|imm| Fold::Logic(0, imm)),
        0x72 | 0x84 => bitmask(v, wide).map(|imm| Fold::Logic(1, imm)),
        0x73 | 0x85 => bitmask(v, wide).map(|imm| Fold::Logic(2, imm)),
        // A multiply by a power of two is a shift, and one by 2^k + 1 is an add
        // of the value to its own shifted self.
        0x6C | 0x7E => {
            let u = if wide { v as u64 } else { v as u32 as u64 };
            let limit = if wide { 1u64 << 63 } else { 1 << 31 };
            if u.is_power_of_two() {
                return Some(Fold::Lsl(u.trailing_zeros()));
            }
            let rest = u.wrapping_sub(1);
            let fits = if wide {
                rest.is_power_of_two()
            } else {
                rest.is_power_of_two() && u <= limit
            };
            fits.then(|| Fold::MulAdd(rest.trailing_zeros()))
        }
        _ => None,
    }
}

/// Encodes `value` as an ARM64 bitmask immediate. The space is small (two `N`
/// values, 64 sizes and 64 rotations), so it is searched instead of derived;
/// the search happens while compiling, never while running.
fn bitmask(value: i64, wide: bool) -> Option<(u32, u32, u32)> {
    let bits = if wide { 64 } else { 32 };
    let v = if wide {
        value as u64
    } else {
        value as u32 as u64
    };
    for n in 0..if wide { 2 } else { 1 } {
        for imms in 0..64 {
            for immr in 0..64 {
                if decode_bitmask(n, immr, imms, bits) == Some(v) {
                    return Some((n, immr, imms));
                }
            }
        }
    }
    None
}

/// The mask a bitmask immediate denotes: `len` picks the element size, then the
/// pattern is a run of ones rotated inside that element and repeated.
fn decode_bitmask(n: u32, immr: u32, imms: u32, bits: u32) -> Option<u64> {
    let field = (n << 6) | (!imms & 0x3F);
    if field == 0 {
        return None;
    }
    let len = 31 - field.leading_zeros();
    let esize = 1u32 << len;
    if esize > bits {
        return None;
    }
    let ones = |count: u32| {
        if count >= 64 {
            u64::MAX
        } else {
            (1u64 << count) - 1
        }
    };
    let levels = esize - 1;
    let s = imms & levels;
    let r = immr & levels;
    let element = if s == levels {
        ones(esize)
    } else {
        ones(s + 1)
    };
    let rotated = if r == 0 {
        element
    } else {
        ((element >> r) | (element << (esize - r))) & ones(esize)
    };
    let mut out = 0u64;
    let mut i = 0;
    while i < bits {
        out |= rotated << i;
        i += esize;
    }
    Some(out)
}

/// The value of every register an integer constant defines, and which of those
/// constants an operation folded, with a single use, into an immediate.
fn const_tables(fun: &Function, regs: usize) -> (Vec<Option<i64>>, Vec<bool>) {
    let mut consts: Vec<Option<i64>> = vec![None; regs];
    let mut defs = vec![0u32; regs];
    let mut uses = vec![0u32; regs];
    let mut candidates: Vec<(u8, Reg, bool)> = Vec::new();
    for block in &fun.blocks {
        for r in &block.params {
            defs[r.index()] += 1;
        }
        for inst in &block.insts {
            for r in &inst.src {
                uses[r.index()] += 1;
            }
            for r in &inst.dst {
                defs[r.index()] += 1;
            }
            match &inst.op {
                Op::Const(Const::I32(v)) => consts[inst.dst[0].index()] = Some(*v as i64),
                Op::Const(Const::I64(v)) => consts[inst.dst[0].index()] = Some(*v),
                Op::Num(op) if inst.src.len() == 2 => {
                    candidates.push((*op, inst.src[1], matches!(op, 0x7C..=0x8A)));
                }
                _ => {}
            }
        }
        for r in term_uses(&block.term) {
            uses[r.index()] += 1;
        }
    }
    // A register written again is not the constant any more. Locals start as a
    // constant and are then rewritten through `Copy`, so the definition count
    // is what makes the table sound; without it a loop bound compared against a
    // local read its initial zero.
    for (i, c) in consts.iter_mut().enumerate() {
        if defs[i] != 1 {
            *c = None;
        }
    }
    let mut elided = vec![false; regs];
    for (op, r, wide) in candidates {
        let Some(v) = consts.get(r.index()).copied().flatten() else {
            continue;
        };
        if uses[r.index()] == 1 && fold(op, v, wide).is_some() {
            elided[r.index()] = true;
        }
    }
    (consts, elided)
}

fn term_uses(term: &Terminator) -> Vec<Reg> {
    match term {
        Terminator::Br { args, .. } => args.clone(),
        Terminator::BrIf { cond, args, .. } => {
            let mut out = args.clone();
            out.push(*cond);
            out
        }
        Terminator::BrTable { index, args, .. } => {
            let mut out = args.clone();
            out.push(*index);
            out
        }
        Terminator::Return(args) => args.clone(),
        _ => Vec::new(),
    }
}

/// `rotl` is `ror` by the negated count.
fn rotate(asm: &mut Asm, ctx: &Ctx, inst: &crate::Inst, left: bool, wide: bool) {
    let a = ctx.read(asm, inst.src[0], SCRATCH2);
    asm.mov_reg(SCRATCH3, a, wide);
    let b = ctx.read(asm, inst.src[1], SCRATCH4);
    if left {
        asm.add_reg(SCRATCH4, ZR, b, true, wide);
    }
    asm.shift_reg(3, SCRATCH3, SCRATCH3, SCRATCH4, wide);
    ctx.write(asm, inst.dst[0], SCRATCH3);
}

fn divmod(asm: &mut Asm, ctx: &Ctx, inst: &crate::Inst, signed: bool, quotient: bool, wide: bool) {
    let a = ctx.read(asm, inst.src[0], SCRATCH2);
    asm.mov_reg(SCRATCH3, a, wide);
    let b = ctx.read(asm, inst.src[1], SCRATCH4);
    // ARM64 returns 0 for division by zero and `INT_MIN` for the one overflow
    // case; the specification says both are traps, so they are checked here.
    asm.cmp_zero(b, wide);
    let nonzero = asm.label();
    asm.b_cond_label(NE, nonzero);
    trap(asm, TRAP_DIV_ZERO, ctx.trap);
    asm.place(nonzero);
    if signed {
        let min = if wide {
            i64::MIN as u64
        } else {
            i32::MIN as u32 as u64
        };
        asm.mov_imm(SCRATCH5, min, wide);
        asm.cmp_reg(SCRATCH3, SCRATCH5, wide);
        let not_min = asm.label();
        asm.b_cond_label(NE, not_min);
        asm.mov_imm(SCRATCH5, if wide { u64::MAX } else { 0xFFFF_FFFF }, wide);
        asm.cmp_reg(b, SCRATCH5, wide);
        let not_one = asm.label();
        asm.b_cond_label(NE, not_one);
        if quotient {
            trap(asm, TRAP_INT_OVERFLOW, ctx.trap);
        } else {
            // MIN % -1 is 0, and dividing by 1 says so without faulting.
            asm.mov_imm(b, 1, wide);
        }
        asm.place(not_one);
        asm.place(not_min);
    }
    if quotient {
        asm.divide(SCRATCH3, SCRATCH3, b, signed, wide);
    } else {
        asm.divide(SCRATCH5, SCRATCH3, b, signed, wide);
        asm.msub(SCRATCH3, SCRATCH5, b, SCRATCH3, wide);
    }
    ctx.write(asm, inst.dst[0], SCRATCH3);
}

/// True for `and`, `or` and `xor`, which the shift table also reaches.
/// Checks `index + offset + width <= memory size` and leaves the address in
/// `x11`; the base pointer is only added after the check passes.
fn address(asm: &mut Asm, ctx: &Ctx, index: Reg, offset: u32, width: u32) {
    let idx = ctx.read(asm, index, SCRATCH2);
    asm.mov_reg(SCRATCH2, idx, false);
    if offset != 0 {
        asm.add_imm_big(SCRATCH2, SCRATCH2, offset, false);
    }
    asm.add_imm_big(SCRATCH, SCRATCH2, width, false);
    asm.ldr(SCRATCH4, INSTANCE, 8, 8);
    asm.cmp_reg(SCRATCH, SCRATCH4, true);
    let ok = asm.label();
    asm.b_cond_label(LS, ok);
    trap(asm, TRAP_BOUNDS, ctx.trap);
    asm.place(ok);
    asm.ldr(SCRATCH3, INSTANCE, 0, 8);
    asm.add_reg(SCRATCH3, SCRATCH3, SCRATCH2, false, true);
}

fn encode_load(
    asm: &mut Asm,
    ctx: &Ctx,
    inst: &crate::Inst,
    op: LoadOp,
    mem: &MemArg,
) -> Result<(), Unsupported> {
    let (bytes, signed, wide) = match op {
        LoadOp::I32 => (4, false, false),
        LoadOp::I64 => (8, false, true),
        LoadOp::I32S8 => (1, true, false),
        LoadOp::I32U8 => (1, false, false),
        LoadOp::I32S16 => (2, true, false),
        LoadOp::I32U16 => (2, false, false),
        LoadOp::I64S8 => (1, true, true),
        LoadOp::I64U8 => (1, false, true),
        LoadOp::I64S16 => (2, true, true),
        LoadOp::I64U16 => (2, false, true),
        LoadOp::I64S32 => (4, true, true),
        LoadOp::I64U32 => (4, false, true),
        LoadOp::F32 => {
            address(asm, ctx, inst.src[0], mem.offset, 4);
            asm.ldr_s(FSCRATCH, SCRATCH3);
            ctx.write_float(asm, inst.dst[0], FSCRATCH);
            return Ok(());
        }
        LoadOp::F64 => {
            address(asm, ctx, inst.src[0], mem.offset, 8);
            asm.ldr_d(FSCRATCH, SCRATCH3, 0);
            ctx.write_float(asm, inst.dst[0], FSCRATCH);
            return Ok(());
        }
    };
    address(asm, ctx, inst.src[0], mem.offset, bytes);
    if signed {
        asm.ldr_signed(SCRATCH2, SCRATCH3, bytes, wide);
    } else {
        // A byte or halfword load into a W register zero-extends by itself.
        let loaded = if bytes == 8 { 8 } else { bytes };
        asm.ldr(SCRATCH2, SCRATCH3, 0, loaded);
    }
    ctx.write(asm, inst.dst[0], SCRATCH2);
    Ok(())
}

fn encode_store(
    asm: &mut Asm,
    ctx: &Ctx,
    inst: &crate::Inst,
    op: StoreOp,
    mem: &MemArg,
) -> Result<(), Unsupported> {
    let bytes = match op {
        StoreOp::I32 | StoreOp::I64_32 => 4,
        StoreOp::I64 => 8,
        StoreOp::I32_8 | StoreOp::I64_8 => 1,
        StoreOp::I32_16 | StoreOp::I64_16 => 2,
        StoreOp::F32 => {
            address(asm, ctx, inst.src[0], mem.offset, 4);
            ctx.read_float_into(asm, inst.src[1], FSCRATCH);
            asm.str_s(FSCRATCH, SCRATCH3);
            return Ok(());
        }
        StoreOp::F64 => {
            address(asm, ctx, inst.src[0], mem.offset, 8);
            ctx.read_float_into(asm, inst.src[1], FSCRATCH);
            asm.str_d(FSCRATCH, SCRATCH3, 0);
            return Ok(());
        }
    };
    address(asm, ctx, inst.src[0], mem.offset, bytes);
    let v = ctx.read(asm, inst.src[1], SCRATCH2);
    asm.str(v, SCRATCH3, 0, bytes);
    Ok(())
}

fn encode_memory_copy(asm: &mut Asm, ctx: &Ctx, inst: &crate::Inst) -> Result<(), Unsupported> {
    // x9 = destination index, x10 = source index, x13 = length.
    // Reading a value that lives in the frame computes its address in x9
    // (`Ctx::address_of`), so x9 must be loaded last: a destination put there
    // first would be overwritten by the read of a spilled source or length.
    let src = ctx.read(asm, inst.src[1], SCRATCH2);
    asm.mov_reg(SCRATCH2, src, false);
    let len = ctx.read(asm, inst.src[2], SCRATCH5);
    asm.mov_reg(SCRATCH5, len, false);
    let dst = ctx.read(asm, inst.src[0], SCRATCH);
    asm.mov_reg(SCRATCH, dst, false);
    for reg in [SCRATCH, SCRATCH2] {
        asm.add_reg(SCRATCH3, reg, SCRATCH5, false, true);
        asm.ldr(SCRATCH4, INSTANCE, 8, 8);
        asm.cmp_reg(SCRATCH3, SCRATCH4, true);
        let ok = asm.label();
        asm.b_cond_label(LS, ok);
        trap(asm, TRAP_BOUNDS, ctx.trap);
        asm.place(ok);
    }
    asm.ldr(SCRATCH3, INSTANCE, 0, 8);
    asm.add_reg(SCRATCH, SCRATCH, SCRATCH3, false, true);
    asm.add_reg(SCRATCH2, SCRATCH2, SCRATCH3, false, true);
    let forward = asm.label();
    let done = asm.label();
    // The destination starts inside the source: copy from the end, like
    // `memmove` (a copy forward would read bytes it has already overwritten).
    asm.cmp_reg(SCRATCH, SCRATCH2, true);
    asm.b_cond_label(LS, forward);
    asm.add_reg(SCRATCH3, SCRATCH2, SCRATCH5, false, true);
    asm.cmp_reg(SCRATCH, SCRATCH3, true);
    asm.b_cond_label(HS, forward);
    asm.add_reg(SCRATCH, SCRATCH, SCRATCH5, false, true);
    asm.add_reg(SCRATCH2, SCRATCH2, SCRATCH5, false, true);
    let back = asm.label();
    asm.place(back);
    asm.cbz_x(SCRATCH5, done);
    asm.add_imm(SCRATCH, SCRATCH, 1, true, true);
    asm.add_imm(SCRATCH2, SCRATCH2, 1, true, true);
    asm.emit(0x3940_0000 | ((SCRATCH2 as u32) << 5) | SCRATCH3 as u32); // ldrb w11, [x10]
    asm.emit(0x3900_0000 | ((SCRATCH as u32) << 5) | SCRATCH3 as u32); // strb w11, [x9]
    asm.add_imm(SCRATCH5, SCRATCH5, 1, true, true);
    asm.b_label(back);
    let top = asm.label();
    asm.place(forward);
    asm.place(top);
    asm.cbz_x(SCRATCH5, done);
    asm.emit(0x3940_0000 | ((SCRATCH2 as u32) << 5) | SCRATCH3 as u32); // ldrb w11, [x10]
    asm.emit(0x3900_0000 | ((SCRATCH as u32) << 5) | SCRATCH3 as u32); // strb w11, [x9]
    asm.add_imm(SCRATCH, SCRATCH, 1, false, true);
    asm.add_imm(SCRATCH2, SCRATCH2, 1, false, true);
    asm.add_imm(SCRATCH5, SCRATCH5, 1, true, true);
    asm.b_label(top);
    asm.place(done);
    Ok(())
}

fn encode_memory_fill(asm: &mut Asm, ctx: &Ctx, inst: &crate::Inst) -> Result<(), Unsupported> {
    // x9 = destination index, x10 = value, x13 = length; x9 is loaded last
    // (see `encode_memory_copy`).
    let val = ctx.read(asm, inst.src[1], SCRATCH2);
    asm.mov_reg(SCRATCH2, val, false);
    let len = ctx.read(asm, inst.src[2], SCRATCH5);
    asm.mov_reg(SCRATCH5, len, false);
    let dst = ctx.read(asm, inst.src[0], SCRATCH);
    asm.mov_reg(SCRATCH, dst, false);
    asm.add_reg(SCRATCH3, SCRATCH, SCRATCH5, false, true);
    asm.ldr(SCRATCH4, INSTANCE, 8, 8);
    asm.cmp_reg(SCRATCH3, SCRATCH4, true);
    let ok = asm.label();
    asm.b_cond_label(LS, ok);
    trap(asm, TRAP_BOUNDS, ctx.trap);
    asm.place(ok);
    asm.ldr(SCRATCH3, INSTANCE, 0, 8);
    asm.add_reg(SCRATCH, SCRATCH, SCRATCH3, false, true);
    let top = asm.label();
    let done = asm.label();
    asm.place(top);
    asm.cbz_x(SCRATCH5, done);
    asm.emit(0x3900_0000 | ((SCRATCH as u32) << 5) | SCRATCH2 as u32); // strb w10, [x9]
    asm.add_imm(SCRATCH, SCRATCH, 1, false, true);
    asm.add_imm(SCRATCH5, SCRATCH5, 1, true, true);
    asm.b_label(top);
    asm.place(done);
    Ok(())
}

fn encode_call(
    asm: &mut Asm,
    ctx: &Ctx,
    inst: &crate::Inst,
    index: u32,
    imports: u32,
) -> Result<(), Unsupported> {
    if index < imports {
        return encode_host_call(asm, ctx, inst, index);
    }
    if inst.src.len() > 6 || inst.dst.len() > 6 {
        return Err(Unsupported::new("a call with more than six values"));
    }
    let stack = place_args(asm, ctx, &inst.src);
    let at = asm.bl();
    asm.calls.push((at, index));
    if stack > 0 {
        asm.add_imm(SP, SP, 16 * stack as u32, false, true);
    }
    // A callee that trapped returns normally with the trap code set; leaving
    // here keeps the caller from reading results that were never produced.
    trap_check(asm, ctx.trap);
    for (i, dst) in inst.dst.iter().enumerate() {
        if ctx.is_float(*dst) {
            ctx.write_float(asm, *dst, FRESULT[i]);
        } else {
            ctx.write(asm, *dst, RESULT_REGS[i]);
        }
    }
    Ok(())
}

/// An imported function: the instance goes in `x0` and the arguments from
/// `x1`, so a host written in Rust or C can be called directly. The table of
/// host function addresses sits in instance word 6 (D51).
fn encode_host_call(
    asm: &mut Asm,
    ctx: &Ctx,
    inst: &crate::Inst,
    index: u32,
) -> Result<(), Unsupported> {
    if inst.src.len() > HOST_ARGS.len() || inst.dst.len() > 1 {
        return Err(Unsupported::new("a host call with more than five values"));
    }
    if inst.src.iter().any(|v| ctx.is_float(*v)) || inst.dst.iter().any(|v| ctx.is_float(*v)) {
        return Err(Unsupported::new("a host call with a float"));
    }
    // The arguments go through the stack, so filling an argument register
    // cannot destroy a value that another argument still has to read.
    for v in inst.src.iter().rev() {
        let r = ctx.read(asm, *v, SCRATCH2);
        asm.add_imm(SP, SP, 16, true, true);
        asm.str(r, SP, 0, 8);
    }
    for arg in HOST_ARGS.iter().take(inst.src.len()) {
        asm.ldr(*arg, SP, 0, 8);
        asm.add_imm(SP, SP, 16, false, true);
    }
    asm.mov_reg(0, INSTANCE, true);
    asm.ldr(SCRATCH5, INSTANCE, HOST_TABLE, 8);
    asm.ldr(SCRATCH5, SCRATCH5, 8 * index, 8);
    asm.blr(SCRATCH5);
    if let Some(dst) = inst.dst.first() {
        ctx.write(asm, *dst, 0);
    }
    Ok(())
}

/// The float instructions in both widths: `abs`, `neg`, `sqrt`, the arithmetic,
/// `min`/`max`, `copysign` and the six comparisons. The single-precision
/// opcodes are packed 6 or 14 below their double counterparts in the same
/// order, so one table serves both.
fn encode_float_num(
    asm: &mut Asm,
    ctx: &Ctx,
    inst: &crate::Inst,
    op: u8,
) -> Result<(), Unsupported> {
    let single = op < 0x61 || (0x8B..=0x98).contains(&op);
    let op = match op {
        0x5B..=0x60 => op + 6,
        0x8B..=0x98 => op + 14,
        other => other,
    };
    let dst = inst.dst[0];
    if op <= 0x66 {
        // `fcmp` sets V for an unordered pair, so `lt` and `le` compare the
        // operands the other way round: then GT and GE are false for NaN,
        // which is what the specification says.
        ctx.read_float_into(asm, inst.src[0], FSCRATCH);
        ctx.read_float_into(asm, inst.src[1], FSCRATCH2);
        let (lhs, rhs, cond) = match op {
            0x61 => (FSCRATCH, FSCRATCH2, EQ),
            0x62 => (FSCRATCH, FSCRATCH2, NE),
            0x63 => (FSCRATCH2, FSCRATCH, GT),
            0x64 => (FSCRATCH, FSCRATCH2, GT),
            0x65 => (FSCRATCH2, FSCRATCH, GE),
            _ => (FSCRATCH, FSCRATCH2, GE),
        };
        asm.fcmp(single, lhs, rhs);
        asm.cset(SCRATCH2, cond, false);
        ctx.write(asm, dst, SCRATCH2);
        return Ok(());
    }
    ctx.read_float_into(asm, inst.src[0], FSCRATCH);
    match op {
        0x99 => asm.fp1(single, 0x1E20_C000, FSCRATCH, FSCRATCH),
        0x9A => asm.fp1(single, 0x1E21_4000, FSCRATCH, FSCRATCH),
        // The rounding modes round to integral values without leaving the
        // float registers: FRINTP is towards +inf, FRINTM towards -inf,
        // FRINTZ towards zero and FRINTN to nearest with ties to even, which
        // is exactly what the specification asks for, NaN and infinities
        // included.
        0x9B => asm.fp1(single, 0x1E24_C000, FSCRATCH, FSCRATCH),
        0x9C => asm.fp1(single, 0x1E25_4000, FSCRATCH, FSCRATCH),
        0x9D => asm.fp1(single, 0x1E25_C000, FSCRATCH, FSCRATCH),
        0x9E => asm.fp1(single, 0x1E24_4000, FSCRATCH, FSCRATCH),
        0x9F => asm.fp1(single, 0x1E21_C000, FSCRATCH, FSCRATCH),
        _ => {
            ctx.read_float_into(asm, inst.src[1], FSCRATCH2);
            match op {
                0xA0 => asm.fp2(single, 0x1E20_2800, FSCRATCH, FSCRATCH, FSCRATCH2),
                0xA1 => asm.fp2(single, 0x1E20_3800, FSCRATCH, FSCRATCH, FSCRATCH2),
                0xA2 => asm.fp2(single, 0x1E20_0800, FSCRATCH, FSCRATCH, FSCRATCH2),
                0xA3 => asm.fp2(single, 0x1E20_1800, FSCRATCH, FSCRATCH, FSCRATCH2),
                0xA4 => asm.fp2(single, 0x1E20_5800, FSCRATCH, FSCRATCH, FSCRATCH2),
                0xA5 => asm.fp2(single, 0x1E20_4800, FSCRATCH, FSCRATCH, FSCRATCH2),
                // The sign comes from the second operand, so the bits are
                // taken apart: keep the magnitude of the first and the sign of
                // the second.
                0xA6 => {
                    if single {
                        asm.fmov_w_s(SCRATCH2, FSCRATCH);
                        asm.mov_imm(SCRATCH3, 0x7FFF_FFFF, false);
                        asm.logic_reg(0, SCRATCH2, SCRATCH2, SCRATCH3, false);
                        asm.fmov_w_s(SCRATCH4, FSCRATCH2);
                        asm.mov_imm(SCRATCH3, 0x8000_0000, false);
                        asm.logic_reg(0, SCRATCH4, SCRATCH4, SCRATCH3, false);
                        asm.logic_reg(1, SCRATCH2, SCRATCH2, SCRATCH4, false);
                        asm.fmov_s_w(FSCRATCH, SCRATCH2);
                    } else {
                        asm.fmov_x_d(SCRATCH2, FSCRATCH);
                        asm.mov_imm(SCRATCH3, 0x7FFF_FFFF_FFFF_FFFF, true);
                        asm.logic_reg(0, SCRATCH2, SCRATCH2, SCRATCH3, true);
                        asm.fmov_x_d(SCRATCH4, FSCRATCH2);
                        asm.mov_imm(SCRATCH3, i64::MIN as u64, true);
                        asm.logic_reg(0, SCRATCH4, SCRATCH4, SCRATCH3, true);
                        asm.logic_reg(1, SCRATCH2, SCRATCH2, SCRATCH4, true);
                        asm.fmov_d_x(FSCRATCH, SCRATCH2);
                    }
                }
                _ => return Err(Unsupported::new("this float operation")),
            }
        }
    }
    ctx.write_float(asm, dst, FSCRATCH);
    Ok(())
}

/// The conversions between integers and `f64`. `fcvt` saturates rather than
/// trapping, so NaN and out-of-range values are caught before it runs.
fn encode_convert(asm: &mut Asm, ctx: &Ctx, inst: &crate::Inst, op: u8) -> Result<(), Unsupported> {
    let dst = inst.dst[0];
    // A double built from its bits, for the range checks.
    let bound = |asm: &mut Asm, bits: u64| {
        asm.mov_imm(SCRATCH, bits, true);
        asm.fmov_d_x(FSCRATCH2, SCRATCH);
    };
    match op {
        0xA8..=0xAB | 0xAE..=0xB1 => {
            ctx.read_float_into(asm, inst.src[0], FSCRATCH);
            // A single widens into a double exactly, so one set of range
            // checks and one conversion serve both widths.
            if matches!(op, 0xA8 | 0xA9 | 0xAE | 0xAF) {
                asm.fcvt(false, FSCRATCH, FSCRATCH);
            }
            let op = match op {
                0xA8 => 0xAA,
                0xA9 => 0xAB,
                0xAE => 0xB0,
                0xAF => 0xB1,
                other => other,
            };
            // A trap is a store of its code followed by a jump to the exit, so
            // each check jumps over its own trap site when the value is fine.
            let refused = |asm: &mut Asm, cond: u8| {
                let fine = asm.label();
                asm.b_cond_label(cond, fine);
                trap(asm, TRAP_INT_OVERFLOW, ctx.trap);
                asm.place(fine);
            };
            asm.fcmp_d(FSCRATCH, FSCRATCH);
            refused(asm, 7); // VC: the pair is ordered
            match op {
                // i32.trunc_f64_s: (-2^31 - 1, 2^31). The lower limit is
                // exclusive, so the open interval below -2^31 still truncates
                // to -2^31.
                0xAA => {
                    bound(asm, 0xC1E0_0000_0020_0000);
                    asm.fcmp_d(FSCRATCH2, FSCRATCH);
                    refused(asm, 11); // LT: the limit is below the value
                    bound(asm, 0x41E0_0000_0000_0000);
                    asm.fcmp_d(FSCRATCH, FSCRATCH2);
                    refused(asm, 11); // LT: the value is below 2^31
                    asm.fcvtzs_w_d(SCRATCH2, FSCRATCH);
                }
                // i32.trunc_f64_u: (-1, 2^32)
                0xAB => {
                    bound(asm, 0xBFF0_0000_0000_0000);
                    asm.fcmp_d(FSCRATCH2, FSCRATCH);
                    refused(asm, 11); // -1 is below the value
                    bound(asm, 0x41F0_0000_0000_0000);
                    asm.fcmp_d(FSCRATCH, FSCRATCH2);
                    refused(asm, 11);
                    asm.fcvtzu_w_d(SCRATCH2, FSCRATCH);
                }
                // i64.trunc_f64_s: [-2^63, 2^63)
                0xB0 => {
                    bound(asm, 0xC3E0_0000_0000_0000);
                    asm.fcmp_d(FSCRATCH2, FSCRATCH);
                    refused(asm, LE);
                    bound(asm, 0x43E0_0000_0000_0000);
                    asm.fcmp_d(FSCRATCH, FSCRATCH2);
                    refused(asm, 11);
                    asm.fcvtzs_x_d(SCRATCH2, FSCRATCH);
                }
                // i64.trunc_f64_u: (-1, 2^64)
                _ => {
                    bound(asm, 0xBFF0_0000_0000_0000);
                    asm.fcmp_d(FSCRATCH2, FSCRATCH);
                    refused(asm, 11);
                    bound(asm, 0x43F0_0000_0000_0000);
                    asm.fcmp_d(FSCRATCH, FSCRATCH2);
                    refused(asm, 11);
                    asm.fcvtzu_x_d(SCRATCH2, FSCRATCH);
                }
            }
            ctx.write(asm, dst, SCRATCH2);
        }
        // The single-precision converts go straight to a single: through a
        // double the value would be rounded twice and land an ulp off above
        // 2^53.
        0xB2..=0xB5 => {
            let a = ctx.read(asm, inst.src[0], SCRATCH2);
            match op {
                0xB2 => asm.scvtf_s_w(FSCRATCH, a),
                0xB3 => asm.ucvtf_s_w(FSCRATCH, a),
                0xB4 => asm.scvtf_s_x(FSCRATCH, a),
                _ => asm.ucvtf_s_x(FSCRATCH, a),
            }
            ctx.write_float(asm, dst, FSCRATCH);
        }
        0xB7..=0xBA => {
            let a = ctx.read(asm, inst.src[0], SCRATCH2);
            match op {
                0xB7 => asm.scvtf_d_w(FSCRATCH, a),
                0xB8 => asm.ucvtf_d_w(FSCRATCH, a),
                0xB9 => asm.scvtf_d_x(FSCRATCH, a),
                _ => asm.ucvtf_d_x(FSCRATCH, a),
            }
            ctx.write_float(asm, dst, FSCRATCH);
        }
        // The two width conversions keep the value in the float registers.
        0xB6 => {
            ctx.read_float_into(asm, inst.src[0], FSCRATCH);
            asm.fcvt(true, FSCRATCH, FSCRATCH);
            ctx.write_float(asm, dst, FSCRATCH);
        }
        0xBB => {
            ctx.read_float_into(asm, inst.src[0], FSCRATCH);
            asm.fcvt(false, FSCRATCH, FSCRATCH);
            ctx.write_float(asm, dst, FSCRATCH);
        }
        // i64.reinterpret_f64 and f64.reinterpret_i64 are bit moves.
        0xBD => {
            ctx.read_float_into(asm, inst.src[0], FSCRATCH);
            asm.fmov_x_d(SCRATCH2, FSCRATCH);
            ctx.write(asm, dst, SCRATCH2);
        }
        0xBF => {
            let a = ctx.read(asm, inst.src[0], SCRATCH2);
            asm.fmov_d_x(FSCRATCH, a);
            ctx.write_float(asm, dst, FSCRATCH);
        }
        // The f32 reinterprets move the low half of the register.
        0xBC => {
            ctx.read_float_into(asm, inst.src[0], FSCRATCH);
            asm.fmov_w_s(SCRATCH2, FSCRATCH);
            ctx.write(asm, dst, SCRATCH2);
        }
        0xBE => {
            let a = ctx.read(asm, inst.src[0], SCRATCH2);
            asm.fmov_s_w(FSCRATCH, a);
            ctx.write_float(asm, dst, FSCRATCH);
        }
        // i32.wrap_i64 keeps the low half, and the i64 extends widen it.
        0xA7 => {
            let a = ctx.read(asm, inst.src[0], SCRATCH2);
            asm.mov_reg(SCRATCH2, a, false);
            ctx.write(asm, dst, SCRATCH2);
        }
        0xAC..=0xAD => {
            let a = ctx.read(asm, inst.src[0], SCRATCH2);
            if op == 0xAC {
                asm.sxtw(SCRATCH2, a);
            } else {
                // A 32-bit move already clears the top half.
                asm.mov_reg(SCRATCH2, a, false);
            }
            ctx.write(asm, dst, SCRATCH2);
        }
        // The sign extensions read a byte or a half word and fill the rest.
        0xC0..=0xC3 => {
            let a = ctx.read(asm, inst.src[0], SCRATCH2);
            let wide = op >= 0xC2;
            if op.is_multiple_of(2) {
                asm.sxtb(SCRATCH2, a, wide);
            } else {
                asm.sxth(SCRATCH2, a, wide);
            }
            ctx.write(asm, dst, SCRATCH2);
        }
        _ => return Err(Unsupported::new("this conversion")),
    }
    Ok(())
}

/// A saturating truncation. `fcvtzs` and `fcvtzu` answer zero for a NaN and
/// clamp at the ends of the destination, which is the whole specification.
fn trunc_sat(asm: &mut Asm, ctx: &Ctx, inst: &crate::Inst, n: u32) {
    // 0 and 1 are the signed and unsigned i32 forms, 2 and 3 the i64 ones.
    let kind = (n / 4) * 2 + n % 2;
    // The first two opcodes of each group read a single, the last two a double.
    let single = n % 4 < 2;
    ctx.read_float_into(asm, inst.src[0], FSCRATCH);
    if single {
        asm.fcvt(false, FSCRATCH, FSCRATCH);
    }
    match kind {
        0 => asm.fcvtzs_w_d(SCRATCH2, FSCRATCH),
        1 => asm.fcvtzu_w_d(SCRATCH2, FSCRATCH),
        2 => asm.fcvtzs_x_d(SCRATCH2, FSCRATCH),
        _ => asm.fcvtzu_x_d(SCRATCH2, FSCRATCH),
    }
    ctx.write(asm, inst.dst[0], SCRATCH2);
}

/// Moves arguments into the registers the convention passes them in and puts
/// the seventh and later of each class on the stack, in 16-byte slots above the
/// frame. Returns how many slots the caller releases after the call (D61).
fn place_args(asm: &mut Asm, ctx: &Ctx, args: &[Reg]) -> usize {
    let mut stack = 0;
    let (mut ints, mut floats) = (0usize, 0usize);
    for v in args {
        if ctx.is_float(*v) {
            if floats < ARG_FREGS.len() {
                floats += 1;
            } else {
                stack += 1;
            }
        } else if ints < ARG_REGS.len() {
            ints += 1;
        } else {
            stack += 1;
        }
    }
    if stack > 0 {
        asm.add_imm(SP, SP, 16 * stack as u32, true, true);
    }
    let (mut ints, mut floats, mut slot) = (0usize, 0usize, 0usize);
    for v in args {
        if ctx.is_float(*v) {
            if floats < ARG_FREGS.len() {
                ctx.read_float_into(asm, *v, ARG_FREGS[floats]);
                floats += 1;
            } else {
                ctx.read_float_into(asm, *v, FSCRATCH);
                asm.fmov_x_d(SCRATCH2, FSCRATCH);
                asm.str(SCRATCH2, SP, 16 * slot as u32, 8);
                slot += 1;
            }
        } else {
            let r = ctx.read(asm, *v, SCRATCH2);
            if ints < ARG_REGS.len() {
                if r != ARG_REGS[ints] {
                    asm.mov_reg(ARG_REGS[ints], r, true);
                }
                ints += 1;
            } else {
                asm.str(r, SP, 16 * slot as u32, 8);
                slot += 1;
            }
        }
    }
    stack
}

fn trap(asm: &mut Asm, code: u8, target: u32) {
    asm.mov_imm(SCRATCH, code as u64, false);
    asm.str(SCRATCH, INSTANCE, TRAP_SLOT, 4);
    asm.b_label(target);
}

/// Continues in place unless a trap code is pending, then leaves the function.
fn trap_check(asm: &mut Asm, target: u32) {
    asm.ldr(SCRATCH4, INSTANCE, TRAP_SLOT, 4);
    asm.cbnz_x(SCRATCH4, target);
}

fn encode_call_indirect(
    asm: &mut Asm,
    ctx: &Ctx,
    inst: &crate::Inst,
    ty: u32,
    table: u32,
) -> Result<(), Unsupported> {
    if table != 0 {
        return Err(Unsupported::new("a call_indirect of a table other than 0"));
    }
    if inst.src.is_empty() {
        return Err(Unsupported::new("a call_indirect without an index"));
    }
    if inst.src.len() > 7 || inst.dst.len() > 6 {
        return Err(Unsupported::new(
            "an indirect call with more than six values",
        ));
    }
    let (args, index) = inst.src.split_at(inst.src.len() - 1);
    let stack = place_args(asm, ctx, args);
    let i = ctx.read(asm, index[0], SCRATCH);
    asm.mov_reg(SCRATCH, i, false);
    // The index picks a 16-byte entry; both the index and the signature are
    // checked before the call.
    asm.ldr(SCRATCH2, INSTANCE, TABLE_LEN, 8);
    asm.cmp_reg(SCRATCH, SCRATCH2, true);
    let inside = asm.label();
    asm.b_cond_label(LO, inside);
    trap(asm, TRAP_INDIRECT, ctx.trap);
    asm.place(inside);
    asm.lsl_imm(SCRATCH, SCRATCH, 4);
    asm.ldr(SCRATCH3, INSTANCE, TABLE, 8);
    asm.add_reg(SCRATCH3, SCRATCH3, SCRATCH, false, true);
    asm.ldr(SCRATCH4, SCRATCH3, 0, 8);
    asm.mov_imm(SCRATCH5, ty as u64, false);
    asm.cmp_reg(SCRATCH4, SCRATCH5, true);
    let right = asm.label();
    asm.b_cond_label(EQ, right);
    trap(asm, TRAP_INDIRECT_TYPE, ctx.trap);
    asm.place(right);
    asm.ldr(SCRATCH5, SCRATCH3, 8, 8);
    asm.blr(SCRATCH5);
    trap_check(asm, ctx.trap);
    if stack > 0 {
        asm.add_imm(SP, SP, 16 * stack as u32, false, true);
    }
    for (i, dst) in inst.dst.iter().enumerate() {
        ctx.write(asm, *dst, RESULT_REGS[i]);
    }
    Ok(())
}

fn epilogue(asm: &mut Asm, ctx: &Ctx) {
    if !ctx.framed {
        asm.ret();
        return;
    }
    // A trap can fire while an indirect call still has its arguments on the
    // stack, so the frame base is restored before the saved registers are read
    // back; otherwise they are loaded from the wrong place and `ret` jumps into
    // nothing.
    if ctx.total > 0 {
        asm.add_imm(SP, FP, ctx.total as u32, true, true); // sub sp, x29, #total
    }
    let mut i = 0;
    while i < ctx.saved.len() {
        let s = ctx.saved[i];
        if !s.float
            && let Some(next) = ctx.saved.get(i + 1).filter(|n| !n.float)
        {
            asm.ldp(s.reg, next.reg, SP, (8 * i) as u32);
            i += 2;
            continue;
        }
        if s.float {
            asm.ldr_d(s.reg, SP, (8 * i) as u32);
        } else {
            asm.ldr(s.reg, SP, (8 * i) as u32, 8);
        }
        i += 1;
    }
    asm.emit(0x9100_03BF); // mov sp, x29
    asm.emit(0xA8C1_7BFD); // ldp x29, x30, [sp], #16
    asm.ret();
}

fn encode_term(
    asm: &mut Asm,
    ctx: &Ctx,
    fun: &Function,
    term: &Terminator,
    labels: &[u32],
    next: Option<u32>,
    fused: Option<u8>,
) -> Result<(), Unsupported> {
    // A jump to the block that is emitted next is just falling through.
    let jump = |asm: &mut Asm, target: u32| {
        if next != Some(target) {
            asm.b_label(labels[target as usize]);
        }
    };
    match term {
        Terminator::Fall(target) => jump(asm, *target),
        Terminator::Br { target, args } => {
            pass_args(asm, ctx, fun, args, *target)?;
            jump(asm, *target);
        }
        Terminator::BrIf {
            cond,
            target,
            args,
            other,
        } => {
            // The condition under which control goes to `target`: the fused
            // comparison itself, or "the register is not zero".
            let take = match fused {
                Some(cc) => cc,
                None => {
                    let c = ctx.read(asm, *cond, SCRATCH2);
                    asm.cmp_zero(c, false);
                    NE
                }
            };
            if args.is_empty() && next == Some(*other) {
                // `other` follows: branch to `target` when taken, else fall.
                asm.b_cond_label(take, labels[*target as usize]);
            } else {
                // Leave for `other` when not taken (the inverse condition:
                // flipping the low bit swaps eq/ne, hi/ls, lt/ge, ...).
                asm.b_cond_label(take ^ 1, labels[*other as usize]);
                pass_args(asm, ctx, fun, args, *target)?;
                jump(asm, *target);
            }
        }
        Terminator::BrTable {
            index,
            targets,
            default,
            args,
        } => {
            let x = ctx.read(asm, *index, SCRATCH2);
            asm.mov_reg(SCRATCH2, x, false);
            let mut arms: Vec<u32> = Vec::new();
            for i in 0..targets.len() {
                arms.push(asm.label());
                asm.mov_imm(SCRATCH3, i as u64, false);
                asm.cmp_reg(SCRATCH2, SCRATCH3, false);
                asm.b_cond_label(EQ, arms[i]);
            }
            let fallback = asm.label();
            asm.b_label(fallback);
            for (i, target) in targets.iter().enumerate() {
                asm.place(arms[i]);
                pass_args(asm, ctx, fun, args, *target)?;
                asm.b_label(labels[*target as usize]);
            }
            asm.place(fallback);
            pass_args(asm, ctx, fun, args, *default)?;
            asm.b_label(labels[*default as usize]);
        }
        Terminator::Return(args) => {
            if args.len() > RESULT_REGS.len() {
                return Err(Unsupported::new("more than six results"));
            }
            // One result goes straight to its home: the stack round-trip below
            // is a parallel-move shuffle that a single value never needs.
            if args.len() == 1 {
                let v = args[0];
                if ctx.is_float(v) {
                    ctx.read_float_into(asm, v, FRESULT[0]);
                } else {
                    let reg = ctx.read(asm, v, SCRATCH2);
                    // A result that is already in `x0` needs no move. For an
                    // `i32` the move would only clear the upper half, which no
                    // consumer relies on (D81), but it sits on the dependency
                    // chain of every caller that uses the result.
                    if reg != RESULT_REGS[0] {
                        asm.mov_reg(RESULT_REGS[0], reg, ctx.wide(v));
                    }
                }
                epilogue(asm, ctx);
                return Ok(());
            }
            for v in args {
                if ctx.is_float(*v) {
                    ctx.read_float_into(asm, *v, FSCRATCH);
                    asm.fmov_x_d(SCRATCH2, FSCRATCH);
                } else {
                    let reg = ctx.read(asm, *v, SCRATCH2);
                    if reg != SCRATCH2 {
                        asm.mov_reg(SCRATCH2, reg, true);
                    }
                }
                asm.add_imm(SP, SP, 16, true, true);
                asm.str(SCRATCH2, SP, 0, 8);
            }
            // The values were pushed first to last, so the last one sits at
            // the lowest address: read them back in reverse to give the first
            // result to `x0`.
            for (i, v) in args.iter().enumerate().rev() {
                asm.ldr(SCRATCH2, SP, 0, 8);
                asm.add_imm(SP, SP, 16, false, true);
                if ctx.is_float(*v) {
                    asm.fmov_d_x(FRESULT[i], SCRATCH2);
                } else {
                    asm.mov_reg(RESULT_REGS[i], SCRATCH2, true);
                }
            }
            epilogue(asm, ctx);
        }
        Terminator::Unreachable => trap(asm, TRAP_UNREACHABLE, ctx.trap),
    }
    Ok(())
}

/// Copies `(destination, source, wide)` register moves as if they all happened
/// at once. A move whose destination no other pending move still reads goes
/// first; when only cycles are left, one destination is saved in `SCRATCH2`
/// and the moves that read it read the copy instead.
fn parallel_move(asm: &mut Asm, mut moves: Vec<(u8, u8, bool)>) {
    moves.retain(|(d, s, _)| d != s);
    while !moves.is_empty() {
        let ready = (0..moves.len()).find(|&i| {
            let d = moves[i].0;
            moves.iter().all(|(_, s, _)| *s != d)
        });
        match ready {
            Some(i) => {
                let (d, s, wide) = moves.remove(i);
                asm.mov_reg(d, s, wide);
            }
            None => {
                let d = moves[0].0;
                asm.mov_reg(SCRATCH2, d, true);
                for m in moves.iter_mut() {
                    if m.1 == d {
                        m.1 = SCRATCH2;
                    }
                }
            }
        }
    }
}

fn pass_args(
    asm: &mut Asm,
    ctx: &Ctx,
    fun: &Function,
    args: &[Reg],
    target: u32,
) -> Result<(), Unsupported> {
    let params = &fun.blocks[target as usize].params;
    debug_assert_eq!(params.len(), args.len());
    if args.len() == 1 {
        let (v, p) = (args[0], params[0]);
        if ctx.is_float(v) {
            ctx.read_float_into(asm, v, FSCRATCH);
            ctx.write_float(asm, p, FSCRATCH);
        } else {
            let reg = ctx.read(asm, v, SCRATCH2);
            ctx.write(asm, p, reg);
        }
        return Ok(());
    }
    // Several values that all sit in integer registers move as a parallel
    // copy: no stack, and a cycle costs one scratch register.
    let homes: Option<Vec<(u8, u8, bool)>> = args
        .iter()
        .zip(params)
        .map(|(v, p)| match (ctx.loc(*v), ctx.loc(*p)) {
            (Loc::Reg(src), Loc::Reg(dst)) => Some((dst, src, ctx.wide(*p))),
            _ => None,
        })
        .collect();
    if let Some(moves) = homes {
        parallel_move(asm, moves);
        return Ok(());
    }
    for v in args {
        let reg = if ctx.is_float(*v) {
            ctx.read_float_into(asm, *v, FSCRATCH);
            asm.fmov_x_d(SCRATCH2, FSCRATCH);
            SCRATCH2
        } else {
            ctx.read(asm, *v, SCRATCH2)
        };
        asm.add_imm(SP, SP, 16, true, true);
        asm.str(reg, SP, 0, 8);
    }
    for i in (0..args.len()).rev() {
        asm.ldr(SCRATCH2, SP, 0, 8);
        asm.add_imm(SP, SP, 16, false, true);
        if ctx.is_float(params[i]) {
            asm.fmov_d_x(FSCRATCH, SCRATCH2);
            ctx.write_float(asm, params[i], FSCRATCH);
        } else {
            ctx.write(asm, params[i], SCRATCH2);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs the `mov` words `parallel_move` emitted on a register file.
    fn run(words: &[u32], regs: &mut [u64; 32]) {
        for w in words {
            // `orr xd, xzr, xm` (wide) or `orr wd, wzr, wm`.
            let wide = w & 0x8000_0000 != 0;
            assert_eq!(
                w & 0x7FE0_FFE0,
                0x2A00_03E0,
                "only movs are expected: {w:08x}"
            );
            let (rd, rm) = ((w & 31) as usize, ((w >> 16) & 31) as usize);
            regs[rd] = if wide {
                regs[rm]
            } else {
                regs[rm] & 0xFFFF_FFFF
            };
        }
    }

    #[test]
    fn a_parallel_move_behaves_as_if_all_moves_happen_at_once() {
        // Every mapping from four destinations to sources among five registers,
        // which includes swaps, rotations, fan-out and no-ops.
        let regs = [19u8, 20, 21, 22];
        let pool = [19u8, 20, 21, 22, 6];
        let mut cases = 0;
        for code in 0..pool.len().pow(regs.len() as u32) {
            let mut c = code;
            let moves: Vec<(u8, u8, bool)> = regs
                .iter()
                .map(|d| {
                    let s = pool[c % pool.len()];
                    c /= pool.len();
                    (*d, s, true)
                })
                .collect();
            let mut file = [0u64; 32];
            for (i, r) in file.iter_mut().enumerate() {
                *r = 0x1000 + i as u64;
            }
            let before = file;
            let mut asm = Asm::new();
            parallel_move(&mut asm, moves.clone());
            run(&asm.words, &mut file);
            for (d, s, _) in &moves {
                assert_eq!(file[*d as usize], before[*s as usize], "{moves:?}");
            }
            cases += 1;
        }
        assert_eq!(cases, 625);
    }
}
