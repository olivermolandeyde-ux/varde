// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! D41: an x86-64 emulator for the subset the encoder emits.
//!
//! It lives in the tests, is written against the manual rather than against
//! the encoder, and refuses anything it does not know. Together with the
//! instruction-byte tests it is how x86-64 is proven on an ARM64 machine.
//! The instance table stands in for `r15`: word 0 is the memory base, word 1
//! its size, word 2 the stack limit, word 3 the trap code, words 4 and 5 the
//! indirect-call table and its length, so the globals start at word 6.

use varde_aot::x86_64::Code;

pub const SENTINEL: u64 = 0xDEAD_BEEF_DEAD_BEEF;
pub const STACK: usize = 1 << 16;

#[derive(Clone, Copy, Default)]
struct Rex {
    w: bool,
    r: u8,
    b: u8,
}

impl Rex {
    fn from(byte: u8) -> Rex {
        Rex {
            w: byte & 8 != 0,
            r: ((byte >> 2) & 1) * 8,
            b: (byte & 1) * 8,
        }
    }
}

#[derive(Clone, Copy)]
enum Mem {
    Stack(u64),
    Instance(u64),
    /// `r11` holds an address the encoder bounds-checked against the memory.
    Linear(u64),
}

#[derive(Clone, Copy)]
enum Operand {
    Reg(u8),
    Mem(Mem),
}

#[derive(PartialEq)]
enum Step {
    Next,
    Done,
}

/// A host function the emulator can call: the instance words, the linear
/// memory, and the five argument slots from `rsi`/`rdx`/`rcx`/`r8`/`r9`.
pub type HostFn = fn(&mut [u64], &mut Vec<u8>, &[u64]) -> u64;

/// The general-purpose registers System V AMD64 lets a callee overwrite (other
/// than `rax`, which carries the result): `rcx`, `rdx`, `rsi`, `rdi`, `r8`-`r11`.
pub const SYSV_CALLER_SAVED: [usize; 8] = [1, 2, 6, 7, 8, 9, 10, 11];

thread_local! {
    /// `rsp` immediately before each call that left the generated code, on this
    /// thread, since the last `take_external_calls`.
    static EXTERNAL_CALLS: std::cell::RefCell<Vec<u64>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Returns and clears the logged `rsp` values of the external calls so far.
pub fn take_external_calls() -> Vec<u64> {
    EXTERNAL_CALLS.with(|log| std::mem::take(&mut *log.borrow_mut()))
}

/// The pattern a host call leaves in the registers it may clobber.
pub const CLOBBER: u64 = 0xBAD0_C10B_0000_0000;

/// Addresses at or above this one are host functions, not generated code.
pub const HOST_BASE: u64 = 0x0100_0000_0000;

struct Emu<'a> {
    r: [u64; 16],
    stack: Vec<u8>,
    memory: Vec<u8>,
    instance: Vec<u64>,
    text: Vec<u8>,
    rip: usize,
    /// The last `cmp a, b` (and `sub`, which sets the same flags).
    flags: (u64, u64, bool),
    /// OF from the last `add`, `sub`, `cmp` or `imul`.
    of: bool,
    /// The direction flag: set by `std`, so string instructions walk down.
    down: bool,
    /// The sixteen SSE registers, as raw bits.
    xmm: [u64; 16],
    /// CF, ZF and PF from the last `ucomisd`; `None` means integer flags.
    fcmp: Option<(bool, bool, bool)>,
    /// The host functions a `call` may reach through the host table.
    hosts: &'a [HostFn],
}

impl Emu<'_> {
    fn byte(&mut self) -> u8 {
        let b = self.text[self.rip];
        self.rip += 1;
        b
    }

    fn word(&mut self) -> u32 {
        let mut v = 0u32;
        for i in 0..4 {
            v |= (self.byte() as u32) << (8 * i);
        }
        v
    }

    fn imm64(&mut self) -> u64 {
        let mut v = 0u64;
        for i in 0..8 {
            v |= (self.byte() as u64) << (8 * i);
        }
        v
    }

    fn modrm(&mut self, rex: &Rex) -> (u8, Operand) {
        let m = self.byte();
        let md = m >> 6;
        let reg = ((m >> 3) & 7) | rex.r;
        let base = (m & 7) | rex.b;
        if md == 3 {
            return (reg, Operand::Reg(base));
        }
        assert!(md == 1 || md == 2, "unexpected memory form {md}");
        if base & 7 == 4 {
            let sib = self.byte();
            assert_eq!(sib, 0x24, "only a [base] SIB byte is emitted");
        }
        let disp = if md == 1 {
            self.byte() as i8 as i64 as u64
        } else {
            self.word() as i32 as i64 as u64
        };
        if base == 15 {
            return (reg, Operand::Mem(Mem::Instance(disp)));
        }
        let addr = self.r[base as usize].wrapping_add(disp);
        // The encoder only uses [rbp+..] and [rsp+..] for the frame, [r15+..]
        // for the instance, and r11/rax for bounds-checked memory addresses.
        if base == 4 || base == 5 {
            return (reg, Operand::Mem(Mem::Stack(addr)));
        }
        (reg, Operand::Mem(Mem::Linear(addr)))
    }

    fn mask(w: bool) -> u64 {
        if w { u64::MAX } else { 0xFFFF_FFFF }
    }

    fn set(&mut self, n: u8, v: u64, w: bool) {
        self.r[n as usize] = v & Self::mask(w);
    }

    fn read(&self, o: Operand, w: bool) -> u64 {
        self.read_bytes(o, if w { 8 } else { 4 })
    }

    fn read_bytes(&self, o: Operand, bytes: usize) -> u64 {
        match o {
            Operand::Reg(n) => {
                self.r[n as usize]
                    & (if bytes == 8 {
                        u64::MAX
                    } else {
                        (1u64 << (8 * bytes)) - 1
                    })
            }
            Operand::Mem(Mem::Stack(addr)) => {
                let mut v = 0u64;
                for i in 0..bytes {
                    let at = addr as usize + i;
                    assert!(at < self.stack.len(), "stack read outside the frame");
                    v |= (self.stack[at] as u64) << (8 * i);
                }
                v
            }
            Operand::Mem(Mem::Linear(addr)) => {
                let mut v = 0u64;
                for i in 0..bytes {
                    let at = addr as usize + i;
                    assert!(at < self.memory.len(), "memory read past the end");
                    v |= (self.memory[at] as u64) << (8 * i);
                }
                v
            }
            Operand::Mem(Mem::Instance(disp)) => {
                let i = (disp / 8) as usize;
                self.instance[i]
            }
        }
    }

    /// Reads an SSE operand: a register gives its bits, memory eight bytes.
    fn xmm_bits(&mut self, o: Operand) -> u64 {
        match o {
            Operand::Reg(n) => self.xmm[n as usize],
            _ => self.read(o, true),
        }
    }

    fn write(&mut self, o: Operand, v: u64, w: bool) {
        self.write_bytes(o, v, if w { 8 } else { 4 })
    }

    fn write_bytes(&mut self, o: Operand, v: u64, bytes: usize) {
        match o {
            Operand::Reg(n) => {
                let m = if bytes == 8 {
                    u64::MAX
                } else {
                    (1u64 << (8 * bytes)) - 1
                };
                self.r[n as usize] = v & m;
            }
            Operand::Mem(Mem::Stack(addr)) => {
                for i in 0..bytes {
                    let at = addr as usize + i;
                    assert!(at < self.stack.len(), "stack write outside the frame");
                    self.stack[at] = (v >> (8 * i)) as u8;
                }
            }
            Operand::Mem(Mem::Linear(addr)) => {
                for i in 0..bytes {
                    let at = addr as usize + i;
                    assert!(at < self.memory.len(), "memory write past the end");
                    self.memory[at] = (v >> (8 * i)) as u8;
                }
            }
            Operand::Mem(Mem::Instance(disp)) => {
                let i = (disp / 8) as usize;
                self.instance[i] = v;
            }
        }
    }

    fn sign_extend(v: u64, bytes: usize) -> u64 {
        match bytes {
            1 => v as u8 as i8 as i64 as u64,
            2 => v as u16 as i16 as i64 as u64,
            _ => v as u32 as i32 as i64 as u64,
        }
    }

    fn shift(&self, ext: u8, a: u64, n: u32, w: bool) -> Result<u64, String> {
        let m = Self::mask(w);
        // The hardware masks the count to five bits for a 32-bit operand and
        // to six for a 64-bit one, and a rotation never leaves the width.
        let n = n & if w { 63 } else { 31 };
        Ok(match ext {
            4 => a.wrapping_shl(n) & m,
            5 => (a & m) >> n,
            7 => {
                let v = if w { a as i64 } else { a as u32 as i32 as i64 };
                (v >> n) as u64 & m
            }
            0 => {
                if w {
                    a.rotate_left(n)
                } else {
                    (a as u32).rotate_left(n) as u64
                }
            }
            1 => {
                if w {
                    a.rotate_right(n)
                } else {
                    (a as u32).rotate_right(n) as u64
                }
            }
            other => return Err(format!("shift /{other}")),
        })
    }

    fn push(&mut self, v: u64) {
        self.r[4] = self.r[4].wrapping_sub(8);
        self.write(Operand::Mem(Mem::Stack(self.r[4])), v, true);
    }

    fn pop(&mut self) -> u64 {
        let v = self.read(Operand::Mem(Mem::Stack(self.r[4])), true);
        self.r[4] = self.r[4].wrapping_add(8);
        v
    }

    /// Runs a host function and leaves its result in `rax`.
    fn host_call(&mut self, index: u64) -> Result<(), String> {
        // System V AMD64: `rsp` is a multiple of 16 immediately before a `call`,
        // so once the return address is pushed it is 8 modulo 16. The emulator
        // checks this itself, for every call that leaves the generated code, and
        // fails the run instead of letting a host with aligned SSE stack stores
        // fault on real hardware (D84). The value is also logged so a test can
        // tell that calls were checked at all.
        let before_call = self.r[4].wrapping_add(8);
        EXTERNAL_CALLS.with(|log| log.borrow_mut().push(before_call));
        if !before_call.is_multiple_of(16) {
            return Err(format!(
                "external call with a misaligned stack: rsp before the call is {before_call:#x} (not a multiple of 16)"
            ));
        }
        let host = *self
            .hosts
            .get(index as usize)
            .ok_or_else(|| format!("no host function {index}"))?;
        let args = [self.r[6], self.r[2], self.r[1], self.r[8], self.r[9]];
        let v = host(&mut self.instance, &mut self.memory, &args);
        // The host is an ordinary System V function, so it may overwrite every
        // register the platform ABI calls caller-saved: rax (the result),
        // rcx, rdx, rsi, rdi, r8-r11 and all of the SSE registers. Only
        // rbx, rbp, rsp and r12-r15 come back intact. The emulator makes the
        // clobbering real so that no test passes because a host happened to
        // leave a register alone.
        for reg in SYSV_CALLER_SAVED {
            self.r[reg] = CLOBBER ^ reg as u64;
        }
        for (i, x) in self.xmm.iter_mut().enumerate() {
            *x = CLOBBER ^ (0x100 + i as u64);
        }
        self.r[0] = v;
        Ok(())
    }

    /// Integer flags; an SSE comparison's flags no longer apply.
    fn set_flags(&mut self, a: u64, b: u64, w: bool) {
        self.fcmp = None;
        self.flags = (a, b, w);
        self.of = Self::sub_overflows(a, b, w);
    }

    fn sub_overflows(a: u64, b: u64, w: bool) -> bool {
        if w {
            (a as i64).checked_sub(b as i64).is_none()
        } else {
            (a as u32 as i32).checked_sub(b as u32 as i32).is_none()
        }
    }

    fn mul_overflows(a: u64, b: u64, w: bool) -> bool {
        if w {
            (a as i64).checked_mul(b as i64).is_none()
        } else {
            (a as u32 as i32).checked_mul(b as u32 as i32).is_none()
        }
    }

    fn add_overflows(a: u64, b: u64, w: bool) -> bool {
        if w {
            (a as i64).checked_add(b as i64).is_none()
        } else {
            (a as u32 as i32).checked_add(b as u32 as i32).is_none()
        }
    }

    fn condition(&self, cc: u8) -> bool {
        match cc {
            0x0 => return self.of,
            0x1 => return !self.of,
            _ => {}
        }
        if let Some((cf, zf, pf)) = self.fcmp {
            return match cc {
                0x4 => zf,
                0x5 => !zf,
                0x2 | 0xC => cf,
                0x3 | 0xD => !cf,
                0x6 | 0xE => cf || zf,
                0x7 | 0xF => !cf && !zf,
                0xA => pf,
                0xB => !pf,
                _ => unreachable!("condition code {cc:#x}"),
            };
        }
        let (a, b, w) = self.flags;
        let (a, b) = (a & Self::mask(w), b & Self::mask(w));
        let signed = |v: u64| {
            if w { v as i64 } else { v as u32 as i32 as i64 }
        };
        match cc {
            0x4 => a == b,
            0x5 => a != b,
            0x2 => a < b,
            0x3 => a >= b,
            0x6 => a <= b,
            0x7 => a > b,
            0xC => signed(a) < signed(b),
            0xD => signed(a) >= signed(b),
            0x8 => signed(a) < 0,
            0x9 => signed(a) >= 0,
            0xE => signed(a) <= signed(b),
            0xF => signed(a) > signed(b),
            _ => unreachable!("condition code {cc:#x}"),
        }
    }

    fn alu(&mut self, op: u8, a: u64, b: u64, w: bool) -> u64 {
        let m = Self::mask(w);
        let (a, b) = (a & m, b & m);
        self.of = match op {
            0x01 => Self::add_overflows(a, b, w),
            0x29 | 0x39 => Self::sub_overflows(a, b, w),
            _ => false,
        };
        match op {
            0x01 => a.wrapping_add(b) & m,
            0x29 | 0x39 => a.wrapping_sub(b) & m,
            0x21 => a & b,
            0x09 => a | b,
            0x31 => a ^ b,
            _ => unreachable!("alu {op:#x}"),
        }
    }

    fn div(&mut self, divisor: u64, signed: bool, w: bool) -> Result<(), String> {
        if divisor == 0 {
            return Err("integer divide by zero".into());
        }
        if signed {
            let n: i128 = if w {
                ((self.r[2] as i128) << 64) | (self.r[0] as i128 & 0xFFFF_FFFF_FFFF_FFFF)
            } else {
                ((self.r[2] as u32 as i32 as i64 as i128) << 32) | (self.r[0] as u32 as i128)
            };
            let d = if w {
                divisor as i64 as i128
            } else {
                divisor as u32 as i32 as i128
            };
            self.r[0] = (n / d) as u64 & Self::mask(w);
            self.r[2] = (n % d) as u64 & Self::mask(w);
        } else {
            let n: u128 = if w {
                ((self.r[2] as u128) << 64) | self.r[0] as u128
            } else {
                (((self.r[2] as u32 as u128) << 32) | self.r[0] as u32 as u128) & 0xFFFF_FFFF
            };
            let d = if w {
                divisor as u128
            } else {
                divisor as u32 as u128
            };
            self.r[0] = (n / d) as u64 & Self::mask(w);
            self.r[2] = (n % d) as u64 & Self::mask(w);
        }
        Ok(())
    }

    fn exec(&mut self) -> Result<Step, String> {
        let mut first = self.byte();
        let mut size16 = false;
        let mut f2 = false;
        let mut f3 = false;
        while matches!(first, 0x66 | 0xF2 | 0xF3) {
            match first {
                0x66 => size16 = true,
                0xF2 => f2 = true,
                _ => f3 = true,
            }
            first = self.byte();
        }
        let mut rex = Rex::default();
        let mut op = first;
        if (0x40..=0x4F).contains(&first) {
            rex = Rex::from(first);
            op = self.byte();
        }
        if op == 0x0F {
            let second = self.byte();
            match second {
                0xAF => {
                    let (reg, rm) = self.modrm(&rex);
                    let v = self.read(rm, rex.w);
                    let a = self.r[reg as usize];
                    self.of = Self::mul_overflows(a, v, rex.w);
                    self.set(reg, a.wrapping_mul(v), rex.w);
                    return Ok(Step::Next);
                }
                0xBC | 0xBD => {
                    // bsf/bsr leave the destination alone when the source is
                    // zero and say so through ZF.
                    let (reg, rm) = self.modrm(&rex);
                    let v = self.read(rm, rex.w);
                    if v != 0 {
                        let n = if second == 0xBC {
                            v.trailing_zeros() as u64
                        } else if rex.w {
                            63 - v.leading_zeros() as u64
                        } else {
                            31 - (v as u32).leading_zeros() as u64
                        };
                        self.set(reg, n, rex.w);
                    }
                    self.set_flags(v, 0, rex.w);
                    return Ok(Step::Next);
                }
                0xB8 if f3 => {
                    // popcnt
                    let (reg, rm) = self.modrm(&rex);
                    let v = self.read(rm, rex.w);
                    let n = if rex.w {
                        v.count_ones() as u64
                    } else {
                        (v as u32).count_ones() as u64
                    };
                    self.set(reg, n, rex.w);
                    return Ok(Step::Next);
                }
                0xB6 | 0xB7 | 0xBE | 0xBF => {
                    let (reg, rm) = self.modrm(&rex);
                    let bytes = if second == 0xB6 || second == 0xBE {
                        1
                    } else {
                        2
                    };
                    let v = self.read_bytes(rm, bytes);
                    let v = if second == 0xBE || second == 0xBF {
                        Self::sign_extend(v, bytes)
                    } else {
                        v
                    };
                    self.set(reg, v, rex.w);
                    return Ok(Step::Next);
                }
                0x45 => {
                    let (reg, rm) = self.modrm(&rex);
                    if self.condition(0x5) {
                        let v = self.read(rm, rex.w);
                        self.set(reg, v, rex.w);
                    }
                    return Ok(Step::Next);
                }
                0x94 => {
                    let (reg, rm) = self.modrm(&Rex::default());
                    assert!(reg == 0 && matches!(rm, Operand::Reg(0)), "setcc al");
                    self.r[0] = self.condition(0x4) as u64;
                    return Ok(Step::Next);
                }
                0x9C => {
                    let (reg, rm) = self.modrm(&Rex::default());
                    assert!(reg == 0 && matches!(rm, Operand::Reg(0)), "setcc al");
                    self.r[0] = self.condition(0xC) as u64;
                    return Ok(Step::Next);
                }
                0x90 | 0x91 | 0x95 | 0x9D | 0x9E | 0x9F | 0x92 | 0x93 | 0x96 | 0x97 | 0x9A
                | 0x9B => {
                    let cc = second & 0xF;
                    let (reg, rm) = self.modrm(&Rex::default());
                    assert!(reg == 0 && matches!(rm, Operand::Reg(0)), "setcc al");
                    self.r[0] = self.condition(cc) as u64;
                    return Ok(Step::Next);
                }
                0x80..=0x8F => {
                    let rel = self.word() as i32 as i64;
                    if self.condition(second & 0xF) {
                        self.rip = (self.rip as i64 + rel) as usize;
                    }
                    return Ok(Step::Next);
                }
                0x10 | 0x11 if f2 => {
                    let (reg, rm) = self.modrm(&rex);
                    if second == 0x10 {
                        let bits = self.xmm_bits(rm);
                        self.xmm[reg as usize] = bits;
                    } else {
                        let bits = self.xmm[reg as usize];
                        self.write(rm, bits, true);
                    }
                    return Ok(Step::Next);
                }
                0x10 | 0x11 if f3 => {
                    let (reg, rm) = self.modrm(&rex);
                    if second == 0x10 {
                        let bits = self.xmm_bits(rm) & 0xFFFF_FFFF;
                        self.xmm[reg as usize] = bits;
                    } else {
                        let bits = self.xmm[reg as usize] & 0xFFFF_FFFF;
                        match rm {
                            Operand::Reg(n) => self.xmm[n as usize] = bits,
                            _ => self.write_bytes(rm, bits, 4),
                        }
                    }
                    return Ok(Step::Next);
                }
                0x51 if f3 => {
                    let (reg, rm) = self.modrm(&rex);
                    let a = f32::from_bits(self.xmm_bits(rm) as u32);
                    self.xmm[reg as usize] = a.sqrt().to_bits() as u64;
                    return Ok(Step::Next);
                }
                0x58 | 0x59 | 0x5C | 0x5D | 0x5E | 0x5F if f3 => {
                    let (reg, rm) = self.modrm(&rex);
                    let a = f32::from_bits(self.xmm[reg as usize] as u32);
                    let b = f32::from_bits(self.xmm_bits(rm) as u32);
                    let v = match second {
                        0x58 => a + b,
                        0x59 => a * b,
                        0x5C => a - b,
                        0x5D => a.min(b),
                        0x5F => a.max(b),
                        _ => a / b,
                    };
                    self.xmm[reg as usize] = v.to_bits() as u64;
                    return Ok(Step::Next);
                }
                0x51 if f2 => {
                    let (reg, rm) = self.modrm(&rex);
                    let a = f64::from_bits(self.xmm_bits(rm));
                    self.xmm[reg as usize] = a.sqrt().to_bits();
                    return Ok(Step::Next);
                }
                0x58 | 0x59 | 0x5C | 0x5D | 0x5E if f2 => {
                    let (reg, rm) = self.modrm(&rex);
                    let a = f64::from_bits(self.xmm[reg as usize]);
                    let b = f64::from_bits(self.xmm_bits(rm));
                    let v = match second {
                        0x58 => a + b,
                        0x59 => a * b,
                        0x5C => a - b,
                        0x5D => a.min(b),
                        _ => a / b,
                    };
                    self.xmm[reg as usize] = v.to_bits();
                    return Ok(Step::Next);
                }
                0x3A => {
                    let third = self.byte();
                    if third != 0x0A && third != 0x0B {
                        return Err(format!("unknown opcode 0F 3A {third:02X}"));
                    }
                    let (reg, rm) = self.modrm(&rex);
                    let imm = self.byte();
                    if third == 0x0A {
                        let a = f32::from_bits(self.xmm_bits(rm) as u32);
                        let v = match imm & 3 {
                            0 => a.round_ties_even(),
                            1 => a.floor(),
                            2 => a.ceil(),
                            _ => a.trunc(),
                        };
                        self.xmm[reg as usize] = v.to_bits() as u64;
                    } else {
                        let a = f64::from_bits(self.xmm_bits(rm));
                        let v = match imm & 3 {
                            0 => a.round_ties_even(),
                            1 => a.floor(),
                            2 => a.ceil(),
                            _ => a.trunc(),
                        };
                        self.xmm[reg as usize] = v.to_bits();
                    }
                    return Ok(Step::Next);
                }
                0x5A if f3 => {
                    // cvtss2sd: the low single widened to a double.
                    let (reg, rm) = self.modrm(&rex);
                    let a = f32::from_bits(self.xmm_bits(rm) as u32);
                    self.xmm[reg as usize] = (a as f64).to_bits();
                    return Ok(Step::Next);
                }
                0x5A if f2 => {
                    // cvtsd2ss: the double narrowed to a single.
                    let (reg, rm) = self.modrm(&rex);
                    let a = f64::from_bits(self.xmm_bits(rm));
                    self.xmm[reg as usize] = (a as f32).to_bits() as u64;
                    return Ok(Step::Next);
                }
                0x28 if !f2 && !f3 => {
                    // movaps xmm, xmm/m128: only the low 64 bits are modelled.
                    let (reg, rm) = self.modrm(&rex);
                    self.xmm[reg as usize] = self.xmm_bits(rm);
                    return Ok(Step::Next);
                }
                0x54 | 0x56 | 0x57 => {
                    let (reg, rm) = self.modrm(&rex);
                    let a = self.xmm[reg as usize];
                    let b = self.xmm_bits(rm);
                    self.xmm[reg as usize] = match second {
                        0x54 => a & b,
                        0x56 => a | b,
                        _ => a ^ b,
                    };
                    return Ok(Step::Next);
                }
                0x2A if f3 => {
                    let (reg, rm) = self.modrm(&rex);
                    let v = self.read(rm, rex.w);
                    let f = if rex.w {
                        v as i64 as f32
                    } else {
                        v as u32 as i32 as f32
                    };
                    self.xmm[reg as usize] = f.to_bits() as u64;
                    return Ok(Step::Next);
                }
                0x2C | 0x2D if f3 => {
                    let (reg, rm) = self.modrm(&rex);
                    let f = f32::from_bits(self.xmm_bits(rm) as u32);
                    let v = if rex.w {
                        f as i64 as u64
                    } else {
                        f as i32 as u32 as u64
                    };
                    self.set(reg, v, rex.w);
                    return Ok(Step::Next);
                }
                0x2A if f2 => {
                    let (reg, rm) = self.modrm(&rex);
                    let v = self.read(rm, rex.w);
                    let f = if rex.w {
                        v as i64 as f64
                    } else {
                        v as u32 as i32 as f64
                    };
                    self.xmm[reg as usize] = f.to_bits();
                    return Ok(Step::Next);
                }
                0x2C | 0x2D if f2 => {
                    let (reg, rm) = self.modrm(&rex);
                    let f = f64::from_bits(self.xmm_bits(rm));
                    let v = if rex.w {
                        f as i64 as u64
                    } else {
                        f as i32 as u32 as u64
                    };
                    self.set(reg, v, rex.w);
                    return Ok(Step::Next);
                }
                0x2E | 0x2F => {
                    let (reg, rm) = self.modrm(&rex);
                    let bits = self.xmm_bits(rm);
                    let (a, b) = if size16 {
                        (f64::from_bits(self.xmm[reg as usize]), f64::from_bits(bits))
                    } else {
                        (
                            f32::from_bits(self.xmm[reg as usize] as u32) as f64,
                            f32::from_bits(bits as u32) as f64,
                        )
                    };
                    self.fcmp = Some(if a.is_nan() || b.is_nan() {
                        (true, true, true)
                    } else {
                        (a < b, a == b, false)
                    });
                    return Ok(Step::Next);
                }
                0x6E | 0x7E if !rex.w => {
                    let (reg, rm) = self.modrm(&rex);
                    if second == 0x6E {
                        let v = self.read_bytes(rm, 4);
                        self.xmm[reg as usize] = v;
                    } else {
                        let v = self.xmm[reg as usize] & 0xFFFF_FFFF;
                        self.write_bytes(rm, v, 4);
                    }
                    return Ok(Step::Next);
                }
                0x6E | 0x7E if size16 && rex.w => {
                    let (reg, rm) = self.modrm(&rex);
                    if second == 0x6E {
                        let v = self.read(rm, true);
                        self.xmm[reg as usize] = v;
                    } else {
                        let v = self.xmm[reg as usize];
                        self.write(rm, v, true);
                    }
                    return Ok(Step::Next);
                }
                0x0B => return Err("unreachable executed".into()),
                other => return Err(format!("unknown 0F {other:02X}")),
            }
        }
        match op {
            0xFC | 0xFD => self.down = op == 0xFD,
            0xA4 | 0xAA if f3 => {
                // rep movsb / rep stosb on linear memory.
                let step = if self.down { u64::MAX } else { 1 };
                while self.r[1] != 0 {
                    let at = self.r[7] as usize;
                    assert!(at < self.memory.len(), "string store past the end");
                    if op == 0xA4 {
                        let from = self.r[6] as usize;
                        assert!(from < self.memory.len(), "string load past the end");
                        self.memory[at] = self.memory[from];
                        self.r[6] = self.r[6].wrapping_add(step);
                    } else {
                        self.memory[at] = self.r[0] as u8;
                    }
                    self.r[7] = self.r[7].wrapping_add(step);
                    self.r[1] -= 1;
                }
            }
            0x50..=0x57 => {
                let n = (op - 0x50) | rex.b;
                let v = self.r[n as usize];
                self.push(v);
            }
            0x58..=0x5F => {
                let n = (op - 0x58) | rex.b;
                let v = self.pop();
                self.set(n, v, true);
            }
            0xB8..=0xBF => {
                let n = (op - 0xB8) | rex.b;
                let v = if rex.w {
                    self.imm64()
                } else {
                    self.word() as u64
                };
                self.set(n, v, rex.w);
            }
            0x89 => {
                let (reg, rm) = self.modrm(&rex);
                let v = self.r[reg as usize];
                let bytes = if size16 {
                    2
                } else if rex.w {
                    8
                } else {
                    4
                };
                self.write_bytes(rm, v, bytes);
            }
            0x8A => {
                let (reg, rm) = self.modrm(&rex);
                let v = self.read_bytes(rm, 1);
                self.set(reg, v & 0xFF, false);
            }
            0x88 => {
                let (reg, rm) = self.modrm(&rex);
                let v = self.r[reg as usize] & 0xFF;
                self.write_bytes(rm, v, 1);
            }
            0x03 => {
                // `add reg, r/m`.
                let (reg, rm) = self.modrm(&rex);
                let a = self.r[reg as usize];
                let b = self.read(rm, rex.w);
                let r = self.alu(0x01, a, b, rex.w);
                self.set(reg, r, rex.w);
            }
            0x3B => {
                let (reg, rm) = self.modrm(&rex);
                let a = self.r[reg as usize];
                let b = self.read(rm, rex.w);
                self.set_flags(a, b, rex.w);
            }
            0x85 => {
                let (reg, rm) = self.modrm(&rex);
                let a = self.read(rm, rex.w);
                let b = self.r[reg as usize];
                self.set_flags(a & b, 0, rex.w);
            }
            0xFF => {
                let (ext, rm) = self.modrm(&rex);
                let v = self.read(rm, rex.w);
                match ext {
                    0 => self.write(rm, v.wrapping_add(1), rex.w),
                    1 => self.write(rm, v.wrapping_sub(1), rex.w),
                    2 => {
                        // `call r/m64`: the encoder calls a register. A value
                        // in the host range names a host function, not code.
                        let ret = self.rip as u64;
                        self.push(ret);
                        if v >= HOST_BASE {
                            self.host_call(v - HOST_BASE)?;
                            self.rip = self.pop() as usize;
                        } else {
                            self.rip = v as usize;
                        }
                    }
                    other => return Err(format!("group FF /{other}")),
                }
            }
            0xC1 => {
                let (ext, rm) = self.modrm(&rex);
                let n = self.byte() as u32 & 0x3F;
                let a = self.read(rm, rex.w);
                let r = self.shift(ext, a, n, rex.w)?;
                self.write(rm, r, rex.w);
            }
            0x8B => {
                let (reg, rm) = self.modrm(&rex);
                let v = self.read(rm, rex.w);
                self.set(reg, v, rex.w);
            }
            0x01 | 0x29 | 0x21 | 0x09 | 0x31 | 0x39 => {
                let (reg, rm) = self.modrm(&rex);
                let a = self.read(rm, rex.w);
                let b = self.r[reg as usize];
                if op == 0x39 {
                    // A comparison sets flags and writes nothing.
                    self.set_flags(a, b, rex.w);
                } else {
                    let r = self.alu(op, a, b, rex.w);
                    self.write(rm, r, rex.w);
                    if op == 0x29 {
                        self.set_flags(a, b, rex.w);
                    }
                }
            }
            0x83 | 0x81 => {
                let (ext, rm) = self.modrm(&rex);
                let imm = if op == 0x83 {
                    self.byte() as i8 as i64 as u64
                } else {
                    self.word() as i32 as i64 as u64
                };
                let a = self.read(rm, rex.w);
                match ext {
                    7 => self.set_flags(a, imm, rex.w),
                    0 | 1 | 4 | 5 | 6 => {
                        let b = match ext {
                            0 => 0x01,
                            1 => 0x09,
                            4 => 0x21,
                            5 => 0x29,
                            6 => 0x31,
                            _ => unreachable!(),
                        };
                        let r = self.alu(b, a, imm, rex.w);
                        self.write(rm, r, rex.w);
                    }
                    other => return Err(format!("group 83 /{other}")),
                }
            }
            0xD3 => {
                let (ext, rm) = self.modrm(&rex);
                let a = self.read(rm, rex.w);
                let n = (self.r[1] & 0x3F) as u32;
                let r = self.shift(ext, a, n, rex.w)?;
                self.write(rm, r, rex.w);
            }
            // imul r, r/m, imm32
            0x69 => {
                let (reg, rm) = self.modrm(&rex);
                let v = self.read(rm, rex.w);
                let imm = self.word() as i32 as i64 as u64;
                self.of = Self::mul_overflows(v, imm, rex.w);
                self.set(reg, v.wrapping_mul(imm), rex.w);
            }
            0x63 => {
                let (reg, rm) = self.modrm(&rex);
                let v = self.read(rm, false) as u32 as i32 as i64 as u64;
                self.set(reg, v, true);
            }
            0x99 => {
                if rex.w {
                    self.r[2] = if (self.r[0] as i64) < 0 { u64::MAX } else { 0 };
                } else {
                    self.r[2] = ((self.r[0] as u32 as i32 as i64) >> 31) as u64;
                }
            }
            0xF7 => {
                let (ext, rm) = self.modrm(&rex);
                let v = self.read(rm, rex.w);
                match ext {
                    5 => {
                        // `imul r/m`: the signed product of rax and the
                        // operand, high half in rdx, low half in rax.
                        let (a, b) = (self.r[0], v);
                        if rex.w {
                            let p = i128::from(a as i64) * i128::from(b as i64);
                            self.r[0] = p as u64;
                            self.r[2] = (p >> 64) as u64;
                        } else {
                            let p = i64::from(a as u32 as i32) * i64::from(b as u32 as i32);
                            self.r[0] = u64::from(p as u32);
                            self.r[2] = u64::from((p >> 32) as u32);
                        }
                    }
                    6 => self.div(v, false, rex.w)?,
                    7 => self.div(v, true, rex.w)?,
                    other => return Err(format!("group F7 /{other}")),
                }
            }
            0x8D => {
                let (reg, rm) = self.modrm(&rex);
                let addr = match rm {
                    Operand::Mem(Mem::Stack(addr)) => addr,
                    Operand::Mem(Mem::Linear(addr)) => addr,
                    Operand::Mem(Mem::Instance(disp)) => disp,
                    Operand::Reg(_) => return Err("lea of a register".into()),
                };
                self.set(reg, addr, true);
            }
            0xE9 => {
                let rel = self.word() as i32 as i64;
                self.rip = (self.rip as i64 + rel) as usize;
            }
            0xE8 => {
                let rel = self.word() as i32 as i64;
                let ret = self.rip as u64;
                self.push(ret);
                self.rip = (self.rip as i64 + rel) as usize;
            }
            0xC3 => {
                let ret = self.pop();
                if ret == SENTINEL {
                    return Ok(Step::Done);
                }
                self.rip = ret as usize;
            }
            other => return Err(format!("unknown opcode {other:02X}")),
        }
        Ok(Step::Next)
    }
}

/// Runs one function with the given arguments and returns its first result.
pub fn run(
    code: &Code,
    func: u32,
    args: &[u64],
    instance: &mut [u64],
    memory: &mut [u8],
) -> Result<u64, String> {
    run_with_hosts(code, func, args, instance, memory, &[])
}

/// Runs one function with a host table the code may call through, and returns
/// both result registers: `rax` and the bits of `xmm0`.
pub fn run_bits(
    code: &Code,
    func: u32,
    args: &[u64],
    instance: &mut [u64],
    memory: &mut [u8],
    hosts: &[HostFn],
) -> Result<(u64, u64), String> {
    run_registers(
        code,
        func,
        args,
        instance,
        memory,
        hosts,
        memory.len() as u64,
    )
}

/// Like `run_bits`, but the caller says how large the linear memory is. The
/// driver's buffer may be longer than that, because it holds the indirect-call
/// table and room for `memory.grow`.
pub fn run_sized(
    code: &Code,
    func: u32,
    args: &[u64],
    instance: &mut [u64],
    memory: &mut [u8],
    hosts: &[HostFn],
    memory_size: u64,
) -> Result<(u64, u64), String> {
    run_registers(code, func, args, instance, memory, hosts, memory_size)
}

/// Runs one function with a host table the code may call through.
pub fn run_with_hosts(
    code: &Code,
    func: u32,
    args: &[u64],
    instance: &mut [u64],
    memory: &mut [u8],
    hosts: &[HostFn],
) -> Result<u64, String> {
    run_registers(
        code,
        func,
        args,
        instance,
        memory,
        hosts,
        memory.len() as u64,
    )
    .map(|(r, _)| r)
}

/// Runs one function through its external entry with some registers preset, and
/// returns the register file at the final `ret`, so a test can check what the
/// System V callee-saved registers hold when control comes back to the host.
pub fn run_and_dump(
    code: &Code,
    func: u32,
    args: &[u64],
    preset: &[(usize, u64)],
    instance: &mut [u64],
    memory: &mut [u8],
    hosts: &[HostFn],
) -> Result<([u64; 16], u64), String> {
    run_dump_skewed(code, func, args, 0, preset, instance, memory, hosts)
}

/// Like `run_and_dump`, but the host enters with its stack pointer `skew` bytes
/// lower than the System V-aligned `entry_rsp`: the external stack convention
/// says nothing about how a host aligns its own call, so the generated code must
/// not depend on it. Returns the register file and `xmm0`.
#[allow(clippy::too_many_arguments)]
pub fn run_dump_skewed(
    code: &Code,
    func: u32,
    args: &[u64],
    skew: u64,
    preset: &[(usize, u64)],
    instance: &mut [u64],
    memory: &mut [u8],
    hosts: &[HostFn],
) -> Result<([u64; 16], u64), String> {
    let mut out = [0u64; 16];
    let size = memory.len() as u64;
    let (_, xmm0) = run_entry_with(
        code,
        func,
        Entry::External(args),
        instance,
        memory,
        hosts,
        size,
        preset,
        Some(&mut out),
        skew,
    )?;
    Ok((out, xmm0))
}

/// How the emulator enters a function.
pub enum Entry<'a> {
    /// The external, stack-based convention: every argument pushed, last first.
    External(&'a [u64]),
    /// The internal register convention (D66): integers in `rdi`, `rsi`, `rdx`,
    /// `rcx`, `r8`, `r9`, floats in `xmm0`..`xmm5`, and the rest on the stack
    /// in order, at `[rsp+8]` upwards at entry.
    Internal {
        ints: &'a [u64],
        floats: &'a [u64],
        stack: &'a [u64],
    },
}

/// Runs one function through its internal entry with the register convention.
pub fn run_internal(
    code: &Code,
    func: u32,
    entry: Entry<'_>,
    instance: &mut [u64],
    memory: &mut [u8],
) -> Result<(u64, u64), String> {
    let size = memory.len() as u64;
    run_entry(code, func, entry, instance, memory, &[], size)
}

/// The shared body: runs one function and returns `rax` and `xmm0`.
fn run_registers(
    code: &Code,
    func: u32,
    args: &[u64],
    instance: &mut [u64],
    memory: &mut [u8],
    hosts: &[HostFn],
    memory_size: u64,
) -> Result<(u64, u64), String> {
    run_entry(
        code,
        func,
        Entry::External(args),
        instance,
        memory,
        hosts,
        memory_size,
    )
}

fn run_entry(
    code: &Code,
    func: u32,
    entry: Entry<'_>,
    instance: &mut [u64],
    memory: &mut [u8],
    hosts: &[HostFn],
    memory_size: u64,
) -> Result<(u64, u64), String> {
    run_entry_with(
        code,
        func,
        entry,
        instance,
        memory,
        hosts,
        memory_size,
        &[],
        None,
        0,
    )
}

#[allow(clippy::too_many_arguments)]
fn run_entry_with(
    code: &Code,
    func: u32,
    entry: Entry<'_>,
    instance: &mut [u64],
    memory: &mut [u8],
    hosts: &[HostFn],
    memory_size: u64,
    preset: &[(usize, u64)],
    dump: Option<&mut [u64; 16]>,
    skew: u64,
) -> Result<(u64, u64), String> {
    let mut emu = Emu {
        r: [0; 16],
        stack: vec![0; STACK],
        memory: memory.to_vec(),
        instance: instance.to_vec(),
        text: code.text.clone(),
        rip: 0,
        flags: (0, 0, true),
        of: false,
        down: false,
        xmm: [0; 16],
        fcmp: None,
        hosts,
    };
    // The runtime keeps the memory base in word 0 and its size in bytes in
    // word 1; every bounds check reads the latter.
    emu.instance[1] = memory_size;
    emu.r[4] = (STACK - 64) as u64 - skew;
    let table = match entry {
        Entry::External(args) => {
            for v in args.iter().rev() {
                emu.push(*v);
            }
            &code.entries
        }
        Entry::Internal {
            ints,
            floats,
            stack,
        } => {
            for v in stack.iter().rev() {
                emu.push(*v);
            }
            // rdi, rsi, rdx, rcx, r8, r9.
            for (reg, v) in [7usize, 6, 2, 1, 8, 9].into_iter().zip(ints) {
                emu.r[reg] = *v;
            }
            for (x, v) in floats.iter().enumerate() {
                emu.xmm[x] = *v;
            }
            &code.internal
        }
    };
    emu.push(SENTINEL);
    emu.r[15] = 0;
    for (reg, v) in preset {
        emu.r[*reg] = *v;
    }
    let entry_rsp = emu.r[4];
    let mut dump = dump;
    emu.rip = table
        .get(func as usize)
        .copied()
        .flatten()
        .ok_or("no entry")? as usize;
    // The emulator runs plain, non-optimized code, so a recursive program
    // needs a large budget before it is worth calling it a runaway.
    for _ in 0..40_000_000 {
        if emu.exec()? == Step::Done {
            if let Some(out) = dump.as_deref_mut() {
                *out = emu.r;
                // Slot 4 becomes the stack pointer's distance from where the host
                // left it once the return address is popped: zero when balanced.
                out[4] = emu.r[4].wrapping_sub(entry_rsp.wrapping_add(8));
            }
            instance.copy_from_slice(&emu.instance);
            // A grow hook can change the memory's length, so only the bytes
            // that still exist are copied back.
            let n = memory.len().min(emu.memory.len());
            memory[..n].copy_from_slice(&emu.memory[..n]);
            // Word 3 is the trap code (D45): the runtime reports a trap instead
            // of a result that was never produced.
            if instance[3] != 0 {
                return Err(format!("trap {}", instance[3]));
            }
            return Ok((emu.r[0], emu.xmm[0] as u64));
        }
    }
    Err("the emulator ran out of steps".into())
}
