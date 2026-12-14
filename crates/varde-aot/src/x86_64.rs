// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! x86-64 code generation (V7, D43–D44).
//!
//! One text section holds every function; calls are relative and patched once
//! all functions have an offset. The calling convention is ours (D43):
//!
//! - Arguments are pushed right to left, so argument `i` sits at `[rbp+16+8i]`
//!   inside the callee. Results come back in `rax`, `rdx`, `rcx`, `rsi`, `rdi`
//!   and `r8`; up to six of each, more is refused.
//! - Every allocatable register is callee-saved: the prologue pushes the ones
//!   the function uses and the epilogue pops them, so a call in the middle of
//!   a function cannot destroy a live value.
//! - `r15` points at the instance: `[r15]` is the memory base and the globals
//!   start at `[r15+8]`, eight bytes each. `rax`, `rcx`, `rdx` and `r11` are
//!   scratch, and `rbp` holds the frame pointer. Spill slots live below the
//!   saved registers at `[rbp-8*(saved+k+1)]`.
//!
//! A trap writes a code to instance word 3 and jumps to the function's trap
//! stub, which restores the frame and returns. Every call site checks the code,
//! so a trap unwinds like a return and the host reads the code once the
//! outermost call is back.
//!
//! Float values live in the frame and are moved through two scratch SSE
//! registers, so no SSE register has to be saved around a call (D50). An
//! imported function is called through the host table in instance word 6
//! (D51). Only the host-call argument limits in `docs/STUBS.md` are still
//! open: every opcode the specification corpus uses is encoded.

use alloc::vec;
use alloc::vec::Vec;

use crate::regalloc::{self, Allocation};
use crate::{
    Const, Function, Op, Program, Reg, TRAP_BOUNDS, TRAP_DIV_ZERO, TRAP_INDIRECT,
    TRAP_INDIRECT_TYPE, TRAP_INT_OVERFLOW, TRAP_STACK, TRAP_UNREACHABLE, Terminator, Unsupported,
};
use varde_wasm::ValType;
use varde_wasm::instr::{LoadOp, MemArg, StoreOp};

pub const RAX: u8 = 0;
pub const RCX: u8 = 1;
pub const RDX: u8 = 2;
pub const RSI: u8 = 6;
pub const RDI: u8 = 7;
pub const R8: u8 = 8;
pub const R9: u8 = 9;
pub const R10: u8 = 10;
pub const RSP: u8 = 4;
pub const RBP: u8 = 5;
pub const R11: u8 = 11;
pub const R15: u8 = 15;

/// Callee-saved allocatable integer registers: `rbx`, `r10`, `r12`, `r13`,
/// `r14`. A callee that uses one saves and restores it.
pub const CALLEE_SAVED: usize = 5;

/// Volatile allocatable integer registers: `rsi`, `rdi`, `r8`, `r9`. They carry
/// the first arguments, so any call destroys them; the allocator gives them
/// only to values no call can destroy (D66, same mechanism as ARM64's D80).
pub const VOLATILE: usize = 4;

/// The callee-saved homes that System V AMD64 nevertheless lets an ordinary
/// `extern "C"` function overwrite. The allocator keeps a value in `r10` across
/// a call, because every Varde callee restores it; a host function or a hook
/// does not, so the code saves it around every call that leaves the generated
/// code (D83). The four volatile registers need no such care: no value lives in
/// them across a call. A unit test checks this list against `INT_MAP`.
pub const SYSV_CLOBBERED_CALLEE_SAVED: [u8; 1] = [R10];

/// Allocatable float registers, all volatile: `xmm6`..`xmm13`. No value that
/// lives across a call may use one (D66's rule for the volatile integer
/// registers, now for floats too). The argument and result registers
/// `xmm0`..`xmm5` and the scratch pair `xmm14`/`xmm15` stay out of the pool.
pub const FLOAT_VOLATILE: usize = 8;
pub const FLOAT_MAP: [u8; FLOAT_VOLATILE] = [6, 7, 8, 9, 10, 11, 12, 13];

/// Allocatable integer registers, in `PhysReg` order: the callee-saved ones
/// first, then the volatile ones. The rest of the file is scratch or fixed:
/// instance pointer, frame pointer and stack pointer.
pub const INT_MAP: [u8; CALLEE_SAVED + VOLATILE] = [3, 10, 12, 13, 14, 6, 7, 8, 9];

/// Where a call returns its results, in order.
const RESULT_REGS: [u8; 6] = [RAX, RDX, RCX, 6, 7, 8];

/// Where a Varde function takes its integer arguments internally (D66): the
/// SysV order, so the host-call registers and the internal ones line up. The
/// seventh and later integer arguments, and the seventh and later floats, go on
/// the stack in parameter order, eight bytes each, at `[rsp+8+8k]` on entry.
const INT_ARGS: [u8; 6] = [RDI, RSI, RDX, RCX, R8, R9];

/// Floats are passed in `xmm0`..`xmm5`.
const FLOAT_ARGS: usize = 6;

/// The scratch SSE registers: the first and second operand of an instruction.
const XMM_A: u8 = 14;
const XMM_B: u8 = 15;

/// Where a call returns its float results, in order.
const FLOAT_RESULT_REGS: [u8; 6] = [0, 1, 2, 3, 4, 5];

/// Where a host function takes its arguments. The first register carries the
/// instance, so the module's own values start at `rsi` (D51).
const HOST_ARGS: [u8; 5] = [RSI, RDX, RCX, R8, R9];

/// Byte offset of the first global in the instance. The words before it are
/// shared with the runtime and with ARM64: 0 the memory base, 1 the memory
/// size in bytes, 2 the lowest stack address the code may use (0 disables the
/// check), 3 the trap code, 4 the address of the indirect-call table, 5 its
/// length, 6 the host-call table and 7 the grow hook. An indirect table entry
/// is 16 bytes: a type index and a code address. A host table entry is the
/// address of one host function.
const GLOBALS: i32 = 64;
const LIMIT: i32 = 16;
const TRAP_SLOT: i32 = 24;
const TABLE: i32 = 32;
const TABLE_LEN: i32 = 40;
const HOST_TABLE: i32 = 48;
const GROW: i32 = 56;

/// The whole program's machine code.
#[derive(Debug, Clone, Default)]
pub struct Code {
    pub text: Vec<u8>,
    /// External entry offset of each defined function, indexed by module
    /// function index. This is what a host calls and what an indirect-call
    /// table holds: the stack-based convention (D66), reached through the
    /// function's entry thunk.
    pub entries: Vec<Option<u32>>,
    /// Internal entry offset of each defined function, the one direct calls
    /// between Varde functions use. It skips the thunk.
    pub internal: Vec<Option<u32>>,
}

/// A one-pass assembler with labels, label fixups and call fixups.
#[derive(Default)]
pub struct Asm {
    pub text: Vec<u8>,
    labels: Vec<Option<usize>>,
    fixups: Vec<(usize, u32)>,
    calls: Vec<(usize, u32)>,
}

impl Asm {
    pub fn new() -> Self {
        Self::default()
    }

    fn emit(&mut self, b: u8) {
        self.text.push(b);
    }

    fn emit_u32(&mut self, v: u32) {
        self.text.extend_from_slice(&v.to_le_bytes());
    }

    fn emit_i64(&mut self, v: i64) {
        self.text.extend_from_slice(&v.to_le_bytes());
    }

    fn rex(&mut self, w: bool, r: u8, b: u8) {
        let v = 0x40 | ((w as u8) << 3) | (((r >> 3) & 1) << 2) | ((b >> 3) & 1);
        if v != 0x40 {
            self.emit(v);
        }
    }

    fn modrm_rr(&mut self, reg: u8, rm: u8) {
        self.emit(0xC0 | ((reg & 7) << 3) | (rm & 7));
    }

    fn modrm_mem(&mut self, reg: u8, base: u8, disp: i32) {
        self.emit(0x80 | ((reg & 7) << 3) | (base & 7));
        if base & 7 == 4 {
            self.emit(0x24);
        }
        self.emit_u32(disp as u32);
    }

    pub fn mov_rr(&mut self, dst: u8, src: u8, w: bool) {
        self.rex(w, src, dst);
        self.emit(0x89);
        self.modrm_rr(src, dst);
    }

    /// `bsr` and `bsf`: the index of the highest or lowest set bit. The
    /// destination is undefined when the source is zero, which the caller
    /// checks through ZF.
    fn bit_scan(&mut self, dst: u8, src: u8, highest: bool, w: bool) {
        self.rex(w, dst, src);
        self.emit(0x0F);
        self.emit(if highest { 0xBD } else { 0xBC });
        self.modrm_rr(dst, src);
    }

    fn popcnt(&mut self, dst: u8, src: u8, w: bool) {
        self.emit(0xF3);
        self.rex(w, dst, src);
        self.emit(0x0F);
        self.emit(0xB8);
        self.modrm_rr(dst, src);
    }

    pub fn mov_imm(&mut self, dst: u8, imm: i64, w: bool) {
        self.rex(w, 0, dst);
        self.emit(0xB8 + (dst & 7));
        if w {
            self.emit_i64(imm);
        } else {
            self.emit_u32(imm as i32 as u32);
        }
    }

    fn alu(&mut self, opcode: u8, dst: u8, src: u8, w: bool) {
        self.rex(w, src, dst);
        self.emit(opcode);
        self.modrm_rr(src, dst);
    }

    fn alu_imm8(&mut self, ext: u8, dst: u8, imm: i8, w: bool) {
        self.rex(w, 0, dst);
        self.emit(0x83);
        self.modrm_rr(ext, dst);
        self.emit(imm as u8);
    }

    pub fn load_mem(&mut self, dst: u8, base: u8, disp: i32, w: bool) {
        self.rex(w, dst, base);
        self.emit(0x8B);
        self.modrm_mem(dst, base, disp);
    }

    pub fn store_mem(&mut self, src: u8, base: u8, disp: i32, w: bool) {
        self.rex(w, src, base);
        self.emit(0x89);
        self.modrm_mem(src, base, disp);
    }

    /// `op dst, imm`: `ext` is the /digit (add 0, or 1, and 4, sub 5, xor 6,
    /// cmp 7); the short form is used when the immediate fits a byte.
    fn alu_imm(&mut self, ext: u8, dst: u8, imm: i32, w: bool) {
        if (-128..=127).contains(&imm) {
            self.alu_imm8(ext, dst, imm as i8, w);
        } else {
            self.alu_imm32(ext, dst, imm, w);
        }
    }

    /// `imul dst, src, imm32`.
    fn imul_imm(&mut self, dst: u8, src: u8, imm: i32, w: bool) {
        self.rex(w, dst, src);
        self.emit(0x69);
        self.modrm_rr(dst, src);
        self.emit_u32(imm as u32);
    }

    /// `lea dst, [base + disp]`.
    fn lea(&mut self, dst: u8, base: u8, disp: i32) {
        self.rex(true, dst, base);
        self.emit(0x8D);
        self.modrm_mem(dst, base, disp);
    }

    fn imul(&mut self, dst: u8, src: u8, w: bool) {
        self.rex(w, dst, src);
        self.emit(0x0F);
        self.emit(0xAF);
        self.modrm_rr(dst, src);
    }

    /// `imul r/m` with one operand: `rdx:rax = rax * src` (signed).
    fn imul_wide(&mut self, src: u8, w: bool) {
        self.rex(w, 0, src);
        self.emit(0xF7);
        self.modrm_rr(5, src);
    }

    fn shift_cl(&mut self, ext: u8, dst: u8, w: bool) {
        self.rex(w, 0, dst);
        self.emit(0xD3);
        self.modrm_rr(ext, dst);
    }

    fn div(&mut self, r: u8, signed: bool, w: bool) {
        self.rex(w, 0, r);
        self.emit(0xF7);
        self.modrm_rr(if signed { 7 } else { 6 }, r);
    }

    fn cdq(&mut self, w: bool) {
        self.rex(w, 0, 0);
        self.emit(0x99);
    }

    fn alu_imm32(&mut self, ext: u8, dst: u8, imm: i32, w: bool) {
        self.rex(w, 0, dst);
        self.emit(0x81);
        self.modrm_rr(ext, dst);
        self.emit_u32(imm as u32);
    }

    fn cmp_reg_mem(&mut self, reg: u8, base: u8, disp: i32, w: bool) {
        self.rex(w, reg, base);
        self.emit(0x3B);
        self.modrm_mem(reg, base, disp);
    }

    /// `add reg, [base+disp]`.
    fn add_reg_mem(&mut self, reg: u8, base: u8, disp: i32, w: bool) {
        self.rex(w, reg, base);
        self.emit(0x03);
        self.modrm_mem(reg, base, disp);
    }

    /// `cmp dword [base+disp], imm8`.
    fn cmp_mem_imm8(&mut self, base: u8, disp: i32, imm: i8, w: bool) {
        self.rex(w, 0, base);
        self.emit(0x83);
        self.modrm_mem(7, base, disp);
        self.emit(imm as u8);
    }

    fn test_rr(&mut self, a: u8, b: u8, w: bool) {
        self.rex(w, b, a);
        self.emit(0x85);
        self.modrm_rr(b, a);
    }

    fn dec(&mut self, r: u8, w: bool) {
        self.rex(w, 0, r);
        self.emit(0xFF);
        self.modrm_rr(1, r);
    }

    fn shift_imm(&mut self, ext: u8, dst: u8, imm: u8, w: bool) {
        self.rex(w, 0, dst);
        self.emit(0xC1);
        self.modrm_rr(ext, dst);
        self.emit(imm);
    }

    fn mov8_mem_reg(&mut self, src: u8, base: u8, disp: i32) {
        self.rex(false, src, base);
        self.emit(0x88);
        self.modrm_mem(src, base, disp);
    }

    fn store16_mem_reg(&mut self, src: u8, base: u8, disp: i32) {
        self.emit(0x66);
        self.rex(false, src, base);
        self.emit(0x89);
        self.modrm_mem(src, base, disp);
    }

    fn movsx_mem(&mut self, dst: u8, base: u8, disp: i32, bytes: u8, w: bool) {
        self.rex(w, dst, base);
        self.emit(0x0F);
        self.emit(if bytes == 1 { 0xBE } else { 0xBF });
        self.modrm_mem(dst, base, disp);
    }

    fn movzx_mem(&mut self, dst: u8, base: u8, disp: i32, bytes: u8, w: bool) {
        self.rex(w, dst, base);
        self.emit(0x0F);
        self.emit(if bytes == 1 { 0xB6 } else { 0xB7 });
        self.modrm_mem(dst, base, disp);
    }

    fn movsxd_mem(&mut self, dst: u8, base: u8, disp: i32) {
        self.rex(true, dst, base);
        self.emit(0x63);
        self.modrm_mem(dst, base, disp);
    }

    fn movsx_rr(&mut self, dst: u8, src: u8, bytes: u8, w: bool) {
        self.rex(w, dst, src);
        self.emit(0x0F);
        self.emit(if bytes == 1 { 0xBE } else { 0xBF });
        self.modrm_rr(dst, src);
    }

    fn movsxd_rr(&mut self, dst: u8, src: u8) {
        self.rex(true, dst, src);
        self.emit(0x63);
        self.modrm_rr(dst, src);
    }

    /// `cvtss2sd`: widen a single to a double.
    fn cvtss2sd(&mut self, dst: u8, src: u8) {
        self.emit(0xF3);
        self.rex(false, dst, src);
        self.emit(0x0F);
        self.emit(0x5A);
        self.modrm_rr(dst, src);
    }

    /// `cvtsd2ss`: narrow a double to a single.
    fn cvtsd2ss(&mut self, dst: u8, src: u8) {
        self.emit(0xF2);
        self.rex(false, dst, src);
        self.emit(0x0F);
        self.emit(0x5A);
        self.modrm_rr(dst, src);
    }

    /// `roundss`/`roundsd`: round to an integral float with the given imm8
    /// mode (0 nearest with ties to even, 1 down, 2 up, 3 towards zero).
    fn round(&mut self, single: bool, dst: u8, src: u8, mode: u8) {
        self.emit(if single { 0xF3 } else { 0x66 });
        self.rex(false, dst, src);
        self.emit(0x0F);
        self.emit(0x3A);
        self.emit(if single { 0x0A } else { 0x0B });
        self.modrm_rr(dst, src);
        self.emit(mode);
    }

    fn setcc(&mut self, cc: u8) {
        self.emit(0x0F);
        self.emit(0x90 + cc);
        self.emit(0xC0);
    }

    fn movzx_al(&mut self, dst: u8) {
        self.rex(false, dst, 0);
        self.emit(0x0F);
        self.emit(0xB6);
        self.modrm_rr(dst, RAX);
    }

    fn cmovne(&mut self, dst: u8, src: u8, w: bool) {
        self.rex(w, dst, src);
        self.emit(0x0F);
        self.emit(0x45);
        self.modrm_rr(dst, src);
    }

    fn movsxd(&mut self, dst: u8, src: u8) {
        self.rex(true, dst, src);
        self.emit(0x63);
        self.modrm_rr(dst, src);
    }

    pub fn push_r(&mut self, r: u8) {
        if r >= 8 {
            self.emit(0x41);
        }
        self.emit(0x50 + (r & 7));
    }

    pub fn pop_r(&mut self, r: u8) {
        if r >= 8 {
            self.emit(0x41);
        }
        self.emit(0x58 + (r & 7));
    }

    /// An SSE instruction with two register operands.
    fn sse_rr(&mut self, prefix: u8, opcode: u8, reg: u8, rm: u8) {
        self.emit(prefix);
        self.rex(false, reg, rm);
        self.emit(0x0F);
        self.emit(opcode);
        self.modrm_rr(reg, rm);
    }

    /// Whole-register copy: no dependency on the old value of `dst`.
    fn movaps(&mut self, dst: u8, src: u8) {
        self.sse_np(0x28, dst, src);
    }

    fn movsd_rr(&mut self, dst: u8, src: u8) {
        self.sse_rr(0xF2, 0x10, dst, src);
    }

    fn movsd_load(&mut self, dst: u8, base: u8, disp: i32) {
        self.emit(0xF2);
        self.rex(false, dst, base);
        self.emit(0x0F);
        self.emit(0x10);
        self.modrm_mem(dst, base, disp);
    }

    fn movsd_store(&mut self, src: u8, base: u8, disp: i32) {
        self.emit(0xF2);
        self.rex(false, src, base);
        self.emit(0x0F);
        self.emit(0x11);
        self.modrm_mem(src, base, disp);
    }

    /// `movq xmm, r64`, which carries a float as raw bits.
    fn movq_xmm_gpr(&mut self, xmm: u8, gpr: u8) {
        self.emit(0x66);
        self.rex(true, xmm, gpr);
        self.emit(0x0F);
        self.emit(0x6E);
        self.modrm_rr(xmm, gpr);
    }

    /// `movq r64, xmm`.
    fn movq_gpr_xmm(&mut self, gpr: u8, xmm: u8) {
        self.emit(0x66);
        self.rex(true, xmm, gpr);
        self.emit(0x0F);
        self.emit(0x7E);
        self.modrm_rr(xmm, gpr);
    }

    /// An SSE instruction with no mandatory prefix, such as `ucomiss`,
    /// `andps` or `xorps`.
    fn sse_np(&mut self, opcode: u8, reg: u8, rm: u8) {
        self.rex(false, reg, rm);
        self.emit(0x0F);
        self.emit(opcode);
        self.modrm_rr(reg, rm);
    }

    /// A scalar-single instruction such as `addss`, `sqrtss` or `movss`.
    fn ss(&mut self, opcode: u8, dst: u8, src: u8) {
        self.sse_rr(0xF3, opcode, dst, src);
    }

    fn movss_load(&mut self, dst: u8, base: u8, disp: i32) {
        self.emit(0xF3);
        self.rex(false, dst, base);
        self.emit(0x0F);
        self.emit(0x10);
        self.modrm_mem(dst, base, disp);
    }

    fn movss_store(&mut self, src: u8, base: u8, disp: i32) {
        self.emit(0xF3);
        self.rex(false, src, base);
        self.emit(0x0F);
        self.emit(0x11);
        self.modrm_mem(src, base, disp);
    }

    fn ucomiss(&mut self, a: u8, b: u8) {
        self.sse_np(0x2E, a, b);
    }

    /// `movd xmm, r32` and `movd r32, xmm`: the bits of a single float. The
    /// upper bits of the float register are cleared on the way in.
    fn movd_xmm_gpr(&mut self, xmm: u8, gpr: u8) {
        self.emit(0x66);
        self.rex(false, xmm, gpr);
        self.emit(0x0F);
        self.emit(0x6E);
        self.modrm_rr(xmm, gpr);
    }

    fn movd_gpr_xmm(&mut self, gpr: u8, xmm: u8) {
        self.emit(0x66);
        self.rex(false, xmm, gpr);
        self.emit(0x0F);
        self.emit(0x7E);
        self.modrm_rr(xmm, gpr);
    }

    /// A packed-double instruction, used for the bit tricks behind `abs`,
    /// `neg` and the equal case of `min`/`max`.
    fn pd(&mut self, opcode: u8, dst: u8, src: u8) {
        self.sse_rr(0x66, opcode, dst, src);
    }

    /// A scalar-double instruction such as `addsd`, `minsd` or `sqrtsd`.
    fn sd(&mut self, opcode: u8, dst: u8, src: u8) {
        self.sse_rr(0xF2, opcode, dst, src);
    }

    /// `cvtsi2sd xmm, r/m` with a 32- or 64-bit source.
    fn cvtsi2sd(&mut self, xmm: u8, gpr: u8, w: bool) {
        self.emit(0xF2);
        self.rex(w, xmm, gpr);
        self.emit(0x0F);
        self.emit(0x2A);
        self.modrm_rr(xmm, gpr);
    }

    /// `cvtsi2ss xmm, r/m` with a 32- or 64-bit source.
    fn cvtsi2ss(&mut self, xmm: u8, gpr: u8, w: bool) {
        self.emit(0xF3);
        self.rex(w, xmm, gpr);
        self.emit(0x0F);
        self.emit(0x2A);
        self.modrm_rr(xmm, gpr);
    }

    /// `cvttsd2si r/m, xmm`: truncation towards zero.
    fn cvttsd2si(&mut self, gpr: u8, xmm: u8, w: bool) {
        self.emit(0xF2);
        self.rex(w, gpr, xmm);
        self.emit(0x0F);
        self.emit(0x2C);
        self.modrm_rr(gpr, xmm);
    }

    fn ucomisd(&mut self, a: u8, b: u8) {
        self.pd(0x2E, a, b);
    }

    /// `movzx r32, r8` for the byte a `setcc` wrote.
    fn movzx8(&mut self, dst: u8) {
        self.rex(false, dst, dst);
        self.emit(0x0F);
        self.emit(0xB6);
        self.modrm_rr(dst, dst);
    }

    fn sub_rsp(&mut self, n: u32) {
        if n == 0 {
            return;
        }
        self.rex(true, 0, RSP);
        if n <= 127 {
            self.emit(0x83);
            self.emit(0xEC);
            self.emit(n as u8);
        } else {
            self.emit(0x81);
            self.emit(0xEC);
            self.emit_u32(n);
        }
    }

    fn add_rsp(&mut self, n: u32) {
        if n == 0 {
            return;
        }
        self.rex(true, 0, RSP);
        if n <= 127 {
            self.emit(0x83);
            self.emit(0xC4);
            self.emit(n as u8);
        } else {
            self.emit(0x81);
            self.emit(0xC4);
            self.emit_u32(n);
        }
    }

    /// `lea rsp, [rbp - n]`, used before restoring the saved registers.
    pub fn reset_rsp(&mut self, n: u32) {
        debug_assert!(n <= 127);
        self.rex(true, RSP, RBP);
        self.emit(0x8D);
        self.emit(0x40 | ((RSP & 7) << 3) | (RBP & 7));
        self.emit(0u8.wrapping_sub(n as u8));
    }

    fn jmp(&mut self) -> usize {
        self.emit(0xE9);
        let at = self.text.len();
        self.emit_u32(0);
        at
    }

    fn jcc(&mut self, cc: u8) -> usize {
        self.emit(0x0F);
        self.emit(0x80 + cc);
        let at = self.text.len();
        self.emit_u32(0);
        at
    }

    /// `call r/m64`, used by `call_indirect` and by host calls. REX.W keeps
    /// the address 64 bits wide, so a table entry above 4 GiB still works.
    fn call_reg(&mut self, r: u8) {
        self.rex(true, 0, r);
        self.emit(0xFF);
        self.modrm_rr(2, r);
    }

    fn call(&mut self) -> usize {
        self.emit(0xE8);
        let at = self.text.len();
        self.emit_u32(0);
        at
    }

    pub fn ret(&mut self) {
        self.emit(0xC3);
    }

    fn label(&mut self) -> u32 {
        self.labels.push(None);
        (self.labels.len() - 1) as u32
    }

    fn place(&mut self, label: u32) {
        self.labels[label as usize] = Some(self.text.len());
    }

    fn jmp_label(&mut self, label: u32) {
        let at = self.jmp();
        self.fixups.push((at, label));
    }

    fn jcc_label(&mut self, cc: u8, label: u32) {
        let at = self.jcc(cc);
        self.fixups.push((at, label));
    }

    fn patch(&mut self, at: usize, target: usize) {
        let rel = target as i64 - (at as i64 + 4);
        self.text[at..at + 4].copy_from_slice(&(rel as i32).to_le_bytes());
    }

    /// Resolves every label fixup; a label that is never placed is a bug.
    fn resolve(&mut self) {
        for (at, label) in core::mem::take(&mut self.fixups) {
            let target = self.labels[label as usize].expect("a label was never placed");
            self.patch(at, target);
        }
    }
}

/// Where one virtual register lives in the emitted function.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Loc {
    Reg(u8),
    Slot(i32),
}

struct Ctx<'a> {
    alloc: &'a Allocation,
    saved: &'a [u8],
    /// The trap stub at the end of the function.
    trap: u32,
    /// Where an out-of-bounds access goes: it records the trap code once,
    /// out of line, and then leaves through `trap`.
    bounds: u32,
    plan: &'a Plan,
    /// Bounds checks already passed on the way to the instruction being
    /// encoded: (register, extent), meaning `reg + extent <= memory size`
    /// held when the register was last defined. Memory never shrinks, so a
    /// later access with the same register and an extent no larger needs no
    /// check (D149).
    checked: core::cell::RefCell<Vec<(usize, u64)>>,
    /// For the access being encoded: the largest extent that accesses through
    /// the same register reach before anything observable happens (see
    /// `lookahead_extent`). One check then covers all of them.
    ahead: core::cell::Cell<u64>,
}

/// What the function's shape lets the encoder do better than instruction by
/// instruction (the first rung of the V11 performance work):
///
/// - a register with one definition, a constant, is an immediate operand of
///   the instructions that have an immediate form, and when every use is such
///   an operand its `mov` is not emitted at all;
/// - a comparison that is the last instruction of a block and whose result
///   only the block's `br_if` reads is fused with it into `cmp` + `jcc`.
struct Plan {
    konst: Vec<Option<i64>>,
    skip: Vec<bool>,
    /// Per block: the index of the comparison the `br_if` consumes. Only moves
    /// and constants follow it (they leave the flags alone), so the `cmp` is
    /// emitted in place and the `jcc` at the end of the block.
    fuse: Vec<Option<usize>>,
    /// Per block: the fused comparison is an add, subtract or multiply overflow test whose
    /// value instruction comes right before it, so the flag is already set.
    flag_free: Vec<bool>,
}

/// The integer opcodes whose second operand can be an immediate.
fn takes_imm(op: u8) -> bool {
    compare(op).is_some()
        || (crate::I64_ADD_OVERFLOWS..=crate::I64_MUL_OVERFLOWS).contains(&op)
        || matches!(
            op,
            0x6A | 0x6B | 0x6C | 0x71 | 0x72 | 0x73 | 0x7C | 0x7D | 0x7E | 0x83 | 0x84 | 0x85
        )
        || (0x74..=0x78).contains(&op)
        || (0x86..=0x8A).contains(&op)
}

fn is_shift(op: u8) -> bool {
    (0x74..=0x78).contains(&op) || (0x86..=0x8A).contains(&op)
}

fn is_cmp_or_eqz(op: u8) -> bool {
    compare(op).is_some()
        || op == 0x45
        || op == 0x50
        || (crate::I64_ADD_OVERFLOWS..=crate::I64_MUL_OVERFLOWS).contains(&op)
}

/// The immediate `inst`'s operand `idx` may be encoded as, if any.
fn imm_of(konst: &[Option<i64>], inst: &crate::Inst, idx: usize) -> Option<i32> {
    let Op::Num(op) = inst.op else { return None };
    if idx != 1 || !takes_imm(op) || inst.src.len() != 2 {
        return None;
    }
    let v = konst[inst.src[1].index()]?;
    if is_shift(op) {
        let wide = (0x86..=0x8A).contains(&op);
        return Some((v & if wide { 63 } else { 31 }) as i32);
    }
    i32::try_from(v).ok()
}

fn plan_function(fun: &Function, regs: usize) -> Plan {
    let mut defs = vec![0u32; regs];
    let mut uses = vec![0u32; regs];
    let mut konst: Vec<Option<i64>> = vec![None; regs];
    for block in &fun.blocks {
        for p in &block.params {
            defs[p.index()] += 1;
        }
        for inst in &block.insts {
            for d in &inst.dst {
                defs[d.index()] += 1;
            }
            for s in &inst.src {
                uses[s.index()] += 1;
            }
        }
        match &block.term {
            Terminator::Fall(_) | Terminator::Unreachable => {}
            Terminator::Br { args, .. } | Terminator::Return(args) => {
                for a in args {
                    uses[a.index()] += 1;
                }
            }
            Terminator::BrIf { cond, args, .. } => {
                uses[cond.index()] += 1;
                for a in args {
                    uses[a.index()] += 1;
                }
            }
            Terminator::BrTable { index, args, .. } => {
                uses[index.index()] += 1;
                for a in args {
                    uses[a.index()] += 1;
                }
            }
        }
    }
    for block in &fun.blocks {
        for inst in &block.insts {
            if let Op::Const(c) = &inst.op {
                let d = inst.dst[0].index();
                if defs[d] == 1 {
                    konst[d] = match c {
                        Const::I32(v) => Some(*v as i64),
                        Const::I64(v) => Some(*v),
                        _ => None,
                    };
                }
            }
        }
    }
    let mut folded = vec![0u32; regs];
    for block in &fun.blocks {
        for inst in &block.insts {
            if imm_of(&konst, inst, 1).is_some() {
                folded[inst.src[1].index()] += 1;
            }
        }
    }
    let skip: Vec<bool> = (0..regs)
        .map(|r| konst[r].is_some() && folded[r] == uses[r])
        .collect();
    let fuse: Vec<Option<usize>> = fun
        .blocks
        .iter()
        .map(|b| {
            let Terminator::BrIf { cond, .. } = &b.term else {
                return None;
            };
            let at = b.insts.iter().rposition(|i| i.dst.contains(cond))?;
            let inst = &b.insts[at];
            let flag_safe = b.insts[at + 1..]
                .iter()
                .all(|i| matches!(i.op, Op::Const(_) | Op::Copy));
            (matches!(inst.op, Op::Num(op) if is_cmp_or_eqz(op))
                && flag_safe
                && uses[cond.index()] == 1)
                .then_some(at)
        })
        .collect();
    // An add, subtract or multiply overflow test right behind the instruction it tests
    // (nothing but skipped constants between them) reads the flag that
    // instruction left, so it needs no code of its own.
    let flag_free = fuse
        .iter()
        .zip(&fun.blocks)
        .map(|(at, b)| {
            let Some(at) = *at else { return false };
            let Op::Num(
                op @ (crate::I64_ADD_OVERFLOWS
                | crate::I64_SUB_OVERFLOWS
                | crate::I64_MUL_OVERFLOWS),
            ) = b.insts[at].op
            else {
                return false;
            };
            let wanted = match op {
                crate::I64_ADD_OVERFLOWS => 0x7C,
                crate::I64_SUB_OVERFLOWS => 0x7D,
                _ => 0x7E,
            };
            let before = b.insts[..at]
                .iter()
                .rev()
                .find(|i| !(matches!(i.op, Op::Const(_)) && skip[i.dst[0].index()]));
            before.is_some_and(|v| {
                matches!(v.op, Op::Num(k) if k == wanted) && v.src == b.insts[at].src
            })
        })
        .collect();
    Plan {
        konst,
        skip,
        fuse,
        flag_free,
    }
}

/// Writes a trap code to the instance and leaves through the trap stub, which
/// restores the frame; a trap therefore looks like a return to every caller.
fn trap(asm: &mut Asm, code: u8, target: u32) {
    asm.mov_imm(R11, code as i64, false);
    asm.store_mem(R11, R15, TRAP_SLOT, false);
    asm.jmp_label(target);
}

/// Continues in place unless a trap code is pending, then leaves the function.
fn trap_check(asm: &mut Asm, target: u32) {
    asm.cmp_mem_imm8(R15, TRAP_SLOT, 0, false);
    asm.jcc_label(0x5, target);
}

impl Ctx<'_> {
    fn loc(&self, r: Reg) -> Loc {
        match (self.alloc.reg(r), self.alloc.slot(r)) {
            (Some(phys), _) if self.is_float(r) => Loc::Reg(FLOAT_MAP[phys.0 as usize]),
            (Some(phys), _) => Loc::Reg(INT_MAP[phys.0 as usize]),
            (None, Some(slot)) => Loc::Slot(-((self.saved.len() * 8) as i32 + slot as i32 + 8)),
            (None, None) => unreachable!("a register with no home"),
        }
    }

    fn is_int(&self, r: Reg) -> bool {
        matches!(self.alloc.types[r.0 as usize], ValType::I32 | ValType::I64)
    }

    fn wide(&self, r: Reg) -> bool {
        self.alloc.types[r.0 as usize] == ValType::I64
    }

    fn is_float(&self, r: Reg) -> bool {
        !self.is_int(r)
    }

    /// Loads a float into `xmm`. Float values always live in the frame, so
    /// they are never in an integer register.
    fn read_float(&self, asm: &mut Asm, r: Reg, xmm: u8) {
        if let Some(home) = self.float_home(r) {
            if home != xmm {
                asm.movaps(xmm, home);
            }
            return;
        }
        match self.loc(r) {
            Loc::Slot(off) => asm.movsd_load(xmm, RBP, off),
            Loc::Reg(_) => unreachable!("a float in an integer register"),
        }
    }

    fn write_float(&self, asm: &mut Asm, r: Reg, xmm: u8) {
        if let Some(home) = self.float_home(r) {
            if home != xmm {
                asm.movaps(home, xmm);
            }
            return;
        }
        match self.loc(r) {
            Loc::Slot(off) => asm.movsd_store(xmm, RBP, off),
            Loc::Reg(_) => unreachable!("a float in an integer register"),
        }
    }

    /// The SSE register a float value lives in, if it has one.
    fn float_home(&self, r: Reg) -> Option<u8> {
        if !self.is_float(r) {
            return None;
        }
        self.alloc.reg(r).map(|p| FLOAT_MAP[p.0 as usize])
    }

    /// Loads a value into `scratch`, returning the register to read it from.
    fn read(&self, asm: &mut Asm, r: Reg, scratch: u8) -> u8 {
        assert!(!self.is_float(r), "a float read on the integer path");
        match self.loc(r) {
            Loc::Reg(x) => x,
            Loc::Slot(off) => {
                asm.load_mem(scratch, RBP, off, self.wide(r));
                scratch
            }
        }
    }

    /// Stores `src` into the value's home.
    /// The register a result may be computed in: its own when it lives in one,
    /// else `scratch`. Only for instructions that have read every operand
    /// before they write.
    fn target(&self, r: Reg, scratch: u8) -> u8 {
        match self.loc(r) {
            Loc::Reg(x) => x,
            Loc::Slot(_) => scratch,
        }
    }

    fn write(&self, asm: &mut Asm, r: Reg, src: u8) {
        assert!(!self.is_float(r), "a float written on the integer path");
        match self.loc(r) {
            Loc::Reg(x) => {
                if x != src {
                    asm.mov_rr(x, src, self.wide(r));
                }
            }
            Loc::Slot(off) => asm.store_mem(src, RBP, off, self.wide(r)),
        }
    }
}

/// Where one argument travels in the internal convention.
#[derive(Clone, Copy, PartialEq, Debug)]
enum ArgLoc {
    Int(usize),
    Float(usize),
    Stack(usize),
}

/// Assigns each argument a register or a stack position. Returns the
/// locations in parameter order and the number of stack arguments.
fn classify(floats: impl Iterator<Item = bool>) -> (Vec<ArgLoc>, usize) {
    let (mut ints, mut fl, mut stack) = (0usize, 0usize, 0usize);
    let mut locs = Vec::new();
    for is_float in floats {
        locs.push(if is_float && fl < FLOAT_ARGS {
            fl += 1;
            ArgLoc::Float(fl - 1)
        } else if !is_float && ints < INT_ARGS.len() {
            ints += 1;
            ArgLoc::Int(ints - 1)
        } else {
            stack += 1;
            ArgLoc::Stack(stack - 1)
        });
    }
    (locs, stack)
}

/// Copies `(destination, source, wide)` register moves as if they all happened
/// at once. A move whose destination no pending move still reads goes first;
/// when only cycles are left, one destination is saved in `r11` and the moves
/// that read it read the copy.
fn parallel_move(asm: &mut Asm, mut moves: Vec<(u8, u8, bool)>) {
    // A 32-bit value already in place keeps its upper half, but every value
    // enters a function zero-extended (the old convention loaded it with a
    // 32-bit load), so such a move still clears it. It goes last: nothing else
    // can write this register, and readers of it are unaffected.
    let in_place: Vec<u8> = moves
        .iter()
        .filter(|(d, s, wide)| d == s && !wide)
        .map(|(d, _, _)| *d)
        .collect();
    moves.retain(|(d, s, _)| d != s);
    while !moves.is_empty() {
        let ready = (0..moves.len()).find(|&i| {
            let d = moves[i].0;
            moves.iter().all(|(_, s, _)| *s != d)
        });
        match ready {
            Some(i) => {
                let (d, s, wide) = moves.remove(i);
                asm.mov_rr(d, s, wide);
            }
            None => {
                let d = moves[0].0;
                asm.mov_rr(R11, d, true);
                for m in moves.iter_mut() {
                    if m.1 == d {
                        m.1 = R11;
                    }
                }
            }
        }
    }
    for d in in_place {
        asm.mov_rr(d, d, false);
    }
}

/// The external entry of a function: where a host or an indirect-call table
/// enters. Outside, the convention is the stack-based one: the caller pushes the
/// arguments, last first, and calls, so argument `i` is at `[rsp+8+8i]` on
/// entry. The thunk moves them into the internal convention and calls the body.
/// Results and the trap code are left untouched: they come back in the same
/// registers and in the instance, so the thunk only has to return.
fn encode_thunk(asm: &mut Asm, fun: &Function, body: u32) {
    let types = &fun.blocks[fun.entry as usize].param_types;
    let (locs, _) = classify(types.iter().map(|t| !is_integer(*t)));
    // The stack arguments first, last pushed first, so the first one ends up
    // nearest `rsp` as the callee expects.
    let mut pushed = 0i32;
    for (i, loc) in locs.iter().enumerate().rev() {
        if matches!(loc, ArgLoc::Stack(_)) {
            asm.load_mem(RAX, RSP, 8 + 8 * i as i32 + 8 * pushed, true);
            asm.push_r(RAX);
            pushed += 1;
        }
    }
    for (i, loc) in locs.iter().enumerate() {
        let at = 8 + 8 * i as i32 + 8 * pushed;
        match loc {
            ArgLoc::Int(k) => asm.load_mem(INT_ARGS[*k], RSP, at, types[i] == ValType::I64),
            ArgLoc::Float(k) => asm.movsd_load(*k as u8, RSP, at),
            ArgLoc::Stack(_) => {}
        }
    }
    let at = asm.call();
    asm.fixups.push((at, body));
    asm.add_rsp(8 * pushed as u32);
    asm.ret();
}

/// Encodes every function of a lowered program.
pub fn compile(program: &Program, imports: u32) -> Result<Code, Unsupported> {
    let mut asm = Asm::new();
    let mut entries = vec![None; program.functions.len() + imports as usize];
    let mut internal = entries.clone();
    for fun in &program.functions {
        // Each function is its entry thunk followed by its body, so the
        // external entry of the first function is still offset 0.
        entries[fun.index as usize] = Some(asm.text.len() as u32);
        let body = asm.label();
        encode_thunk(&mut asm, fun, body);
        asm.place(body);
        internal[fun.index as usize] = Some(asm.text.len() as u32);
        encode_function(&mut asm, fun, imports)?;
    }
    asm.resolve();
    for (at, index) in core::mem::take(&mut asm.calls) {
        let target = internal
            .get(index as usize)
            .copied()
            .flatten()
            .ok_or(Unsupported::new("a call of a function with no code"))?;
        asm.patch(at, target as usize);
    }
    Ok(Code {
        text: asm.text,
        entries,
        internal,
    })
}

/// Whether the encoder of `inst` reads every operand before it writes the
/// result, so the result may share a register with the first operand: the
/// integer arithmetic and shifts (in place, or through `rax`) and the float
/// arithmetic (`float_arithmetic` handles a destination that is an operand).
fn reads_before_writing(inst: &crate::Inst) -> bool {
    matches!(inst.op, Op::Num(op) if (0x6A..=0x8A).contains(&op) || (0xA0..=0xA3).contains(&op))
}

fn encode_function(asm: &mut Asm, fun: &Function, imports: u32) -> Result<(), Unsupported> {
    // No SSE register is allocatable: a float value lives in its frame slot
    // and passes through the scratch registers (D50).
    let plan = plan_function(fun, register_count(fun));
    // A constant that is only ever an immediate needs no register and no `mov`.
    let mut pruned = fun.clone();
    for (b, block) in pruned.blocks.iter_mut().enumerate() {
        // An overflow test that reads the flag its value instruction left
        // emits no code, so it does not read its operands either: the value
        // instruction may overwrite them.
        if let (true, Some(at)) = (plan.flag_free[b], plan.fuse[b]) {
            block.insts[at].src.clear();
        }
        block
            .insts
            .retain(|i| !(matches!(i.op, Op::Const(_)) && plan.skip[i.dst[0].index()]));
    }
    let alloc = regalloc::allocate_coalescing(
        &pruned,
        CALLEE_SAVED,
        0,
        VOLATILE,
        FLOAT_VOLATILE,
        &reads_before_writing,
    );
    let mut saved: Vec<u8> = Vec::new();
    for (i, p) in alloc.regs.iter().enumerate() {
        let Some(p) = p else { continue };
        // A volatile register belongs to no callee to save.
        if !is_integer(alloc.types[i]) || p.0 as usize >= CALLEE_SAVED {
            continue;
        }
        let x = INT_MAP[p.0 as usize];
        if !saved.contains(&x) {
            saved.push(x);
        }
    }
    saved.sort_unstable();
    if saved.len() > 15 {
        return Err(Unsupported::new(
            "more saved registers than the frame allows",
        ));
    }
    let trap_label = asm.label();
    let bounds_label = asm.label();
    let stack_label = asm.label();
    let ctx = Ctx {
        alloc: &alloc,
        saved: &saved,
        trap: trap_label,
        bounds: bounds_label,
        plan: &plan,
        checked: core::cell::RefCell::new(Vec::new()),
        ahead: core::cell::Cell::new(0),
    };

    // Prologue: frame pointer, saved registers, spill area, arguments.
    asm.push_r(RBP);
    asm.mov_rr(RBP, RSP, true);
    for r in &saved {
        asm.push_r(*r);
    }
    asm.sub_rsp(alloc.frame.size);
    // `rsp` must stay above the limit the runtime installed; a runaway
    // recursion traps instead of walking into guard pages.
    asm.cmp_reg_mem(RSP, R15, LIMIT, true);
    asm.jcc_label(0x2, stack_label);
    // Arguments arrive in the internal convention. Floats and stores to spill
    // slots come first, then the register-to-register moves as one parallel
    // copy (the argument registers are also homes), then the stack arguments.
    let params = &fun.blocks[fun.entry as usize].params;
    let (locs, _) = classify(params.iter().map(|p| ctx.is_float(*p)));
    for (p, loc) in params.iter().zip(&locs) {
        if let ArgLoc::Float(k) = loc {
            ctx.write_float(asm, *p, *k as u8);
        }
    }
    let mut moves = Vec::new();
    for (p, loc) in params.iter().zip(&locs) {
        if let ArgLoc::Int(k) = loc {
            match ctx.loc(*p) {
                Loc::Slot(off) => asm.store_mem(INT_ARGS[*k], RBP, off, ctx.wide(*p)),
                Loc::Reg(x) => moves.push((x, INT_ARGS[*k], ctx.wide(*p))),
            }
        }
    }
    parallel_move(asm, moves);
    for (p, loc) in params.iter().zip(&locs) {
        if let ArgLoc::Stack(n) = loc {
            let at = 16 + 8 * *n as i32;
            if ctx.is_int(*p) {
                asm.load_mem(RAX, RBP, at, ctx.wide(*p));
                ctx.write(asm, *p, RAX);
            } else {
                asm.movsd_load(XMM_A, RBP, at);
                ctx.write_float(asm, *p, XMM_A);
            }
        }
    }

    let mut labels: Vec<u32> = Vec::new();
    for _ in &fun.blocks {
        labels.push(asm.label());
    }
    // A block entered by exactly one edge, from a block already encoded,
    // starts with the bounds checks that block had passed (D149).
    let mut preds: Vec<(usize, usize)> = vec![(0, 0); fun.blocks.len()];
    preds[fun.entry as usize].0 += 1;
    for (b, block) in fun.blocks.iter().enumerate() {
        for s in crate::dce::successors(&block.term) {
            let e = &mut preds[s as usize];
            e.0 += 1;
            e.1 = b;
        }
    }
    let mut exits: Vec<Vec<(usize, u64)>> = vec![Vec::new(); fun.blocks.len()];
    // A block that holds nothing but a jump whose arguments already sit where
    // the target's parameters are (nothing to move) is jumped over.
    let fwd: Vec<u32> = (0..fun.blocks.len() as u32)
        .map(|b| {
            let mut at = b;
            for _ in 0..8 {
                let block = &fun.blocks[at as usize];
                let Terminator::Br { target, args } = &block.term else {
                    break;
                };
                let params = &fun.blocks[*target as usize].params;
                let free = block.insts.is_empty()
                    && *target != at
                    && args.iter().chain(params).all(|r| ctx.is_int(*r))
                    && params
                        .iter()
                        .zip(args)
                        .all(|(p, a)| ctx.loc(*p) == ctx.loc(*a));
                if !free {
                    break;
                }
                at = *target;
            }
            at
        })
        .collect();
    for (b, block) in fun.blocks.iter().enumerate() {
        asm.place(labels[b]);
        {
            let mut checked = ctx.checked.borrow_mut();
            checked.clear();
            let (n, from) = preds[b];
            if n == 1 && from < b {
                checked.extend(exits[from].iter().copied());
                checked.retain(|(r, _)| !block.params.iter().any(|p| p.index() == *r));
            }
        }
        let mut fused = None;
        for (k, inst) in block.insts.iter().enumerate() {
            if matches!(inst.op, Op::Const(_)) && ctx.plan.skip[inst.dst[0].index()] {
                forget_checks(&ctx, inst);
                continue;
            }
            if ctx.plan.fuse[b] == Some(k) {
                fused = Some(if ctx.plan.flag_free[b] {
                    0x0
                } else {
                    emit_compare(asm, &ctx, inst)
                });
                forget_checks(&ctx, inst);
                continue;
            }
            ctx.ahead.set(lookahead_extent(&block.insts[k..]));
            encode_inst(asm, &ctx, inst, imports)?;
            ctx.ahead.set(0);
            forget_checks(&ctx, inst);
        }
        exits[b] = ctx.checked.borrow().clone();
        encode_term(asm, &ctx, fun, &block.term, (&labels, &fwd), (b, fused))?;
    }
    asm.place(bounds_label);
    asm.mov_imm(R11, TRAP_BOUNDS as i64, false);
    asm.store_mem(R11, R15, TRAP_SLOT, false);
    asm.jmp_label(trap_label);
    asm.place(stack_label);
    asm.mov_imm(R11, TRAP_STACK as i64, false);
    asm.store_mem(R11, R15, TRAP_SLOT, false);
    // The one exit every trap uses. The frame is intact at every trap site, so
    // the ordinary epilogue unwinds correctly from anywhere.
    asm.place(trap_label);
    epilogue(asm, &ctx);
    Ok(())
}

fn register_count(fun: &Function) -> usize {
    let mut n = 0;
    let mut see = |r: &Reg| n = n.max(r.index() + 1);
    for block in &fun.blocks {
        block.params.iter().for_each(&mut see);
        for inst in &block.insts {
            inst.src.iter().for_each(&mut see);
            inst.dst.iter().for_each(&mut see);
        }
        match &block.term {
            Terminator::Fall(_) | Terminator::Unreachable => {}
            Terminator::Br { args, .. } | Terminator::Return(args) => {
                args.iter().for_each(&mut see)
            }
            Terminator::BrIf { cond, args, .. } => {
                see(cond);
                args.iter().for_each(&mut see);
            }
            Terminator::BrTable { index, args, .. } => {
                see(index);
                args.iter().for_each(&mut see);
            }
        }
    }
    n
}

fn is_integer(ty: ValType) -> bool {
    matches!(ty, ValType::I32 | ValType::I64)
}

fn encode_inst(
    asm: &mut Asm,
    ctx: &Ctx,
    inst: &crate::Inst,
    imports: u32,
) -> Result<(), Unsupported> {
    match &inst.op {
        Op::Const(c) => match c {
            Const::F32(bits) => {
                asm.mov_imm(RAX, *bits as i64, false);
                asm.movd_xmm_gpr(XMM_A, RAX);
                ctx.write_float(asm, inst.dst[0], XMM_A);
            }
            Const::F64(v) => {
                asm.mov_imm(RAX, *v as i64, true);
                asm.movq_xmm_gpr(XMM_A, RAX);
                ctx.write_float(asm, inst.dst[0], XMM_A);
            }
            Const::I32(v) => {
                let at = match ctx.loc(inst.dst[0]) {
                    Loc::Reg(x) => x,
                    Loc::Slot(_) => RAX,
                };
                asm.mov_imm(at, *v as i64, false);
                ctx.write(asm, inst.dst[0], at);
            }
            Const::I64(v) => {
                let at = match ctx.loc(inst.dst[0]) {
                    Loc::Reg(x) => x,
                    Loc::Slot(_) => RAX,
                };
                // A value that fits 32 bits unsigned zero-extends through the
                // shorter `mov r32, imm32`.
                if (0..=u32::MAX as i64).contains(v) {
                    asm.mov_imm(at, *v, false);
                } else {
                    asm.mov_imm(at, *v, true);
                }
                ctx.write(asm, inst.dst[0], at);
            }
        },
        Op::Copy => {
            if ctx.is_float(inst.dst[0]) {
                ctx.read_float(asm, inst.src[0], XMM_A);
                ctx.write_float(asm, inst.dst[0], XMM_A);
            } else {
                let src = ctx.read(asm, inst.src[0], RAX);
                ctx.write(asm, inst.dst[0], src);
            }
        }
        Op::Num(op) => encode_num(asm, ctx, inst, *op)?,
        Op::Select => {
            if ctx.is_float(inst.dst[0]) {
                // The float values never leave their registers: a branch picks
                // the one the condition asks for.
                let cond = ctx.read(asm, inst.src[2], RAX);
                asm.alu_imm8(7, cond, 0, false); // cmp cond, 0
                let from_b = asm.label();
                let done = asm.label();
                asm.jcc_label(0x4, from_b); // JE: the condition is zero
                ctx.read_float(asm, inst.src[0], XMM_A);
                asm.jmp_label(done);
                asm.place(from_b);
                ctx.read_float(asm, inst.src[1], XMM_A);
                asm.place(done);
                ctx.write_float(asm, inst.dst[0], XMM_A);
                return Ok(());
            }
            // `select a b cond` keeps `a` when `cond` is not zero, so `b` is
            // the value that stays unless the condition holds.
            let wide = ctx.wide(inst.dst[0]);
            let b = ctx.read(asm, inst.src[1], RAX);
            asm.mov_rr(R11, b, wide);
            let a = ctx.read(asm, inst.src[0], RAX);
            let cond = ctx.read(asm, inst.src[2], RCX);
            asm.alu_imm8(7, cond, 0, false);
            asm.cmovne(R11, a, wide);
            ctx.write(asm, inst.dst[0], R11);
        }
        Op::GlobalGet(i) => {
            let dst = inst.dst[0];
            if ctx.is_float(dst) {
                asm.movsd_load(XMM_A, R15, GLOBALS + 8 * *i as i32);
                ctx.write_float(asm, dst, XMM_A);
            } else {
                asm.load_mem(RAX, R15, GLOBALS + 8 * *i as i32, ctx.wide(dst));
                ctx.write(asm, dst, RAX);
            }
        }
        Op::GlobalSet(i) => {
            if ctx.is_float(inst.src[0]) {
                ctx.read_float(asm, inst.src[0], XMM_A);
                asm.movsd_store(XMM_A, R15, GLOBALS + 8 * *i as i32);
            } else {
                let src = ctx.read(asm, inst.src[0], RAX);
                asm.store_mem(src, R15, GLOBALS + 8 * *i as i32, ctx.wide(inst.src[0]));
            }
        }
        Op::Call(index) => encode_call(asm, ctx, inst, *index, imports)?,
        Op::Unreachable => trap(asm, TRAP_UNREACHABLE, ctx.trap),
        Op::TruncSat(n) => trunc_sat(asm, ctx, inst, *n),
        Op::Load(op, mem) => encode_load(asm, ctx, inst, *op, mem)?,
        Op::Store(op, mem) => encode_store(asm, ctx, inst, *op, mem)?,
        Op::MemorySize => {
            asm.load_mem(RAX, R15, 8, true);
            asm.shift_imm(5, RAX, 16, true);
            ctx.write(asm, inst.dst[0], RAX);
        }
        Op::MemoryGrow => {
            // The host owns the allocation, so growth goes through the hook in
            // instance word 7 (D52). Without one the grow fails with -1, which
            // the specification allows.
            let delta = match inst.src.first() {
                Some(v) => ctx.read(asm, *v, RAX),
                None => return Err(Unsupported::new("a grow without a delta")),
            };
            asm.load_mem(R11, R15, GROW, true);
            asm.test_rr(R11, R11, true);
            let no_hook = asm.label();
            asm.jcc_label(0x4, no_hook);
            // The hook is a System V function: it may overwrite `r10`, which
            // holds a live value for the allocator (D83).
            for r in SYSV_CLOBBERED_CALLEE_SAVED {
                asm.push_r(r);
            }
            asm.mov_rr(RSI, delta, false);
            asm.mov_rr(RDI, R15, true);
            call_external(asm, R11);
            for r in SYSV_CLOBBERED_CALLEE_SAVED.iter().rev() {
                asm.pop_r(*r);
            }
            let done = asm.label();
            asm.jmp_label(done);
            asm.place(no_hook);
            asm.mov_imm(RAX, -1, false);
            asm.place(done);
            ctx.write(asm, inst.dst[0], RAX);
        }
        Op::MemoryCopy => encode_memory_copy(asm, ctx, inst)?,
        Op::MemoryFill => encode_memory_fill(asm, ctx, inst)?,
        Op::CallIndirect { ty, table } => encode_call_indirect(asm, ctx, inst, *ty, *table)?,
    }
    Ok(())
}

/// The condition code for the comparisons, keyed by opcode.
fn compare(op: u8) -> Option<u8> {
    Some(match op {
        0x46 | 0x51 => 0x4, // eq
        0x47 | 0x52 => 0x5, // ne
        0x48 | 0x53 => 0xC, // lt_s
        0x49 | 0x54 => 0x2, // lt_u
        0x4A | 0x55 => 0xF, // gt_s
        0x4B | 0x56 => 0x7, // gt_u
        0x4C | 0x57 => 0xE, // le_s
        0x4D | 0x58 => 0x6, // le_u
        0x4E | 0x59 => 0xD, // ge_s
        0x4F | 0x5A => 0x3, // ge_u
        _ => return None,
    })
}

fn encode_num(asm: &mut Asm, ctx: &Ctx, inst: &crate::Inst, op: u8) -> Result<(), Unsupported> {
    if (0x5B..=0x66).contains(&op) || (0x8B..=0xA6).contains(&op) {
        return encode_float_num(asm, ctx, inst, op);
    }
    // 0xA7, 0xAC and 0xAD are the integer ones and stay below.
    if (0xA8..=0xBF).contains(&op) && op != 0xAC && op != 0xAD {
        return encode_convert(asm, ctx, inst, op);
    }
    let dst = inst.dst[0];
    let wide = match op {
        0x50..=0x5A | 0x79..=0x8A => true,
        _ => ctx.wide(inst.src[0]),
    };
    if is_cmp_or_eqz(op) {
        let cc = emit_compare(asm, ctx, inst);
        asm.setcc(cc);
        let to = ctx.target(dst, RAX);
        asm.movzx_al(to);
        ctx.write(asm, dst, to);
        return Ok(());
    }
    match op {
        0x6A | 0x7C => bin(asm, ctx, inst, 0x01, wide),
        0x6B | 0x7D => bin(asm, ctx, inst, 0x29, wide),
        0x6C | 0x7E => multiply(asm, ctx, inst, wide),
        0x71 | 0x83 => bin(asm, ctx, inst, 0x21, wide),
        0x72 | 0x84 => bin(asm, ctx, inst, 0x09, wide),
        0x73 | 0x85 => bin(asm, ctx, inst, 0x31, wide),
        crate::I64_MULH_S => {
            let a = ctx.read(asm, inst.src[0], RAX);
            if a != RAX {
                asm.mov_rr(RAX, a, true);
            }
            let b = ctx.read(asm, inst.src[1], R11);
            asm.imul_wide(b, true);
            ctx.write(asm, dst, RDX);
        }
        0x6D | 0x7F => divmod(asm, ctx, inst, true, true, wide),
        0x6E | 0x80 => divmod(asm, ctx, inst, false, true, wide),
        0x6F | 0x81 => divmod(asm, ctx, inst, true, false, wide),
        0x70 | 0x82 => divmod(asm, ctx, inst, false, false, wide),
        0x74 | 0x86 => shift(asm, ctx, inst, 4, wide),
        0x75 | 0x87 => shift(asm, ctx, inst, 7, wide),
        0x76 | 0x88 => shift(asm, ctx, inst, 5, wide),
        0x77 | 0x89 => shift(asm, ctx, inst, 0, wide),
        0x78 | 0x8A => shift(asm, ctx, inst, 1, wide),
        // i32.wrap_i64
        0xA7 => {
            let a = ctx.read(asm, inst.src[0], RAX);
            let to = ctx.target(dst, RAX);
            asm.mov_rr(to, a, false);
            ctx.write(asm, dst, to);
        }
        // i64.extend_i32_s
        0xAC => {
            let a = ctx.read(asm, inst.src[0], RAX);
            let to = ctx.target(dst, RAX);
            asm.movsxd(to, a);
            ctx.write(asm, dst, to);
        }
        // i64.extend_i32_u
        0xAD => {
            let a = ctx.read(asm, inst.src[0], RAX);
            let to = ctx.target(dst, RAX);
            asm.mov_rr(to, a, false);
            ctx.write(asm, dst, to);
        }
        // The sign extensions: 8 and 16 bits sign-extend into the target
        // width, and 32 into 64 with `movsxd`.
        0xC0..=0xC3 => {
            let a = ctx.read(asm, inst.src[0], RAX);
            let bytes = if op == 0xC0 || op == 0xC2 { 1 } else { 2 };
            asm.movsx_rr(RAX, a, bytes, op == 0xC2 || op == 0xC3);
            ctx.write(asm, dst, RAX);
        }
        0xC4 => {
            let a = ctx.read(asm, inst.src[0], RAX);
            asm.movsxd_rr(RAX, a);
            ctx.write(asm, dst, RAX);
        }
        // clz and ctz. When the value is zero the scan leaves its destination
        // undefined, and the specification wants the full width.
        0x67 | 0x68 | 0x79 | 0x7A => {
            let width = if wide { 64i64 } else { 32 };
            let a = ctx.read(asm, inst.src[0], RAX);
            asm.mov_rr(RDX, a, wide);
            asm.bit_scan(RDX, RDX, op == 0x67 || op == 0x79, wide);
            let zero = asm.label();
            let done = asm.label();
            asm.jcc_label(0x4, zero); // JZ: the scan found no bit
            if op == 0x67 || op == 0x79 {
                // `bsr` is the highest bit, so `clz` is the width above it.
                asm.mov_imm(RAX, width - 1, false);
                asm.alu(0x29, RAX, RDX, false); // sub eax, edx
            } else {
                // `bsf` already counts from the bottom, which is `ctz`.
                asm.mov_rr(RAX, RDX, false);
            }
            asm.jmp_label(done);
            asm.place(zero);
            asm.mov_imm(RAX, width, false);
            asm.place(done);
            ctx.write(asm, dst, RAX);
        }
        0x69 | 0x7B => {
            let a = ctx.read(asm, inst.src[0], RAX);
            asm.popcnt(RAX, a, wide);
            ctx.write(asm, dst, RAX);
        }
        _ => return Err(Unsupported::new("this numeric operation")),
    }
    Ok(())
}

/// The conversions between integers and `f64`. Truncation traps on NaN and on
/// anything outside the destination range, which is what the specification
/// asks for; the hardware alone would return an indefinite value.
fn encode_convert(asm: &mut Asm, ctx: &Ctx, inst: &crate::Inst, op: u8) -> Result<(), Unsupported> {
    let dst = inst.dst[0];
    // A double built from its bits, for the range checks.
    let bound = |asm: &mut Asm, xmm: u8, bits: u64| {
        asm.mov_imm(RAX, bits as i64, true);
        asm.movq_xmm_gpr(xmm, RAX);
    };
    match op {
        // i32.wrap_i64 keeps the low half, and the i64 extends widen it.
        0xA7 => {
            let a = ctx.read(asm, inst.src[0], RAX);
            asm.mov_rr(RAX, a, false);
            ctx.write(asm, dst, RAX);
        }
        0xAC..=0xAD => {
            let a = ctx.read(asm, inst.src[0], RAX);
            asm.mov_rr(RAX, a, false);
            if op == 0xAC {
                // The sign is copied up and back down through the top half.
                asm.shift_imm(4, RAX, 32, true);
                asm.shift_imm(7, RAX, 32, true);
            }
            ctx.write(asm, dst, RAX);
        }
        0xA8..=0xAB | 0xAE..=0xB1 => {
            ctx.read_float(asm, inst.src[0], XMM_A);
            // A single widens into a double exactly, so one set of range
            // checks and one conversion serve both widths.
            if matches!(op, 0xA8 | 0xA9 | 0xAE | 0xAF) {
                asm.cvtss2sd(XMM_A, XMM_A);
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
            let refused = |asm: &mut Asm, cc: u8| {
                let fine = asm.label();
                asm.jcc_label(cc, fine);
                trap(asm, TRAP_INT_OVERFLOW, ctx.trap);
                asm.place(fine);
            };
            asm.ucomisd(XMM_A, XMM_A);
            refused(asm, 0xB); // JNP: the pair is ordered
            match op {
                // i32.trunc_f64_s: (-2^31 - 1, 2^31). The lower limit is
                // exclusive, so the open interval below -2^31 still truncates
                // to -2^31.
                0xAA => {
                    bound(asm, XMM_B, 0xC1E0_0000_0020_0000);
                    asm.ucomisd(XMM_A, XMM_B);
                    refused(asm, 0x7); // JA: the value is above the limit
                    bound(asm, XMM_B, 0x41E0_0000_0000_0000);
                    asm.ucomisd(XMM_B, XMM_A);
                    refused(asm, 0x7); // JA: below 2^31
                    asm.cvttsd2si(RAX, XMM_A, false);
                }
                // i32.trunc_f64_u: (-1, 2^32)
                0xAB => {
                    bound(asm, XMM_B, 0xBFF0_0000_0000_0000);
                    asm.ucomisd(XMM_A, XMM_B);
                    refused(asm, 0x7); // JA: the value is above -1 // JA: -1 is above the value
                    bound(asm, XMM_B, 0x41F0_0000_0000_0000);
                    asm.ucomisd(XMM_B, XMM_A);
                    refused(asm, 0x7);
                    asm.cvttsd2si(RAX, XMM_A, true);
                }
                // i64.trunc_f64_s: [-2^63, 2^63)
                0xB0 => {
                    bound(asm, XMM_B, 0xC3E0_0000_0000_0000);
                    asm.ucomisd(XMM_A, XMM_B);
                    refused(asm, 0xD);
                    bound(asm, XMM_B, 0x43E0_0000_0000_0000);
                    asm.ucomisd(XMM_B, XMM_A);
                    refused(asm, 0x7);
                    asm.cvttsd2si(RAX, XMM_A, true);
                }
                // i64.trunc_f64_u: (-1, 2^64). Values above 2^63 lose the
                // sign bit only after subtracting it, because the instruction
                // converts signed.
                _ => {
                    bound(asm, XMM_B, 0xBFF0_0000_0000_0000);
                    asm.ucomisd(XMM_A, XMM_B);
                    refused(asm, 0x7); // JA: the value is above -1
                    bound(asm, XMM_B, 0x43F0_0000_0000_0000);
                    asm.ucomisd(XMM_B, XMM_A);
                    refused(asm, 0x7);
                    bound(asm, XMM_B, 0x43E0_0000_0000_0000);
                    asm.ucomisd(XMM_B, XMM_A);
                    let big = asm.label();
                    let done = asm.label();
                    asm.jcc_label(0x6, big);
                    asm.cvttsd2si(RAX, XMM_A, true);
                    asm.jmp_label(done);
                    asm.place(big);
                    asm.sd(0x5C, XMM_A, XMM_B);
                    asm.cvttsd2si(RAX, XMM_A, true);
                    asm.mov_imm(RCX, i64::MIN, true);
                    asm.alu(0x31, RAX, RCX, true);
                    asm.place(done);
                }
            }
            ctx.write(asm, dst, RAX);
        }
        // f32.convert_i32_s/u and f32.convert_i64_s/u convert straight to a
        // single: through a double the value would be rounded twice and land
        // an ulp off above 2^53.
        0xB2..=0xB5 => {
            let a = ctx.read(asm, inst.src[0], RAX);
            match op {
                0xB2 => {
                    asm.mov_rr(RAX, a, false);
                    asm.cvtsi2ss(XMM_A, RAX, false);
                }
                0xB3 => {
                    // A 32-bit unsigned value fits a signed 64-bit one.
                    asm.mov_rr(RAX, a, false);
                    asm.cvtsi2ss(XMM_A, RAX, true);
                }
                0xB4 => {
                    asm.mov_rr(RAX, a, true);
                    asm.cvtsi2ss(XMM_A, RAX, true);
                }
                _ => {
                    // The top half of the range converts halved, with the bit
                    // the division drops folded in as a sticky bit, and is
                    // doubled afterwards: the single rounding stays exact.
                    asm.mov_rr(RAX, a, true);
                    let simple = asm.label();
                    let done = asm.label();
                    asm.alu_imm8(7, RAX, 0, true);
                    asm.jcc_label(0x9, simple); // JNS: not negative
                    asm.mov_rr(RCX, RAX, true);
                    asm.shift_imm(5, RCX, 1, true); // shr, not shl
                    asm.mov_rr(RDX, RAX, true);
                    asm.alu_imm32(4, RDX, 1, true);
                    asm.alu(0x09, RCX, RDX, true);
                    asm.cvtsi2ss(XMM_A, RCX, true);
                    asm.mov_imm(RDX, 0x4000_0000, false); // 2.0f
                    asm.movd_xmm_gpr(XMM_B, RDX);
                    asm.ss(0x59, XMM_A, XMM_B);
                    asm.jmp_label(done);
                    asm.place(simple);
                    asm.cvtsi2ss(XMM_A, RAX, true);
                    asm.place(done);
                }
            }
            ctx.write_float(asm, dst, XMM_A);
        }
        0xB7..=0xBA => {
            // f64.convert_i32_s/u and f64.convert_i64_s/u.
            let a = ctx.read(asm, inst.src[0], RAX);
            match op {
                0xB7 => {
                    asm.mov_rr(RAX, a, false);
                    asm.cvtsi2sd(XMM_A, RAX, false);
                }
                0xB8 => {
                    // A 32-bit unsigned value fits a signed 64-bit one.
                    asm.mov_rr(RAX, a, false);
                    asm.cvtsi2sd(XMM_A, RAX, true);
                }
                0xB9 => {
                    asm.mov_rr(RAX, a, true);
                    asm.cvtsi2sd(XMM_A, RAX, true);
                }
                _ => {
                    // The top half of the range is converted doubled.
                    asm.mov_rr(RAX, a, true);
                    asm.alu_imm8(7, RAX, 0, true);
                    let simple = asm.label();
                    let done = asm.label();
                    asm.jcc_label(0x9, simple); // JNS: not negative
                    asm.mov_rr(RCX, RAX, true);
                    asm.shift_imm(5, RCX, 1, true); // shr, not shl
                    asm.mov_rr(RDX, RAX, true);
                    asm.alu_imm32(4, RDX, 1, true);
                    asm.alu(0x09, RCX, RDX, true);
                    asm.cvtsi2sd(XMM_A, RCX, true);
                    asm.sd(0x58, XMM_A, XMM_A);
                    asm.jmp_label(done);
                    asm.place(simple);
                    asm.cvtsi2sd(XMM_A, RAX, true);
                    asm.place(done);
                }
            }
            ctx.write_float(asm, dst, XMM_A);
        }
        // The width conversions stay in the float registers.
        0xB6 => {
            ctx.read_float(asm, inst.src[0], XMM_A);
            asm.cvtsd2ss(XMM_A, XMM_A);
            ctx.write_float(asm, dst, XMM_A);
        }
        0xBB => {
            ctx.read_float(asm, inst.src[0], XMM_A);
            asm.cvtss2sd(XMM_A, XMM_A);
            ctx.write_float(asm, dst, XMM_A);
        }
        // i64.reinterpret_f64 and f64.reinterpret_i64 are bit moves.
        0xBD => {
            ctx.read_float(asm, inst.src[0], XMM_A);
            asm.movq_gpr_xmm(RAX, XMM_A);
            ctx.write(asm, dst, RAX);
        }
        0xBF => {
            let a = ctx.read(asm, inst.src[0], RAX);
            asm.movq_xmm_gpr(XMM_A, a);
            ctx.write_float(asm, dst, XMM_A);
        }
        // The f32 reinterprets move the low half of the register.
        0xBC => {
            ctx.read_float(asm, inst.src[0], XMM_A);
            asm.movd_gpr_xmm(RAX, XMM_A);
            ctx.write(asm, dst, RAX);
        }
        0xBE => {
            let a = ctx.read(asm, inst.src[0], RAX);
            asm.movd_xmm_gpr(XMM_A, a);
            ctx.write_float(asm, dst, XMM_A);
        }
        // The sign extensions read a byte or a half word and fill the rest.
        0xC0..=0xC3 => {
            let a = ctx.read(asm, inst.src[0], RAX);
            let bytes = if op.is_multiple_of(2) { 1 } else { 2 };
            asm.movsx_rr(RAX, a, bytes, op >= 0xC2);
            ctx.write(asm, dst, RAX);
        }
        _ => return Err(Unsupported::new("this conversion")),
    }
    Ok(())
}

/// A saturating truncation: a NaN becomes zero and out-of-range values clamp
/// to the ends of the destination instead of trapping.
fn trunc_sat(asm: &mut Asm, ctx: &Ctx, inst: &crate::Inst, n: u32) {
    // 0 and 1 are the signed and unsigned i32 forms, 2 and 3 the i64 ones.
    let kind = (n / 4) * 2 + n % 2;
    // The first two opcodes of each group read a single, the last two a double.
    let single = n % 4 < 2;
    let bound = |asm: &mut Asm, bits: u64| {
        asm.mov_imm(RCX, bits as i64, true);
        asm.movq_xmm_gpr(XMM_B, RCX);
    };
    ctx.read_float(asm, inst.src[0], XMM_A);
    if single {
        asm.cvtss2sd(XMM_A, XMM_A);
    }
    let done = asm.label();
    // An unordered compare means a NaN, which the specification reads as 0.
    asm.ucomisd(XMM_A, XMM_A);
    let ordered = asm.label();
    asm.jcc_label(0xB, ordered); // JNP
    asm.alu(0x31, RAX, RAX, false);
    asm.jmp_label(done);
    asm.place(ordered);
    let (upper, lower, high, low, wide) = match kind {
        0 => (
            0x41E0_0000_0000_0000,
            0xC1E0_0000_0000_0000,
            0x7FFF_FFFF,
            0x8000_0000,
            false,
        ),
        1 => (
            0x41F0_0000_0000_0000,
            0xBFF0_0000_0000_0000,
            0xFFFF_FFFF,
            0,
            false,
        ),
        2 => (
            0x43E0_0000_0000_0000,
            0xC3E0_0000_0000_0000,
            i64::MAX as u64,
            i64::MIN as u64,
            true,
        ),
        _ => (
            0x43F0_0000_0000_0000,
            0xBFF0_0000_0000_0000,
            u64::MAX,
            0,
            true,
        ),
    };
    bound(asm, upper);
    asm.ucomisd(XMM_A, XMM_B);
    let below = asm.label();
    asm.jcc_label(0x2, below); // JB: the value is below the upper bound
    asm.mov_imm(RAX, high as i64, wide);
    asm.jmp_label(done);
    asm.place(below);
    bound(asm, lower);
    asm.ucomisd(XMM_B, XMM_A);
    let inside = asm.label();
    asm.jcc_label(0x2, inside); // JB: the lower bound is below the value
    asm.mov_imm(RAX, low as i64, wide);
    asm.jmp_label(done);
    asm.place(inside);
    // The top half of the unsigned 64-bit range converts only after the sign
    // bit has been taken out, because the instruction converts signed.
    if kind == 3 {
        bound(asm, 0x43E0_0000_0000_0000);
        asm.ucomisd(XMM_A, XMM_B);
        let small = asm.label();
        asm.jcc_label(0x2, small);
        asm.sd(0x5C, XMM_A, XMM_B);
        asm.cvttsd2si(RAX, XMM_A, true);
        asm.mov_imm(RCX, i64::MIN, true);
        asm.alu(0x31, RAX, RCX, true);
        asm.jmp_label(done);
        asm.place(small);
    }
    asm.cvttsd2si(RAX, XMM_A, kind == 1 || kind >= 2);
    asm.place(done);
    ctx.write(asm, inst.dst[0], RAX);
}

/// `setcc cc` masked with "ordered", which is what `eq`, `lt` and `le` need:
/// `ucomisd` sets CF and ZF for an unordered pair, and only parity tells the
/// two cases apart.
fn ordered(asm: &mut Asm, cc: u8, combine: u8) {
    asm.setcc(0xB);
    asm.movzx8(RAX);
    asm.mov_rr(R11, RAX, false);
    asm.setcc(cc);
    asm.movzx8(RAX);
    asm.alu(combine, RAX, R11, false);
}

/// `setcc cc` combined with "unordered", which is what `ne` needs.
fn unordered_or(asm: &mut Asm, cc: u8, combine: u8) {
    asm.setcc(0xA);
    asm.movzx8(RAX);
    asm.mov_rr(R11, RAX, false);
    asm.setcc(cc);
    asm.movzx8(RAX);
    asm.alu(combine, RAX, R11, false);
}

/// The float instructions: `f64` arithmetic, `abs`/`neg`/`sqrt`, the six
/// comparisons with their NaN rules, and `min`/`max`.
fn encode_float_num(
    asm: &mut Asm,
    ctx: &Ctx,
    inst: &crate::Inst,
    op: u8,
) -> Result<(), Unsupported> {
    // The single-precision opcodes sit 6 (comparisons) or 14 (the rest) below
    // their double counterparts, in the same order, so one table serves both.
    let single = op < 0x61 || (0x8B..=0x98).contains(&op);
    let op = match op {
        0x5B..=0x60 => op + 6,
        0x8B..=0x98 => op + 14,
        other => other,
    };
    let dst = inst.dst[0];
    match op {
        0x61..=0x66 => {
            ctx.read_float(asm, inst.src[0], XMM_A);
            ctx.read_float(asm, inst.src[1], XMM_B);
            if single {
                asm.ucomiss(XMM_A, XMM_B);
            } else {
                asm.ucomisd(XMM_A, XMM_B);
            }
            match op {
                // equal and ordered
                0x61 => ordered(asm, 0x4, 0x21),
                // not equal or unordered
                0x62 => unordered_or(asm, 0x5, 0x09),
                // below and ordered
                0x63 => ordered(asm, 0x2, 0x21),
                // above; `seta` is already false for an unordered pair
                0x64 => {
                    asm.setcc(0x7);
                    asm.movzx8(RAX);
                }
                // below or equal, and ordered
                0x65 => ordered(asm, 0x6, 0x21),
                // above or equal
                _ => {
                    asm.setcc(0x3);
                    asm.movzx8(RAX);
                }
            }
            ctx.write(asm, dst, RAX);
            return Ok(());
        }
        0x99 | 0x9A => {
            // `abs` clears the sign bit, `neg` flips it.
            ctx.read_float(asm, inst.src[0], XMM_A);
            if single {
                let mask: i64 = if op == 0x99 { 0x7FFF_FFFF } else { 0x8000_0000 };
                asm.mov_imm(RAX, mask, false);
                asm.movd_xmm_gpr(XMM_B, RAX);
                asm.sse_np(if op == 0x99 { 0x54 } else { 0x56 }, XMM_A, XMM_B);
            } else {
                let mask: i64 = if op == 0x99 {
                    0x7FFF_FFFF_FFFF_FFFF
                } else {
                    i64::MIN
                };
                asm.mov_imm(RAX, mask, true);
                asm.movq_xmm_gpr(XMM_B, RAX);
                asm.pd(if op == 0x99 { 0x54 } else { 0x57 }, XMM_A, XMM_B);
            }
        }
        0x9B..=0x9E => {
            // The rounding modes: FRINTP is towards +inf, FRINTM towards -inf,
            // FRINTZ towards zero and FRINTN to nearest with ties to even.
            let mode = match op {
                0x9B => 2,
                0x9C => 1,
                0x9D => 3,
                _ => 0,
            };
            ctx.read_float(asm, inst.src[0], XMM_A);
            asm.round(single, XMM_A, XMM_A, mode);
        }
        0x9F => {
            ctx.read_float(asm, inst.src[0], XMM_A);
            if single {
                asm.ss(0x51, XMM_A, XMM_A);
            } else {
                asm.sd(0x51, XMM_A, XMM_A);
            }
        }
        0xA0..=0xA3 => {
            let opcode = match op {
                0xA0 => 0x58,
                0xA1 => 0x5C,
                0xA2 => 0x59,
                _ => 0x5E,
            };
            float_arithmetic(asm, ctx, inst, opcode, single);
            return Ok(());
        }
        0xA4 | 0xA5 => {
            ctx.read_float(asm, inst.src[0], XMM_A);
            ctx.read_float(asm, inst.src[1], XMM_B);
            if single {
                asm.ucomiss(XMM_A, XMM_B);
            } else {
                asm.ucomisd(XMM_A, XMM_B);
            }
            let take_b = asm.label();
            let unordered = asm.label();
            let done = asm.label();
            asm.jcc_label(0xA, unordered);
            // `jb` is a < b and `ja` is a > b; the equal case falls through to
            // the bit trick that picks the zero sign the specification asks
            // for: the union keeps -0 for min, the intersection keeps +0 for
            // max.
            if op == 0xA4 {
                asm.jcc_label(0x2, done);
                asm.jcc_label(0x7, take_b);
                if single {
                    asm.sse_np(0x56, XMM_A, XMM_B);
                } else {
                    asm.pd(0x56, XMM_A, XMM_B);
                }
            } else {
                asm.jcc_label(0x7, done);
                asm.jcc_label(0x2, take_b);
                if single {
                    asm.sse_np(0x54, XMM_A, XMM_B);
                } else {
                    asm.pd(0x54, XMM_A, XMM_B);
                }
            }
            asm.jmp_label(done);
            asm.place(take_b);
            if single {
                asm.ss(0x10, XMM_A, XMM_B);
            } else {
                asm.movsd_rr(XMM_A, XMM_B);
            }
            asm.jmp_label(done);
            asm.place(unordered);
            if single {
                asm.ss(0x58, XMM_A, XMM_B);
            } else {
                asm.sd(0x58, XMM_A, XMM_B);
            }
            asm.place(done);
        }
        // The sign comes from the second operand, so the bits are taken apart:
        // keep the magnitude of the first and the sign of the second.
        0xA6 => {
            ctx.read_float(asm, inst.src[0], XMM_A);
            ctx.read_float(asm, inst.src[1], XMM_B);
            if single {
                asm.movd_gpr_xmm(RAX, XMM_A);
                asm.movd_gpr_xmm(RCX, XMM_B);
                asm.alu_imm32(4, RAX, 0x7FFF_FFFF, false);
                asm.alu_imm32(4, RCX, i32::MIN, false);
                asm.alu(0x09, RAX, RCX, false);
                asm.movd_xmm_gpr(XMM_A, RAX);
            } else {
                asm.movq_gpr_xmm(RAX, XMM_A);
                asm.movq_gpr_xmm(RCX, XMM_B);
                asm.mov_imm(RDX, 0x7FFF_FFFF_FFFF_FFFF, true);
                asm.alu(0x21, RAX, RDX, true);
                asm.mov_imm(RDX, i64::MIN, true);
                asm.alu(0x21, RCX, RDX, true);
                asm.alu(0x09, RAX, RCX, true);
                asm.movq_xmm_gpr(XMM_A, RAX);
            }
        }
        _ => return Err(Unsupported::new("this float operation")),
    }
    ctx.write_float(asm, dst, XMM_A);
    Ok(())
}

/// Emits the comparison (or `eqz`) of `inst` and returns the condition code
/// that is true when the result is 1. A constant right operand is an immediate.
fn emit_compare(asm: &mut Asm, ctx: &Ctx, inst: &crate::Inst) -> u8 {
    let Op::Num(op) = inst.op else {
        unreachable!("a comparison is a numeric operation")
    };
    let wide = match op {
        0x50..=0x5A | 0xF0..=0xF2 => true,
        _ => ctx.wide(inst.src[0]),
    };
    let a = ctx.read(asm, inst.src[0], RAX);
    if (crate::I64_ADD_OVERFLOWS..=crate::I64_MUL_OVERFLOWS).contains(&op) {
        // Do the operation on a scratch copy and read OF: the value itself is
        // an ordinary instruction of its own.
        if a != RAX {
            asm.mov_rr(RAX, a, true);
        }
        let imm = imm_of(&ctx.plan.konst, inst, 1);
        match (op, imm) {
            (0xF0, Some(i)) => asm.alu_imm(0, RAX, i, true),
            (0xF1, Some(i)) => asm.alu_imm(5, RAX, i, true),
            (0xF2, Some(i)) => asm.imul_imm(RAX, RAX, i, true),
            (_, None) => {
                let b = ctx.read(asm, inst.src[1], R11);
                match op {
                    0xF0 => asm.alu(0x01, RAX, b, true),
                    0xF1 => asm.alu(0x29, RAX, b, true),
                    _ => asm.imul(RAX, b, true),
                }
            }
            _ => unreachable!("an overflow test"),
        }
        return 0x0;
    }
    if op == 0x45 || op == 0x50 {
        asm.test_rr(a, a, wide);
        return 0x4;
    }
    let cc = compare(op).expect("a comparison");
    if let Some(imm) = imm_of(&ctx.plan.konst, inst, 1) {
        if imm == 0 && (cc == 0x4 || cc == 0x5) {
            asm.test_rr(a, a, wide);
        } else {
            asm.alu_imm(7, a, imm, wide);
        }
    } else {
        let b = ctx.read(asm, inst.src[1], R11);
        asm.alu(0x39, a, b, wide);
    }
    cc
}

/// `dst = a op b` with the result built in the destination's own register when
/// it has one, so a value in a register costs one instruction, not three.
/// Returns false if the shape needs the general path through `rax`.
fn two_address(
    asm: &mut Asm,
    ctx: &Ctx,
    inst: &crate::Inst,
    wide: bool,
    (commutative, imm_ok): (bool, bool),
    op_rr: impl Fn(&mut Asm, u8, u8),
    op_imm: impl Fn(&mut Asm, u8, i32),
) -> bool {
    let Loc::Reg(x) = ctx.loc(inst.dst[0]) else {
        return false;
    };
    let imm = if imm_ok {
        imm_of(&ctx.plan.konst, inst, 1)
    } else {
        None
    };
    let a = ctx.read(asm, inst.src[0], RAX);
    if let Some(i) = imm {
        if x != a {
            asm.mov_rr(x, a, wide);
        }
        op_imm(asm, x, i);
        return true;
    }
    let b = ctx.read(asm, inst.src[1], R11);
    if x == a {
        op_rr(asm, x, b);
    } else if x == b {
        if !commutative {
            return false;
        }
        op_rr(asm, x, a);
    } else {
        asm.mov_rr(x, a, wide);
        op_rr(asm, x, b);
    }
    true
}

fn bin(asm: &mut Asm, ctx: &Ctx, inst: &crate::Inst, opcode: u8, wide: bool) {
    let commutative = matches!(opcode, 0x01 | 0x09 | 0x21 | 0x31);
    if two_address(
        asm,
        ctx,
        inst,
        wide,
        (commutative, true),
        |asm, x, b| asm.alu(opcode, x, b, wide),
        |asm, x, i| asm.alu_imm(opcode >> 3, x, i, wide),
    ) {
        return;
    }
    let a = ctx.read(asm, inst.src[0], RAX);
    asm.mov_rr(RAX, a, wide);
    if let Some(i) = imm_of(&ctx.plan.konst, inst, 1) {
        asm.alu_imm(opcode >> 3, RAX, i, wide);
    } else {
        let b = ctx.read(asm, inst.src[1], R11);
        asm.alu(opcode, RAX, b, wide);
    }
    ctx.write(asm, inst.dst[0], RAX);
}

fn multiply(asm: &mut Asm, ctx: &Ctx, inst: &crate::Inst, wide: bool) {
    if let (Loc::Reg(x), Some(i)) = (ctx.loc(inst.dst[0]), imm_of(&ctx.plan.konst, inst, 1)) {
        let a = ctx.read(asm, inst.src[0], RAX);
        asm.imul_imm(x, a, i, wide);
        return;
    }
    if two_address(
        asm,
        ctx,
        inst,
        wide,
        (true, false),
        |asm, x, b| asm.imul(x, b, wide),
        |_, _, _| {},
    ) {
        return;
    }
    let a = ctx.read(asm, inst.src[0], RAX);
    if let Some(i) = imm_of(&ctx.plan.konst, inst, 1) {
        asm.imul_imm(RAX, a, i, wide);
    } else {
        asm.mov_rr(RAX, a, wide);
        let b = ctx.read(asm, inst.src[1], R11);
        asm.imul(RAX, b, wide);
    }
    ctx.write(asm, inst.dst[0], RAX);
}

fn divmod(asm: &mut Asm, ctx: &Ctx, inst: &crate::Inst, signed: bool, quotient: bool, wide: bool) {
    let a = ctx.read(asm, inst.src[0], RAX);
    asm.mov_rr(RAX, a, wide);
    let b = ctx.read(asm, inst.src[1], R11);
    // The hardware faults on a zero divisor and on the one signed overflow
    // case; both have to become a trap instead of killing the process.
    asm.test_rr(b, b, wide);
    let nonzero = asm.label();
    asm.jcc_label(0x5, nonzero);
    trap(asm, TRAP_DIV_ZERO, ctx.trap);
    asm.place(nonzero);
    if signed {
        asm.mov_imm(RCX, if wide { i64::MIN } else { i32::MIN as i64 }, wide);
        asm.alu(0x39, RAX, RCX, wide);
        let not_min = asm.label();
        asm.jcc_label(0x5, not_min);
        asm.mov_imm(RCX, -1, wide);
        asm.alu(0x39, b, RCX, wide);
        let not_negative_one = asm.label();
        asm.jcc_label(0x5, not_negative_one);
        if quotient {
            trap(asm, TRAP_INT_OVERFLOW, ctx.trap);
        } else {
            // MIN % -1 is 0, and dividing by 1 says so without faulting.
            asm.mov_imm(b, 1, wide);
        }
        asm.place(not_negative_one);
        asm.place(not_min);
        asm.cdq(wide);
    } else {
        asm.alu(0x31, RDX, RDX, wide);
    }
    asm.div(b, signed, wide);
    let from = if quotient { RAX } else { RDX };
    ctx.write(asm, inst.dst[0], from);
}

fn shift(asm: &mut Asm, ctx: &Ctx, inst: &crate::Inst, ext: u8, wide: bool) {
    if let Some(count) = imm_of(&ctx.plan.konst, inst, 1) {
        // A constant count is part of the instruction.
        let (to, scratch) = match ctx.loc(inst.dst[0]) {
            Loc::Reg(x) => (x, false),
            Loc::Slot(_) => (RAX, true),
        };
        let a = ctx.read(asm, inst.src[0], RAX);
        if a != to {
            asm.mov_rr(to, a, wide);
        }
        if count != 0 {
            asm.shift_imm(ext, to, count as u8, wide);
        }
        if scratch {
            ctx.write(asm, inst.dst[0], RAX);
        }
        return;
    }
    // The count goes first: the shift reads it from `cl`, and moving the value
    // into `rax` afterwards would overwrite a count that lived there.
    let count = ctx.read(asm, inst.src[1], RCX);
    if count != RCX {
        asm.mov_rr(RCX, count, false);
    }
    let a = ctx.read(asm, inst.src[0], RAX);
    if a != RAX {
        asm.mov_rr(RAX, a, wide);
    }
    asm.shift_cl(ext, RAX, wide);
    ctx.write(asm, inst.dst[0], RAX);
}

/// A register that is defined again no longer has the checks it passed.
fn forget_checks(ctx: &Ctx, inst: &crate::Inst) {
    if inst.dst.is_empty() {
        return;
    }
    ctx.checked
        .borrow_mut()
        .retain(|(r, _)| !inst.dst.iter().any(|d| d.index() == *r));
}

/// Checks `index + offset + width <= memory size`, then leaves
/// `r11 = memory base + index` and returns the displacement the access adds
/// (the offset, when it is small enough for the addressing mode). The check is
/// on the offset: the base is a real pointer at run time, so comparing the
/// address to the size would trap on every access. A failed check jumps to the
/// function's one out-of-line bounds trap.
/// The largest extent (`offset + width`) any access through the first
/// instruction's address register reaches in the instructions that follow it
/// in the block, as far as nothing observable lies between: a bounds check
/// for that extent can then stand in for the later ones (`nbody` reads the
/// seven fields of one object in a row). A trap raised earlier than before is
/// the same trap and no store or call comes in between. The run ends at a
/// store (which counts, being the access that comes last), a call, a write to
/// the register, and every operation that may trap another way.
fn lookahead_extent(insts: &[crate::Inst]) -> u64 {
    let access = |i: &crate::Inst| -> Option<(u64, bool)> {
        match &i.op {
            Op::Load(op, mem) => Some((u64::from(mem.offset) + load_bytes(*op), false)),
            Op::Store(op, mem) => Some((u64::from(mem.offset) + store_bytes(*op), true)),
            _ => None,
        }
    };
    let first = &insts[0];
    let Some((mut extent, mut is_store)) = access(first) else {
        return 0;
    };
    let reg = first.src[0];
    // `x = load [x]` makes the later accesses go through a new value.
    if first.dst.contains(&reg) {
        return extent;
    }
    for inst in &insts[1..] {
        if is_store {
            break;
        }
        if inst.dst.contains(&reg) {
            break;
        }
        match &inst.op {
            Op::Load(..) | Op::Store(..) => {
                if inst.src[0] == reg {
                    let (e, store) = access(inst).expect("a memory access");
                    extent = extent.max(e);
                    is_store = store;
                } else if matches!(inst.op, Op::Store(..)) {
                    break;
                }
            }
            Op::Const(_) | Op::Copy | Op::Select | Op::GlobalGet(_) | Op::MemorySize => {}
            Op::Num(op) if !may_trap(*op) => {}
            _ => break,
        }
    }
    extent
}

/// True for the numeric operations that can trap (division, remainder, and
/// the float-to-integer truncations).
fn may_trap(op: u8) -> bool {
    matches!(op, 0x6D..=0x70 | 0x7F..=0x82 | 0xA8..=0xB1)
}

fn load_bytes(op: LoadOp) -> u64 {
    match op {
        LoadOp::I32 | LoadOp::F32 | LoadOp::I64S32 | LoadOp::I64U32 => 4,
        LoadOp::I64 | LoadOp::F64 => 8,
        LoadOp::I32S8 | LoadOp::I32U8 | LoadOp::I64S8 | LoadOp::I64U8 => 1,
        LoadOp::I32S16 | LoadOp::I32U16 | LoadOp::I64S16 | LoadOp::I64U16 => 2,
    }
}

fn store_bytes(op: StoreOp) -> u64 {
    match op {
        StoreOp::I32 | StoreOp::I64_32 | StoreOp::F32 => 4,
        StoreOp::I64 | StoreOp::F64 => 8,
        StoreOp::I32_8 | StoreOp::I64_8 => 1,
        StoreOp::I32_16 | StoreOp::I64_16 => 2,
    }
}

fn address(asm: &mut Asm, ctx: &Ctx, index: Reg, offset: u32, width: i32) -> i32 {
    // `r11` is the index as an unsigned 32-bit value; the memory base is added
    // last, straight from the context, after the check.
    let r = ctx.read(asm, index, RAX);
    asm.mov_rr(R11, r, false);
    let own = u64::from(offset) + width as u64;
    let small = own <= i32::MAX as u64;
    let extent = if small {
        own.max(ctx.ahead.get()).min(i32::MAX as u64)
    } else {
        own
    };
    let passed = small
        && ctx
            .checked
            .borrow()
            .iter()
            .any(|&(r, e)| r == index.index() && e >= extent);
    if passed {
        // An earlier access with this register already covered these bytes.
    } else if small {
        let mut checked = ctx.checked.borrow_mut();
        match checked.iter_mut().find(|(r, _)| *r == index.index()) {
            Some(entry) => entry.1 = entry.1.max(extent),
            None => checked.push((index.index(), extent)),
        }
        drop(checked);
        asm.lea(RDX, R11, extent as i32);
        asm.cmp_reg_mem(RDX, R15, 8, true);
        asm.jcc_label(0x7, ctx.bounds);
    } else {
        // The offset is an unsigned 32-bit constant. Loading it through a
        // 32-bit register zero-extends it; a sign-extended immediate would
        // make `offset + width` wrap and slip past the bounds check below.
        asm.mov_imm(RDX, offset as i64, false);
        asm.alu(0x01, R11, RDX, true);
        asm.mov_rr(RDX, R11, true);
        asm.alu_imm32(0, RDX, width, true);
        asm.cmp_reg_mem(RDX, R15, 8, true);
        asm.jcc_label(0x7, ctx.bounds);
    }
    asm.add_reg_mem(R11, R15, 0, true);
    if small { offset as i32 } else { 0 }
}

/// `dst = a op b` for add, subtract, multiply and divide: two-address, with the
/// result going straight into its home when it has one (`movaps dst, a` then
/// `op dst, b`, or just `op dst, b` when `dst` already holds `a`). When `dst`
/// is `b`'s register (and `b` is not `a`) the scratch registers are used, so
/// the operand order never changes.
fn float_arithmetic(asm: &mut Asm, ctx: &Ctx, inst: &crate::Inst, opcode: u8, single: bool) {
    let emit = |asm: &mut Asm, d: u8, s: u8| {
        if single {
            asm.ss(opcode, d, s);
        } else {
            asm.sd(opcode, d, s);
        }
    };
    let (a, b, d) = (inst.src[0], inst.src[1], inst.dst[0]);
    if let Some(hd) = ctx.float_home(d) {
        let hb = ctx.float_home(b);
        if hb != Some(hd) || a == b {
            let rb = match hb {
                Some(h) => h,
                None => {
                    ctx.read_float(asm, b, XMM_B);
                    XMM_B
                }
            };
            ctx.read_float(asm, a, hd);
            emit(asm, hd, if a == b { hd } else { rb });
            return;
        }
    }
    ctx.read_float(asm, a, XMM_A);
    ctx.read_float(asm, b, XMM_B);
    emit(asm, XMM_A, XMM_B);
    ctx.write_float(asm, d, XMM_A);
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
            let d = address(asm, ctx, inst.src[0], mem.offset, 4);
            let to = ctx.float_home(inst.dst[0]).unwrap_or(XMM_A);
            asm.movss_load(to, R11, d);
            ctx.write_float(asm, inst.dst[0], to);
            return Ok(());
        }
        LoadOp::F64 => {
            let d = address(asm, ctx, inst.src[0], mem.offset, 8);
            let to = ctx.float_home(inst.dst[0]).unwrap_or(XMM_A);
            asm.movsd_load(to, R11, d);
            ctx.write_float(asm, inst.dst[0], to);
            return Ok(());
        }
    };
    let d = address(asm, ctx, inst.src[0], mem.offset, bytes);
    // The address is built in R11, so the result may go straight into its own
    // register, also when that is the register the address came from.
    let to = match ctx.loc(inst.dst[0]) {
        Loc::Reg(x) => x,
        Loc::Slot(_) => RAX,
    };
    match (bytes, signed) {
        (1, true) => asm.movsx_mem(to, R11, d, 1, wide),
        (1, false) => asm.movzx_mem(to, R11, d, 1, wide),
        (2, true) => asm.movsx_mem(to, R11, d, 2, wide),
        (2, false) => asm.movzx_mem(to, R11, d, 2, wide),
        (4, true) if wide => asm.movsxd_mem(to, R11, d),
        _ => asm.load_mem(to, R11, d, bytes == 8),
    }
    ctx.write(asm, inst.dst[0], to);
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
            let d = address(asm, ctx, inst.src[0], mem.offset, 4);
            let from = ctx.float_home(inst.src[1]).unwrap_or(XMM_A);
            ctx.read_float(asm, inst.src[1], from);
            asm.movss_store(from, R11, d);
            return Ok(());
        }
        StoreOp::F64 => {
            let d = address(asm, ctx, inst.src[0], mem.offset, 8);
            let from = ctx.float_home(inst.src[1]).unwrap_or(XMM_A);
            ctx.read_float(asm, inst.src[1], from);
            asm.movsd_store(from, R11, d);
            return Ok(());
        }
    };
    // The address needs the scratch registers, so the value is read after it.
    let d = address(asm, ctx, inst.src[0], mem.offset, bytes);
    let v = ctx.read(asm, inst.src[1], RAX);
    match bytes {
        1 => asm.mov8_mem_reg(v, R11, d),
        2 => asm.store16_mem_reg(v, R11, d),
        4 => asm.store_mem(v, R11, d, false),
        _ => asm.store_mem(v, R11, d, true),
    }
    Ok(())
}

impl Asm {
    /// `rep movsb`: copies `rcx` bytes from `[rsi]` to `[rdi]`.
    fn rep_movsb(&mut self) {
        self.emit(0xF3);
        self.emit(0xA4);
    }

    /// `rep stosb`: stores `al` at `[rdi]`, `rcx` times.
    fn rep_stosb(&mut self) {
        self.emit(0xF3);
        self.emit(0xAA);
    }

    /// `std` (1) and `cld` (0): the direction the string instructions walk.
    fn direction(&mut self, down: bool) {
        self.emit(if down { 0xFD } else { 0xFC });
    }
}

/// `memory.copy` with both ranges already checked and `rax` = destination,
/// `r11` = source (real addresses), `rcx` = length. Like `memmove`: when the
/// destination starts inside the source it copies from the end. `rsi` and
/// `rdi` may hold live values, so they are saved around the copy.
fn copy_bytes(asm: &mut Asm) {
    let forward = asm.label();
    let done = asm.label();
    asm.push_r(RSI);
    asm.push_r(RDI);
    asm.mov_rr(RDI, RAX, true);
    asm.mov_rr(RSI, R11, true);
    asm.alu(0x39, RDI, RSI, true);
    asm.jcc_label(0x6, forward);
    asm.mov_rr(RDX, RSI, true);
    asm.alu(0x01, RDX, RCX, true);
    asm.alu(0x39, RDI, RDX, true);
    asm.jcc_label(0x3, forward);
    asm.alu(0x01, RSI, RCX, true);
    asm.dec(RSI, true);
    asm.alu(0x01, RDI, RCX, true);
    asm.dec(RDI, true);
    asm.direction(true);
    asm.rep_movsb();
    asm.direction(false);
    asm.jmp_label(done);
    asm.place(forward);
    asm.rep_movsb();
    asm.place(done);
    asm.pop_r(RDI);
    asm.pop_r(RSI);
}

fn encode_memory_copy(asm: &mut Asm, ctx: &Ctx, inst: &crate::Inst) -> Result<(), Unsupported> {
    let len = ctx.read(asm, inst.src[2], RCX);
    asm.mov_rr(RCX, len, false);
    let dst = ctx.read(asm, inst.src[0], RAX);
    asm.mov_rr(RAX, dst, false);
    let src = ctx.read(asm, inst.src[1], R11);
    asm.mov_rr(R11, src, false);
    // Both ranges are checked before either address gets the base added.
    for reg in [RAX, R11] {
        asm.mov_rr(RDX, reg, true);
        asm.alu(0x01, RDX, RCX, true);
        asm.cmp_reg_mem(RDX, R15, 8, true);
        let ok = asm.label();
        asm.jcc_label(0x6, ok);
        trap(asm, TRAP_BOUNDS, ctx.trap);
        asm.place(ok);
    }
    asm.load_mem(RDX, R15, 0, true);
    asm.alu(0x01, RAX, RDX, true);
    asm.alu(0x01, R11, RDX, true);
    copy_bytes(asm);
    Ok(())
}

fn encode_memory_fill(asm: &mut Asm, ctx: &Ctx, inst: &crate::Inst) -> Result<(), Unsupported> {
    let len = ctx.read(asm, inst.src[2], RCX);
    asm.mov_rr(RCX, len, false);
    let dst = ctx.read(asm, inst.src[0], RAX);
    asm.mov_rr(RAX, dst, false);
    asm.mov_rr(RDX, RAX, true);
    asm.alu(0x01, RDX, RCX, true);
    asm.cmp_reg_mem(RDX, R15, 8, true);
    let ok = asm.label();
    asm.jcc_label(0x6, ok);
    trap(asm, TRAP_BOUNDS, ctx.trap);
    asm.place(ok);
    asm.load_mem(RDX, R15, 0, true);
    asm.alu(0x01, RAX, RDX, true);
    let val = ctx.read(asm, inst.src[1], R11);
    asm.mov_rr(RDX, val, false);
    // `rdi` may hold a live value: save it around the fill.
    asm.push_r(RDI);
    asm.mov_rr(RDI, RAX, true);
    asm.mov_rr(RAX, RDX, false);
    asm.rep_stosb();
    asm.pop_r(RDI);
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
    if inst.dst.len() > RESULT_REGS.len() {
        return Err(Unsupported::new("a call with more than six results"));
    }
    let (locs, _) = classify(inst.src.iter().map(|v| ctx.is_float(*v)));
    let mut pushed = 0usize;
    for (v, loc) in inst.src.iter().zip(&locs).rev() {
        if matches!(loc, ArgLoc::Stack(_)) {
            if ctx.is_float(*v) {
                ctx.read_float(asm, *v, XMM_A);
                asm.movq_gpr_xmm(RAX, XMM_A);
                asm.push_r(RAX);
            } else {
                let x = ctx.read(asm, *v, RAX);
                asm.push_r(x);
            }
            pushed += 1;
        }
    }
    let mut moves = Vec::new();
    for (v, loc) in inst.src.iter().zip(&locs) {
        match loc {
            ArgLoc::Float(k) => ctx.read_float(asm, *v, *k as u8),
            ArgLoc::Int(k) => {
                if let Loc::Reg(x) = ctx.loc(*v) {
                    moves.push((INT_ARGS[*k], x, ctx.wide(*v)));
                }
            }
            ArgLoc::Stack(_) => {}
        }
    }
    parallel_move(asm, moves);
    for (v, loc) in inst.src.iter().zip(&locs) {
        if let (ArgLoc::Int(k), Loc::Slot(off)) = (loc, ctx.loc(*v)) {
            asm.load_mem(INT_ARGS[*k], RBP, off, ctx.wide(*v));
        }
    }
    let at = asm.call();
    asm.calls.push((at, index));
    // A callee that trapped returns normally with the trap code set; leaving
    // here keeps the caller from reading results that were never produced.
    trap_check(asm, ctx.trap);
    // One integer result is already in `rax`: it goes straight to its home.
    if let [only] = inst.dst[..]
        && ctx.is_int(only)
    {
        ctx.write(asm, only, RAX);
        asm.add_rsp(8 * pushed as u32);
        return Ok(());
    }
    // Results arrive in registers shared with regular code, so they go through
    // the stack: no parallel move can clobber one on the way to a home.
    for i in (0..inst.dst.len()).rev() {
        if ctx.is_float(inst.dst[i]) {
            asm.movq_gpr_xmm(RAX, FLOAT_RESULT_REGS[i]);
            asm.push_r(RAX);
        } else {
            asm.push_r(RESULT_REGS[i]);
        }
    }
    write_results(asm, ctx, &inst.dst);
    asm.add_rsp(8 * (inst.dst.len() + pushed) as u32);
    Ok(())
}

/// Calls the external (System V) function whose address is in `target`, with
/// `rsp` a multiple of 16 immediately before the `call` as the platform ABI
/// requires (D84), and puts `rsp` back afterwards. Generated code does not keep
/// its stack aligned (frames, saved registers and pushed arguments change it by
/// multiples of 8, and the external entry says nothing about the host's
/// alignment), so the alignment is made here, at the only places that need it.
///
/// The old `rsp` is stored in a slot of the aligned stack, which sits above the
/// return address and so belongs to this frame, and is reloaded after the call.
/// `rax` is free here (an external call takes no argument in it) and carries the
/// callee's result out; the callee's arguments must already be in registers,
/// because the stack moves.
fn call_external(asm: &mut Asm, target: u8) {
    debug_assert!(target != RAX && target != RSP);
    asm.mov_rr(RAX, RSP, true);
    asm.alu_imm8(4, RSP, -16, true); // and rsp, -16
    asm.sub_rsp(16); // room for the old rsp, and `rsp` stays a multiple of 16
    asm.store_mem(RAX, RSP, 0, true);
    asm.call_reg(target);
    asm.load_mem(RSP, RSP, 0, true);
}

/// An imported function: the instance goes in `rdi` and the arguments in the
/// next registers, so a host written in Rust or C can be called directly. The
/// table of host function addresses sits in instance word 6 (D51).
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
    // The host is compiled with the platform's ABI, which keeps only the
    // callee-saved registers. Five of the allocatable ones are caller-saved,
    // so a value of ours that lives across the call has to be saved here.
    let saved = [RSI, RDI, R8, R9, 10];
    for r in saved {
        asm.push_r(r);
    }
    // The arguments go through the stack, so filling an argument register
    // cannot destroy a value that another argument still has to read.
    for v in inst.src.iter().rev() {
        let x = ctx.read(asm, *v, RAX);
        asm.push_r(x);
    }
    for arg in HOST_ARGS.iter().take(inst.src.len()) {
        asm.pop_r(*arg);
    }
    asm.mov_rr(RDI, R15, true);
    asm.load_mem(R11, R15, HOST_TABLE, true);
    asm.load_mem(R11, R11, 8 * index as i32, true);
    call_external(asm, R11);
    for r in saved.iter().rev() {
        asm.pop_r(*r);
    }
    if let Some(dst) = inst.dst.first() {
        ctx.write(asm, *dst, RAX);
    }
    Ok(())
}

/// Moves results from the stack into their homes. They never go straight to a
/// register, because the results share registers with the code around them.
fn write_results(asm: &mut Asm, ctx: &Ctx, dst: &[Reg]) {
    for (i, dst) in dst.iter().enumerate() {
        asm.load_mem(RAX, RSP, 8 * i as i32, true);
        if ctx.is_float(*dst) {
            asm.movq_xmm_gpr(XMM_A, RAX);
            ctx.write_float(asm, *dst, XMM_A);
        } else {
            ctx.write(asm, *dst, RAX);
        }
    }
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
    // The table holds external entries, so the call goes through the callee's
    // thunk with the stack-based convention.
    for v in args.iter().rev() {
        if ctx.is_float(*v) {
            ctx.read_float(asm, *v, XMM_A);
            asm.movq_gpr_xmm(RAX, XMM_A);
            asm.push_r(RAX);
        } else {
            let x = ctx.read(asm, *v, RAX);
            asm.push_r(x);
        }
    }
    let i = ctx.read(asm, index[0], RAX);
    asm.mov_rr(RAX, i, false);
    // The index picks a 16-byte entry; both the index and the signature are
    // checked before the call.
    asm.cmp_reg_mem(RAX, R15, TABLE_LEN, false);
    let inside = asm.label();
    asm.jcc_label(0x2, inside);
    trap(asm, TRAP_INDIRECT, ctx.trap);
    asm.place(inside);
    asm.shift_imm(4, RAX, 4, false);
    asm.load_mem(RCX, R15, TABLE, true);
    asm.alu(0x01, RCX, RAX, true);
    asm.load_mem(RDX, RCX, 0, false);
    asm.alu_imm32(7, RDX, ty as i32, false);
    let right = asm.label();
    asm.jcc_label(0x4, right);
    trap(asm, TRAP_INDIRECT_TYPE, ctx.trap);
    asm.place(right);
    asm.load_mem(R11, RCX, 8, true);
    asm.call_reg(R11);
    trap_check(asm, ctx.trap);
    for i in (0..inst.dst.len()).rev() {
        if ctx.is_float(inst.dst[i]) {
            asm.movq_gpr_xmm(RAX, FLOAT_RESULT_REGS[i]);
            asm.push_r(RAX);
        } else {
            asm.push_r(RESULT_REGS[i]);
        }
    }
    write_results(asm, ctx, &inst.dst);
    asm.add_rsp(8 * (args.len() + inst.dst.len()) as u32);
    Ok(())
}

fn epilogue(asm: &mut Asm, ctx: &Ctx) {
    asm.reset_rsp((ctx.saved.len() * 8) as u32);
    for r in ctx.saved.iter().rev() {
        asm.pop_r(*r);
    }
    asm.pop_r(RBP);
    asm.ret();
}

fn encode_term(
    asm: &mut Asm,
    ctx: &Ctx,
    fun: &Function,
    term: &Terminator,
    (labels, fwd): (&[u32], &[u32]),
    (this, fused): (usize, Option<u8>),
) -> Result<(), Unsupported> {
    // A jump to the block that follows is not emitted.
    let next = this as u32 + 1;
    match term {
        Terminator::Fall(target) => {
            if *target != next && fwd[*target as usize] != next {
                asm.jmp_label(labels[fwd[*target as usize] as usize]);
            }
        }
        Terminator::Br { target, args } => {
            pass_args(asm, ctx, fun, args, *target)?;
            if *target != next && fwd[*target as usize] != next {
                asm.jmp_label(labels[fwd[*target as usize] as usize]);
            }
        }
        Terminator::BrIf {
            cond,
            target,
            args,
            other,
        } => {
            let cc = match fused {
                // The comparison and the branch are one `cmp` + `jcc`.
                Some(cc) => cc,
                None => {
                    let c = ctx.read(asm, *cond, RAX);
                    asm.test_rr(c, c, false);
                    0x5
                }
            };
            if args.is_empty() && (*other == next || fwd[*other as usize] == next) {
                // The false side falls through.
                asm.jcc_label(cc, labels[fwd[*target as usize] as usize]);
            } else {
                asm.jcc_label(cc ^ 1, labels[fwd[*other as usize] as usize]);
                pass_args(asm, ctx, fun, args, *target)?;
                if *target != next && fwd[*target as usize] != next {
                    asm.jmp_label(labels[fwd[*target as usize] as usize]);
                }
            }
        }
        Terminator::BrTable {
            index,
            targets,
            default,
            args,
        } => {
            let x = ctx.read(asm, *index, RAX);
            if x != RAX {
                asm.mov_rr(RAX, x, false);
            }
            let mut arms: Vec<u32> = Vec::new();
            for i in 0..targets.len() {
                arms.push(asm.label());
                asm.mov_imm(R11, i as i64, false);
                asm.alu(0x39, RAX, R11, false);
                asm.jcc_label(0x4, arms[i]);
            }
            let fallback = asm.label();
            asm.jmp_label(fallback);
            for (i, target) in targets.iter().enumerate() {
                asm.place(arms[i]);
                pass_args(asm, ctx, fun, args, *target)?;
                asm.jmp_label(labels[fwd[*target as usize] as usize]);
            }
            asm.place(fallback);
            pass_args(asm, ctx, fun, args, *default)?;
            asm.jmp_label(labels[fwd[*default as usize] as usize]);
        }
        Terminator::Return(args) => {
            if args.len() > RESULT_REGS.len() {
                return Err(Unsupported::new("more than six results"));
            }
            if let [only] = args[..]
                && ctx.is_int(only)
            {
                let x = ctx.read(asm, only, RAX);
                if x != RAX {
                    asm.mov_rr(RAX, x, ctx.wide(only));
                }
                epilogue(asm, ctx);
                return Ok(());
            }
            for v in args {
                if ctx.is_float(*v) {
                    ctx.read_float(asm, *v, XMM_A);
                    asm.movq_gpr_xmm(RAX, XMM_A);
                    asm.push_r(RAX);
                } else {
                    let x = ctx.read(asm, *v, RAX);
                    asm.push_r(x);
                }
            }
            for i in (0..args.len()).rev() {
                if ctx.is_float(args[i]) {
                    asm.pop_r(RAX);
                    asm.movq_xmm_gpr(FLOAT_RESULT_REGS[i], RAX);
                } else {
                    asm.pop_r(RESULT_REGS[i]);
                }
            }
            epilogue(asm, ctx);
        }
        Terminator::Unreachable => trap(asm, TRAP_UNREACHABLE, ctx.trap),
    }
    Ok(())
}

/// Copies integer arguments into the parameters without the detour through
/// the stack, when no destination is also a source of another copy that would
/// run after it: stores to spill slots first, then one parallel move among the
/// registers, then loads from spill slots. Returns false (having emitted
/// nothing) when the shape needs the stack.
fn direct_args(asm: &mut Asm, ctx: &Ctx, params: &[Reg], args: &[Reg]) -> bool {
    if args.iter().chain(params).any(|r| ctx.is_float(*r)) {
        return false;
    }
    let pairs: Vec<(Loc, Loc, bool)> = params
        .iter()
        .zip(args)
        .map(|(p, a)| (ctx.loc(*p), ctx.loc(*a), ctx.wide(*p)))
        .filter(|(d, s, _)| d != s)
        .collect();
    // A destination slot that another argument reads would be overwritten first.
    for (i, (d, _, _)) in pairs.iter().enumerate() {
        if matches!(d, Loc::Slot(_))
            && pairs
                .iter()
                .enumerate()
                .any(|(j, (_, s, _))| j != i && s == d)
        {
            return false;
        }
    }
    for (d, s, wide) in &pairs {
        if let Loc::Slot(off) = d {
            let x = match s {
                Loc::Reg(x) => *x,
                Loc::Slot(from) => {
                    asm.load_mem(RAX, RBP, *from, *wide);
                    RAX
                }
            };
            asm.store_mem(x, RBP, *off, *wide);
        }
    }
    let moves: Vec<(u8, u8, bool)> = pairs
        .iter()
        .filter_map(|(d, s, wide)| match (d, s) {
            (Loc::Reg(d), Loc::Reg(s)) => Some((*d, *s, *wide)),
            _ => None,
        })
        .collect();
    parallel_move(asm, moves);
    for (d, s, wide) in &pairs {
        if let (Loc::Reg(d), Loc::Slot(from)) = (d, s) {
            asm.load_mem(*d, RBP, *from, *wide);
        }
    }
    true
}

/// Moves values into a block's parameters through the stack, which avoids
/// every cycle a register-to-register shuffle would need. A jump to the label
/// follows, since the pass is emitted out of line for `br_if` and `br_table`.
fn pass_args(
    asm: &mut Asm,
    ctx: &Ctx,
    fun: &Function,
    args: &[Reg],
    target: u32,
) -> Result<(), Unsupported> {
    let params = &fun.blocks[target as usize].params;
    debug_assert_eq!(params.len(), args.len());
    if direct_args(asm, ctx, params, args) {
        return Ok(());
    }
    for v in args {
        if ctx.is_float(*v) {
            ctx.read_float(asm, *v, XMM_A);
            asm.movq_gpr_xmm(RAX, XMM_A);
            asm.push_r(RAX);
        } else {
            let x = ctx.read(asm, *v, RAX);
            asm.push_r(x);
        }
    }
    for i in (0..args.len()).rev() {
        asm.pop_r(RAX);
        if ctx.is_float(params[i]) {
            asm.movq_xmm_gpr(XMM_A, RAX);
            ctx.write_float(asm, params[i], XMM_A);
        } else {
            ctx.write(asm, params[i], RAX);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_a_prologue_and_epilogue() {
        let mut asm = Asm::new();
        asm.push_r(RBP);
        asm.mov_rr(RBP, RSP, true);
        asm.reset_rsp(16);
        asm.pop_r(RBP);
        asm.ret();
        assert_eq!(
            asm.text,
            [0x55, 0x48, 0x89, 0xE5, 0x48, 0x8D, 0x65, 0xF0, 0x5D, 0xC3]
        );
    }

    #[test]
    fn encodes_mov_immediate() {
        let mut asm = Asm::new();
        asm.mov_imm(RAX, 42, true);
        assert_eq!(asm.text, [0x48, 0xB8, 0x2A, 0, 0, 0, 0, 0, 0, 0]);
        let mut asm = Asm::new();
        asm.mov_imm(RAX, -1, false);
        assert_eq!(asm.text, [0xB8, 0xFF, 0xFF, 0xFF, 0xFF]);
    }

    #[test]
    fn encodes_register_arithmetic() {
        let mut asm = Asm::new();
        asm.mov_rr(RAX, R11, true);
        assert_eq!(asm.text, [0x4C, 0x89, 0xD8]);
        let mut asm = Asm::new();
        asm.alu(0x01, RAX, R11, true);
        assert_eq!(asm.text, [0x4C, 0x01, 0xD8]);
    }

    #[test]
    fn encodes_a_comparison() {
        let mut asm = Asm::new();
        asm.alu(0x39, RAX, R11, true);
        asm.setcc(0xC);
        asm.movzx_al(RAX);
        assert_eq!(
            asm.text,
            [0x4C, 0x39, 0xD8, 0x0F, 0x9C, 0xC0, 0x0F, 0xB6, 0xC0]
        );
    }

    #[test]
    fn resolves_a_label_fixup() {
        let mut asm = Asm::new();
        let l = asm.label();
        asm.jmp_label(l);
        asm.place(l);
        asm.ret();
        asm.resolve();
        assert_eq!(asm.text, [0xE9, 0x00, 0x00, 0x00, 0x00, 0xC3]);
    }

    #[test]
    fn a_memory_operand_uses_a_sib_byte_for_rsp() {
        let mut asm = Asm::new();
        asm.load_mem(RAX, RSP, 8, true);
        assert_eq!(asm.text, [0x48, 0x8B, 0x84, 0x24, 8, 0, 0, 0]);
    }
}

#[cfg(test)]
mod convention_tests {
    use super::*;

    /// Runs the register `mov`s `parallel_move` emitted on a register file:
    /// `[REX] 89 /r`, with the 32-bit form clearing the upper half.
    fn run(bytes: &[u8], regs: &mut [u64; 16]) {
        let mut i = 0;
        while i < bytes.len() {
            let (mut w, mut r, mut b) = (false, 0usize, 0usize);
            if bytes[i] & 0xF0 == 0x40 {
                w = bytes[i] & 8 != 0;
                r = ((bytes[i] >> 2) & 1) as usize * 8;
                b = (bytes[i] & 1) as usize * 8;
                i += 1;
            }
            assert_eq!(bytes[i], 0x89, "only register movs are expected");
            let modrm = bytes[i + 1];
            assert_eq!(modrm >> 6, 3, "register to register");
            let src = ((modrm >> 3) & 7) as usize + r;
            let dst = (modrm & 7) as usize + b;
            regs[dst] = if w {
                regs[src]
            } else {
                regs[src] & 0xFFFF_FFFF
            };
            i += 2;
        }
    }

    #[test]
    fn a_parallel_move_behaves_as_if_all_moves_happen_at_once() {
        // The destinations are the registers that are both argument registers
        // and homes; the sources add `rbx`, which is only ever a source. Every
        // mapping, in both widths, covers swaps, rotations, fan-out and no-ops.
        let dsts = [RDI, RSI, R8, R9];
        let pool = [RDI, RSI, R8, R9, 3u8];
        let mut cases = 0;
        for wide in [true, false] {
            for code in 0..pool.len().pow(dsts.len() as u32) {
                let mut c = code;
                let moves: Vec<(u8, u8, bool)> = dsts
                    .iter()
                    .map(|d| {
                        let s = pool[c % pool.len()];
                        c /= pool.len();
                        (*d, s, wide)
                    })
                    .collect();
                let mut file = [0u64; 16];
                for (i, r) in file.iter_mut().enumerate() {
                    *r = 0x1_0000_0000 + 0x1000 + i as u64;
                }
                let before = file;
                let mut asm = Asm::new();
                parallel_move(&mut asm, moves.clone());
                run(&asm.text, &mut file);
                for (d, s, _) in &moves {
                    let want = if wide {
                        before[*s as usize]
                    } else {
                        before[*s as usize] & 0xFFFF_FFFF
                    };
                    assert_eq!(file[*d as usize], want, "{moves:?}");
                }
                // Nothing but the destinations and the cycle breaker changed.
                for r in 0..16u8 {
                    if !dsts.contains(&r) && r != R11 {
                        assert_eq!(file[r as usize], before[r as usize], "{moves:?}");
                    }
                }
                cases += 1;
            }
        }
        assert_eq!(cases, 1250);
    }

    #[test]
    fn the_registers_a_system_v_host_may_clobber_are_exactly_the_saved_ones() {
        // The System V caller-saved integer registers, by number.
        let sysv_caller_saved = [0u8, 1, 2, 6, 7, 8, 9, 10, 11];
        let mut want: Vec<u8> = INT_MAP[..CALLEE_SAVED]
            .iter()
            .copied()
            .filter(|r| sysv_caller_saved.contains(r))
            .collect();
        want.sort_unstable();
        let mut have = SYSV_CLOBBERED_CALLEE_SAVED.to_vec();
        have.sort_unstable();
        assert_eq!(
            have, want,
            "INT_MAP changed: update the external-call saves"
        );
    }

    #[test]
    fn arguments_are_classified_by_register_class_and_overflow_in_order() {
        // 7 integers and 7 floats: the seventh of each goes on the stack, in
        // parameter order across both classes.
        let kinds: Vec<bool> = (0..14).map(|i| i % 2 == 1).collect();
        let (locs, stack) = classify(kinds.iter().copied());
        assert_eq!(stack, 2);
        assert_eq!(locs[0], ArgLoc::Int(0));
        assert_eq!(locs[1], ArgLoc::Float(0));
        assert_eq!(locs[10], ArgLoc::Int(5));
        assert_eq!(locs[11], ArgLoc::Float(5));
        assert_eq!(locs[12], ArgLoc::Stack(0));
        assert_eq!(locs[13], ArgLoc::Stack(1));
    }
}
