// SPDX-License-Identifier: Apache-2.0
//! D41: an x86-64 emulator for the subset the encoder emits.
//!
//! It lives in the tests, is written against the manual rather than against
//! the encoder, and refuses anything it does not know. Together with the
//! instruction-byte tests it is how x86-64 is proven on an ARM64 machine.
//! The instance table stands in for `r15`: word 0 is the memory base, word 1
//! its size, word 2 the stack limit, word 3 the trap code, words 4 and 5 the
//! indirect-call table and its length, so the globals start at word 6.

use varde_aot::x86_64::Code;

const SENTINEL: u64 = 0xDEAD_BEEF_DEAD_BEEF;
const STACK: usize = 1 << 16;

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
        Ok(match ext {
            4 => a.wrapping_shl(n) & m,
            5 => (a & m) >> n,
            7 => {
                let v = if w { a as i64 } else { a as u32 as i32 as i64 };
                (v >> n) as u64 & m
            }
            0 => a.rotate_left(n) & m,
            1 => a.rotate_right(n) & m,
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
        let host = *self
            .hosts
            .get(index as usize)
            .ok_or_else(|| format!("no host function {index}"))?;
        let args = [self.r[6], self.r[2], self.r[1], self.r[8], self.r[9]];
        let v = host(&mut self.instance, &mut self.memory, &args);
        self.r[0] = v;
        Ok(())
    }

    /// Integer flags; an SSE comparison's flags no longer apply.
    fn set_flags(&mut self, a: u64, b: u64, w: bool) {
        self.fcmp = None;
        self.flags = (a, b, w);
    }

    fn condition(&self, cc: u8) -> bool {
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
                    self.set(reg, a.wrapping_mul(v), rex.w);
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
                0x95 | 0x9D | 0x9E | 0x9F | 0x92 | 0x93 | 0x96 | 0x97 | 0x9A | 0x9B => {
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
                    0 | 1 | 4 | 5 => {
                        let b = match ext {
                            0 => 0x01,
                            1 => 0x09,
                            4 => 0x21,
                            5 => 0x29,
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

/// Runs one function with a host table the code may call through.
pub fn run_with_hosts(
    code: &Code,
    func: u32,
    args: &[u64],
    instance: &mut [u64],
    memory: &mut [u8],
    hosts: &[HostFn],
) -> Result<u64, String> {
    let mut emu = Emu {
        r: [0; 16],
        stack: vec![0; STACK],
        memory: memory.to_vec(),
        instance: instance.to_vec(),
        text: code.text.clone(),
        rip: 0,
        flags: (0, 0, true),
        xmm: [0; 16],
        fcmp: None,
        hosts,
    };
    // The runtime keeps the memory base in word 0 and its size in bytes in
    // word 1; every bounds check reads the latter.
    emu.instance[1] = memory.len() as u64;
    emu.r[4] = (STACK - 64) as u64;
    for v in args.iter().rev() {
        emu.push(*v);
    }
    emu.push(SENTINEL);
    emu.r[15] = 0;
    emu.rip = code
        .entries
        .get(func as usize)
        .copied()
        .flatten()
        .ok_or("no entry")? as usize;
    // The emulator runs plain, non-optimized code, so a recursive program
    // needs a large budget before it is worth calling it a runaway.
    for _ in 0..40_000_000 {
        if emu.exec()? == Step::Done {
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
            return Ok(emu.r[0]);
        }
    }
    Err("the emulator ran out of steps".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use varde_aot::x86_64::compile;
    use varde_aot::{Block, Const, Function, Inst, Op, Program, Reg, Terminator};
    use varde_wasm::instr::{LoadOp, MemArg, StoreOp};
    use varde_wasm::{FuncType, ValType};

    fn konst(v: i32, dst: u32) -> Inst {
        Inst {
            op: Op::Const(Const::I32(v)),
            src: Vec::new(),
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::I32],
        }
    }

    fn num(op: u8, src: [u32; 2], dst: u32) -> Inst {
        Inst {
            op: Op::Num(op),
            src: vec![Reg(src[0]), Reg(src[1])],
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::I32],
        }
    }

    fn run_program(program: &Program, args: &[u64]) -> u64 {
        let code = compile(program, 0).expect("encodes");
        let mut instance = [0u64; 64];
        let mut memory = vec![0u8; 1 << 16];
        run(&code, 0, args, &mut instance, &mut memory).expect("runs")
    }

    fn sum_host(instance: &mut [u64], _memory: &mut Vec<u8>, args: &[u64]) -> u64 {
        instance[7] += 1;
        args[0] + args[1]
    }

    #[test]
    fn a_host_function_is_called_through_the_table() {
        let (three, four, got) = (100u32, 101, 102);
        let insts = vec![
            konst(3, three),
            konst(4, four),
            Inst {
                op: Op::Call(0),
                src: vec![Reg(three), Reg(four)],
                dst: vec![Reg(got)],
                dst_ty: vec![ValType::I32],
            },
        ];
        // Function 0 is the import, so the body is function 1.
        let program = Program {
            functions: vec![function(1, vec![], vec![ValType::I32], insts, got)],
        };
        let code = compile(&program, 1).expect("encodes");
        const TABLE_AT: usize = 64;
        let mut memory = vec![0u8; 4096];
        memory[TABLE_AT..TABLE_AT + 8].copy_from_slice(&HOST_BASE.to_le_bytes());
        let mut instance = vec![0u64; varde_aot::runtime::HEADER + 1];
        instance[varde_aot::runtime::HOST_TABLE] = TABLE_AT as u64;
        let v =
            run_with_hosts(&code, 1, &[], &mut instance, &mut memory, &[sum_host]).expect("runs");
        assert_eq!(v, 7);
        assert_eq!(instance[7], 1);
    }

    fn i64c(v: i64, dst: u32) -> Inst {
        Inst {
            op: Op::Const(Const::I64(v)),
            src: Vec::new(),
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::I64],
        }
    }

    /// A conversion of register 100 into a float, compared with 102.
    fn float_case(op: u8, src: Inst, want: Inst) -> Vec<Inst> {
        vec![
            src,
            Inst {
                op: Op::Num(op),
                src: vec![Reg(100)],
                dst: vec![Reg(101)],
                dst_ty: vec![ValType::F64],
            },
            want,
            fcmp(0x61, 101, 102, 103),
        ]
    }

    /// A truncation of register 100 into an integer, compared with 102.
    fn int_case(op: u8, src: Inst, want: Inst, wide: bool) -> Vec<Inst> {
        vec![
            src,
            Inst {
                op: Op::Num(op),
                src: vec![Reg(100)],
                dst: vec![Reg(101)],
                dst_ty: vec![if wide { ValType::I64 } else { ValType::I32 }],
            },
            want,
            Inst {
                op: Op::Num(if wide { 0x51 } else { 0x46 }),
                src: vec![Reg(101), Reg(102)],
                dst: vec![Reg(103)],
                dst_ty: vec![ValType::I32],
            },
        ]
    }

    /// One conversion, whose check has to come out true.
    fn check(name: &str, insts: Vec<Inst>) {
        let program = Program {
            functions: vec![function(0, vec![], vec![ValType::I32], insts, 103)],
        };
        assert_eq!(run_program(&program, &[]), 1, "{name}");
    }

    #[test]
    fn integers_and_doubles_convert() {
        let cases = [
            (
                "convert_i32_s",
                float_case(0xB7, konst(-7, 100), f64c(-7.0, 102)),
            ),
            (
                "convert_i32_u",
                float_case(0xB8, konst(-1, 100), f64c(4294967295.0, 102)),
            ),
            (
                "convert_i64_s",
                float_case(0xB9, i64c(-9, 100), f64c(-9.0, 102)),
            ),
            (
                "convert_i64_u",
                float_case(0xBA, i64c(-1, 100), f64c(18446744073709551616.0, 102)),
            ),
            (
                "trunc_i32_s",
                int_case(0xAA, f64c(-3.9, 100), konst(-3, 102), false),
            ),
            (
                "trunc_i32_u",
                int_case(0xAB, f64c(4.9, 100), konst(4, 102), false),
            ),
            (
                "trunc_i32_u_of_a_negative_fraction",
                int_case(0xAB, f64c(-0.5, 100), konst(0, 102), false),
            ),
            (
                "trunc_i64_s",
                int_case(
                    0xB0,
                    f64c(1099511627776.0, 100),
                    i64c(1099511627776, 102),
                    true,
                ),
            ),
            (
                "trunc_i64_u",
                int_case(0xB1, f64c(12345678901.0, 100), i64c(12345678901, 102), true),
            ),
            // At 2^63 the unsigned conversion has to flip the sign bit.
            (
                "trunc_i64_u_above_2_63",
                int_case(
                    0xB1,
                    f64c(9223372036854775808.0, 100),
                    i64c(i64::MIN, 102),
                    true,
                ),
            ),
            (
                "reinterpret_round_trip",
                vec![
                    i64c(0x4009_21FB_5444_2D18, 100),
                    Inst {
                        op: Op::Num(0xBF),
                        src: vec![Reg(100)],
                        dst: vec![Reg(101)],
                        dst_ty: vec![ValType::F64],
                    },
                    Inst {
                        op: Op::Num(0xBD),
                        src: vec![Reg(101)],
                        dst: vec![Reg(102)],
                        dst_ty: vec![ValType::I64],
                    },
                    i64c(0x4009_21FB_5444_2D18, 103),
                    Inst {
                        op: Op::Num(0x51),
                        src: vec![Reg(102), Reg(103)],
                        dst: vec![Reg(104)],
                        dst_ty: vec![ValType::I32],
                    },
                ],
            ),
        ];
        for (name, insts) in cases {
            if name == "reinterpret_round_trip" {
                let program = Program {
                    functions: vec![function(0, vec![], vec![ValType::I32], insts, 104)],
                };
                assert_eq!(run_program(&program, &[]), 1, "{name}");
            } else {
                check(name, insts);
            }
        }
    }

    #[test]
    fn an_out_of_range_truncation_traps() {
        let cases: [(u8, f64, ValType); 6] = [
            (0xAA, f64::NAN, ValType::I32),
            (0xAA, 2147483648.0, ValType::I32),
            (0xAB, -1.0, ValType::I32),
            (0xAB, 4294967296.0, ValType::I32),
            (0xB0, 9223372036854775808.0, ValType::I64),
            (0xB1, 18446744073709551616.0, ValType::I64),
        ];
        for (op, value, ty) in cases {
            let insts = vec![
                f64c(value, 100),
                Inst {
                    op: Op::Num(op),
                    src: vec![Reg(100)],
                    dst: vec![Reg(101)],
                    dst_ty: vec![ty],
                },
            ];
            let program = Program {
                functions: vec![function(0, vec![], vec![ty], insts, 101)],
            };
            let code = compile(&program, 0).expect("encodes");
            let mut instance = vec![0u64; varde_aot::runtime::HEADER];
            let mut memory = vec![0u8; 65536];
            let err = run(&code, 0, &[], &mut instance, &mut memory).expect_err("must trap");
            assert_eq!(err, "trap 4", "op {op:#x} of {value}");
        }
    }

    fn f32c(v: f32, dst: u32) -> Inst {
        Inst {
            op: Op::Const(Const::F32(v.to_bits())),
            src: Vec::new(),
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::F32],
        }
    }

    fn f32op(op: u8, a: u32, b: u32, dst: u32) -> Inst {
        Inst {
            op: Op::Num(op),
            src: vec![Reg(a), Reg(b)],
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::F32],
        }
    }

    fn f32one(op: u8, a: u32, dst: u32) -> Inst {
        Inst {
            op: Op::Num(op),
            src: vec![Reg(a)],
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::F32],
        }
    }

    fn check_value(name: &str, insts: Vec<Inst>, ret: u32, want: u64) {
        let program = Program {
            functions: vec![function(0, vec![], vec![ValType::I32], insts, ret)],
        };
        assert_eq!(run_program(&program, &[]), want, "{name}");
    }

    #[test]
    fn single_precision_floats_run() {
        // (3.5 + 1.0) * 2.0 - 4.0 = 5.0, 5.0 / 5.0 = 1.0, and 7/3 compared with
        // what Rust rounds the same operation to.
        let mut insts = vec![
            f32c(3.5, 10),
            f32c(1.0, 11),
            f32op(0x92, 10, 11, 12), // add
            f32c(2.0, 13),
            f32op(0x94, 12, 13, 14), // mul
            f32c(4.0, 15),
            f32op(0x93, 14, 15, 16), // sub
            f32c(5.0, 17),
            f32op(0x95, 16, 17, 18), // div
            f32c(1.0, 19),
            fcmp(0x5B, 18, 19, 20),
            f32c(7.0, 21),
            f32c(3.0, 22),
            f32op(0x95, 21, 22, 23),
            f32c(7.0f32 / 3.0f32, 24),
            fcmp(0x5B, 23, 24, 25),
        ];
        insts.push(num(0x6A, [20, 25], 26));
        check_value("single_precision_floats_run", insts, 26, 2);
    }

    #[test]
    fn the_rounding_modes_round_to_integral_values() {
        // trunc(-2.75) = -2, floor(-2.75) = -3, ceil(2.25) = 3 and
        // nearest(2.5) = 2 (ties to even): four comparisons, all true.
        let insts = vec![
            f64c(-2.75, 10),
            fun(0x9D, 10, 11),
            f64c(-2.0, 12),
            fcmp(0x61, 11, 12, 13),
            fun(0x9C, 10, 14),
            f64c(-3.0, 15),
            fcmp(0x61, 14, 15, 16),
            f64c(2.25, 17),
            fun(0x9B, 17, 18),
            f64c(3.0, 19),
            fcmp(0x61, 18, 19, 20),
            f64c(2.5, 21),
            fun(0x9E, 21, 22),
            f64c(2.0, 23),
            fcmp(0x61, 22, 23, 24),
            num(0x6A, [13, 16], 25),
            num(0x6A, [20, 24], 26),
            num(0x6A, [25, 26], 27),
        ];
        check_value("the_rounding_modes_round_to_integral_values", insts, 27, 4);
    }

    /// The run programs, compiled for x86-64 and executed here, must log what
    /// the interpreter logs. The driver works, but the emulator is not yet
    /// complete enough for the whole corpus; `docs/STUBS.md` lists what the
    /// failures show.
    #[test]
    #[ignore = "the remaining x86 bugs are listed in docs/STUBS.md"]
    fn every_run_test_matches_the_interpreter_on_x86() {
        use std::cell::RefCell;
        use varde_wasm::ExternType;

        thread_local! {
            static LOG: RefCell<String> = const { RefCell::new(String::new()) };
        }

        // The two host functions a `fn main` program can reach: the log and the
        // grow hook. Their addresses are `HOST_BASE + index`.
        #[allow(clippy::ptr_arg)] // `HostFn` hands every host a `&mut Vec<u8>`.
        fn log_write(instance: &mut [u64], memory: &mut Vec<u8>, args: &[u64]) -> u64 {
            let size = instance[1] as usize;
            if args[0] != 1 {
                instance[3] = 1;
                return 0;
            }
            let (at, len) = (args[1] as u32 as usize, args[2] as u32 as usize);
            if at.checked_add(len).is_none_or(|end| end > size) {
                instance[3] = 1;
                return 0;
            }
            match std::str::from_utf8(&memory[at..at + len]) {
                Ok(text) => LOG.with(|log| {
                    let mut log = log.borrow_mut();
                    log.push_str(text);
                    log.push('\n');
                }),
                Err(_) => instance[3] = 1,
            }
            0
        }

        fn grow(instance: &mut [u64], memory: &mut Vec<u8>, args: &[u64]) -> u64 {
            let old = instance[1] / 65_536;
            if old + args[0] > 4096 {
                return u64::MAX;
            }
            instance[1] += args[0] * 65_536;
            memory.resize(memory.len().max(instance[1] as usize), 0);
            old
        }

        let hosts: Vec<HostFn> = vec![log_write, grow];
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/run");
        // Debug aid: `VARDE_RUN_ONE=strings.varde` runs a single program.
        let only = std::env::var("VARDE_RUN_ONE")
            .ok()
            .filter(|v| !v.is_empty());
        let mut ran = 0;
        let mut failures = Vec::new();
        for entry in std::fs::read_dir(&dir).expect("tests/run exists") {
            let path = entry.expect("readable entry").path();
            if path.extension().is_none_or(|e| e != "varde") {
                continue;
            }
            ran += 1;
            let name = path
                .file_name()
                .expect("name")
                .to_string_lossy()
                .into_owned();
            if let Some(one) = &only
                && &name != one
            {
                continue;
            }
            let src = std::fs::read_to_string(&path).expect("readable source");
            let wasm = match varde_cli::compile(&src) {
                Ok(wasm) => wasm,
                Err(errors) => {
                    failures.push(format!("{name}: compile failed: {errors:?}"));
                    continue;
                }
            };
            let expected = varde_host_mock::run(&wasm).map(|o| o.log);
            let got = run_module(&wasm, &hosts);
            match (&expected, &got) {
                (Ok(a), Ok(b)) if a == b => {}
                (Ok(a), Ok(b)) => {
                    failures.push(format!("{name}: interpreter {a:?}, x86 {b:?}"));
                }
                (_, Err(e)) => failures.push(format!("{name}: {e}")),
                (Err(e), Ok(_)) => failures.push(format!("{name}: interpreter failed: {e}")),
            }
        }
        if only.is_none() {
            assert!(ran >= 40, "found only {ran} run tests");
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));

        /// Compiles for x86-64 and runs `main` (and `varde_live`) here.
        fn run_module(wasm: &[u8], hosts: &[HostFn]) -> Result<String, String> {
            let module = varde_wasm::decode(wasm).map_err(|e| format!("decode: {e}"))?;
            varde_wasm::validate(&module).map_err(|e| format!("validate: {e}"))?;
            let program = varde_aot::lower(&module).map_err(|e| e.to_string())?;
            let imports = module
                .imports
                .iter()
                .filter(|i| matches!(i.ty, ExternType::Func(_)))
                .count();
            let code = compile(&program, imports as u32).map_err(|e| e.to_string())?;
            let limits = module
                .memories
                .first()
                .copied()
                .unwrap_or(varde_wasm::Limits { min: 1, max: None });
            let pages = limits.min.max(1) as usize;
            // One extra page holds the indirect-call table, which the emulator
            // reads through the same linear memory.
            let mut memory = vec![0u8; (pages + 1) * 65_536];
            let table_at = (pages * 65_536) as u64;
            let mut layout = {
                let mut view = memory[..pages * 65_536].to_vec();
                let layout = varde_aot::runtime::layout(&module, &code.entries, 0, 1, 0, &mut view)
                    .map_err(|e| e.to_string())?;
                memory[..pages * 65_536].copy_from_slice(&view);
                layout
            };
            let mut host_table: Vec<u64> = Vec::new();
            for import in &module.imports {
                if let ExternType::Func(_) = import.ty {
                    if import.module == "tindr" && import.name == "log_write" {
                        host_table.push(HOST_BASE);
                    } else {
                        return Err(format!(
                            "import {}.{} is not in the mock",
                            import.module, import.name
                        ));
                    }
                }
            }
            let mut instance = std::mem::take(&mut layout.instance);
            let table = std::mem::take(&mut layout.table);
            // The call table lives inside the memory of this emulator.
            for (i, word) in table.iter().enumerate() {
                let at = table_at as usize + i * 8;
                memory[at..at + 8].copy_from_slice(&word.to_le_bytes());
            }
            // The layout put a host pointer there; this emulator reads the
            // table through its own memory instead.
            if instance[varde_aot::runtime::TABLE_LEN] > 0 {
                instance[varde_aot::runtime::TABLE_BASE] = table_at;
            }
            // The host table is a row of addresses, written into the extra page
            // right after the call table.
            let host_at = table_at as usize + table.len() * 8;
            for (i, _) in host_table.iter().enumerate() {
                let word = HOST_BASE + i as u64;
                memory[host_at + i * 8..host_at + i * 8 + 8].copy_from_slice(&word.to_le_bytes());
            }
            instance[varde_aot::runtime::HOST_TABLE] = host_at as u64;
            instance[varde_aot::runtime::GROW] = HOST_BASE + 1;

            let entry = module
                .exports
                .iter()
                .find(|e| e.name == "main" && matches!(e.kind, varde_wasm::ExternKind::Func))
                .ok_or("no 'main' export")?
                .index;
            LOG.with(|log| log.borrow_mut().clear());
            run_with_hosts(&code, entry, &[], &mut instance, &mut memory, hosts)
                .map_err(|e| format!("x86: {e}"))?;
            if let Some(live) = module
                .exports
                .iter()
                .find(|e| e.name == "varde_live" && matches!(e.kind, varde_wasm::ExternKind::Func))
            {
                let room =
                    run_with_hosts(&code, live.index, &[], &mut instance, &mut memory, hosts)
                        .map_err(|e| format!("x86: {e}"))?;
                if room as i32 != 0 {
                    return Err(format!("objects still alive after main: {}", room as i32));
                }
            }
            Ok(LOG.with(|log| log.borrow().clone()))
        }
    }

    #[test]
    fn sign_extensions_narrow_the_value() {
        // i32.extend8_s(0x1FF) and i32.extend16_s(0x1FFFF) are both -1.
        let insts = vec![
            konst(0x1FF, 10),
            Inst {
                op: Op::Num(0xC0),
                src: vec![Reg(10)],
                dst: vec![Reg(11)],
                dst_ty: vec![ValType::I32],
            },
            konst(0x1_FFFF, 12),
            Inst {
                op: Op::Num(0xC1),
                src: vec![Reg(12)],
                dst: vec![Reg(13)],
                dst_ty: vec![ValType::I32],
            },
            num(0x6A, [11, 13], 14),
        ];
        check_value("sign_extensions_narrow_the_value", insts, 14, 0xFFFF_FFFE);
    }

    #[test]
    fn demote_and_promote_round_trip() {
        // (1.5 + 2.25) as f32 and back is still 3.75.
        let insts = vec![
            f64c(1.5, 10),
            f64c(2.25, 11),
            fop(0xA0, 10, 11, 12),
            f32one(0xB6, 12, 13),
            Inst {
                op: Op::Num(0xBB),
                src: vec![Reg(13)],
                dst: vec![Reg(14)],
                dst_ty: vec![ValType::F64],
            },
            f64c(3.75, 15),
            fcmp(0x61, 14, 15, 16),
        ];
        check_value("demote_and_promote_round_trip", insts, 16, 1);
    }

    #[test]
    fn select_picks_a_float_by_condition() {
        // select(1.0, 2.0, 0) is 2.0.
        let insts = vec![
            f64c(1.0, 10),
            f64c(2.0, 11),
            konst(0, 12),
            Inst {
                op: Op::Select,
                src: vec![Reg(10), Reg(11), Reg(12)],
                dst: vec![Reg(13)],
                dst_ty: vec![ValType::F64],
            },
            f64c(2.0, 14),
            fcmp(0x61, 13, 14, 15),
        ];
        check_value("select_picks_a_float_by_condition", insts, 15, 1);
    }

    #[test]
    fn an_integer_branch_ignores_earlier_float_flags() {
        // `ucomisd` on two equal floats leaves ZF set. The `BrIf` after it
        // branches on an integer register, and its own compare must decide.
        let program = Program {
            functions: vec![Function {
                index: 0,
                ty: FuncType {
                    params: vec![ValType::I32],
                    results: vec![ValType::I32],
                },
                entry: 0,
                blocks: vec![
                    Block {
                        params: vec![Reg(0)],
                        param_types: vec![ValType::I32],
                        insts: vec![
                            f64c(1.0, 10),
                            f64c(1.0, 11),
                            fcmp(0x61, 10, 11, 12), // f64.eq
                        ],
                        term: Terminator::BrIf {
                            cond: Reg(0),
                            target: 1,
                            args: vec![],
                            other: 2,
                        },
                    },
                    Block {
                        params: vec![],
                        param_types: vec![],
                        insts: vec![konst(5, 13)],
                        term: Terminator::Return(vec![Reg(13)]),
                    },
                    Block {
                        params: vec![],
                        param_types: vec![],
                        insts: vec![konst(6, 13)],
                        term: Terminator::Return(vec![Reg(13)]),
                    },
                ],
            }],
        };
        assert_eq!(run_program(&program, &[1]), 5, "a nonzero condition");
        assert_eq!(run_program(&program, &[0]), 6, "a zero condition");
    }

    #[test]
    fn select_picks_an_int_by_condition() {
        // select(7, 9, 1) is 7 and select(7, 9, 0) is 9; 7 + 9 == 16.
        let select = |cond, dst| Inst {
            op: Op::Select,
            src: vec![Reg(10), Reg(11), Reg(cond)],
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::I32],
        };
        let insts = vec![
            konst(7, 10),
            konst(9, 11),
            konst(1, 12),
            select(12, 13),
            konst(0, 14),
            select(14, 15),
            konst(16, 16),
            num(0x6A, [13, 15], 17),
            num(0x46, [17, 16], 18),
        ];
        check_value("select_picks_an_int_by_condition", insts, 18, 1);
    }

    #[test]
    fn single_precision_unary_min_max_and_copysign() {
        // 2.5 + (-2.5) + 2 + 3 + 2 = 7, then copysign(7, -2) = -7.
        let mut insts = vec![
            f32c(-2.5, 10),
            f32one(0x8B, 10, 11), // abs
            f32c(2.5, 12),
            f32one(0x8C, 12, 13), // neg
            f32op(0x92, 11, 13, 14),
            f32c(3.0, 15),
            f32c(2.0, 16),
            f32op(0x96, 15, 16, 17), // min
            f32op(0x97, 15, 16, 18), // max
            f32op(0x92, 17, 18, 19),
            f32c(4.0, 20),
            f32one(0x91, 20, 21), // sqrt
            f32op(0x92, 14, 19, 22),
            f32op(0x92, 22, 21, 23),
            f32c(-2.0, 24),
            f32op(0x98, 23, 24, 25), // copysign
            f32c(-7.0, 26),
            fcmp(0x5B, 25, 26, 27),
        ];
        insts.push(f64c(-3.5, 30));
        insts.push(f64c(2.0, 31));
        insts.push(fop(0xA6, 30, 31, 32));
        insts.push(f64c(3.5, 33));
        insts.push(fcmp(0x61, 32, 33, 34));
        insts.push(num(0x6A, [27, 34], 35));
        check_value("single_precision_unary_min_max_and_copysign", insts, 35, 2);
    }

    #[test]
    fn single_precision_floats_travel_through_memory() {
        let mut insts = vec![
            konst(0, 10),
            f32c(2.5, 11),
            Inst {
                op: Op::Store(
                    StoreOp::F32,
                    MemArg {
                        align: 0,
                        offset: 4,
                    },
                ),
                src: vec![Reg(10), Reg(11)],
                dst: Vec::new(),
                dst_ty: Vec::new(),
            },
            Inst {
                op: Op::Load(
                    LoadOp::F32,
                    MemArg {
                        align: 0,
                        offset: 4,
                    },
                ),
                src: vec![Reg(10)],
                dst: vec![Reg(12)],
                dst_ty: vec![ValType::F32],
            },
            f32c(2.5, 13),
            fcmp(0x5B, 12, 13, 14),
            f32op(0x92, 12, 12, 15),
            f32c(5.0, 16),
            fcmp(0x5B, 15, 16, 17),
        ];
        insts.push(num(0x6A, [14, 17], 18));
        check_value(
            "single_precision_floats_travel_through_memory",
            insts,
            18,
            2,
        );
    }

    fn grow_host(instance: &mut [u64], memory: &mut Vec<u8>, args: &[u64]) -> u64 {
        let old = instance[1] >> 16;
        let new = (old + args[0]) * 65536;
        memory.resize(new as usize, 0);
        instance[1] = new;
        old
    }

    #[test]
    fn memory_grow_calls_the_grow_hook() {
        let (delta, old, size, ten, scaled, total) = (100u32, 101, 102, 103, 104, 105);
        let insts = vec![
            konst(2, delta),
            Inst {
                op: Op::MemoryGrow,
                src: vec![Reg(delta)],
                dst: vec![Reg(old)],
                dst_ty: vec![ValType::I32],
            },
            Inst {
                op: Op::MemorySize,
                src: Vec::new(),
                dst: vec![Reg(size)],
                dst_ty: vec![ValType::I32],
            },
            konst(10, ten),
            num(0x6C, [old, ten], scaled),
            num(0x6A, [scaled, size], total),
        ];
        let program = Program {
            functions: vec![function(0, vec![], vec![ValType::I32], insts, total)],
        };
        let code = compile(&program, 0).expect("encodes");
        let mut memory = vec![0u8; 65536];
        let mut instance = vec![0u64; varde_aot::runtime::HEADER];
        instance[varde_aot::runtime::GROW] = HOST_BASE;
        let v =
            run_with_hosts(&code, 0, &[], &mut instance, &mut memory, &[grow_host]).expect("runs");
        // One page before the grow, three after: 1 * 10 + 3.
        assert_eq!(v, 13);
        assert_eq!(instance[varde_aot::runtime::MEMORY_SIZE], 3 * 65536);
    }

    #[test]
    fn a_grow_without_a_hook_fails() {
        let (delta, got) = (100u32, 101);
        let insts = vec![
            konst(1, delta),
            Inst {
                op: Op::MemoryGrow,
                src: vec![Reg(delta)],
                dst: vec![Reg(got)],
                dst_ty: vec![ValType::I32],
            },
        ];
        let program = Program {
            functions: vec![function(0, vec![], vec![ValType::I32], insts, got)],
        };
        let code = compile(&program, 0).expect("encodes");
        let mut memory = vec![0u8; 65536];
        let mut instance = vec![0u64; varde_aot::runtime::HEADER];
        let v = run(&code, 0, &[], &mut instance, &mut memory).expect("runs");
        assert_eq!(v, 0xFFFF_FFFF);
    }

    fn f64c(v: f64, dst: u32) -> Inst {
        Inst {
            op: Op::Const(Const::F64(v.to_bits())),
            src: Vec::new(),
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::F64],
        }
    }

    fn fop(op: u8, a: u32, b: u32, dst: u32) -> Inst {
        Inst {
            op: Op::Num(op),
            src: vec![Reg(a), Reg(b)],
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::F64],
        }
    }

    fn fun(op: u8, a: u32, dst: u32) -> Inst {
        Inst {
            op: Op::Num(op),
            src: vec![Reg(a)],
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::F64],
        }
    }

    /// An f64 comparison leaves an i32.
    fn fcmp(op: u8, a: u32, b: u32, dst: u32) -> Inst {
        Inst {
            op: Op::Num(op),
            src: vec![Reg(a), Reg(b)],
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::I32],
        }
    }

    /// `op(a, b) == want`, as an i32 the caller can add up.
    fn pair(insts: &mut Vec<Inst>, next: &mut u32, op: u8, a: f64, b: f64, want: f64) -> u32 {
        let ra = *next;
        let rb = *next + 1;
        let rd = *next + 2;
        let re = *next + 3;
        let rq = *next + 4;
        *next += 5;
        insts.push(f64c(a, ra));
        insts.push(f64c(b, rb));
        insts.push(fop(op, ra, rb, rd));
        insts.push(f64c(want, re));
        insts.push(fcmp(0x61, rd, re, rq));
        rq
    }

    /// `op(a) == want`, as an i32.
    fn single(insts: &mut Vec<Inst>, next: &mut u32, op: u8, a: f64, want: f64) -> u32 {
        let ra = *next;
        let rd = *next + 1;
        let re = *next + 2;
        let rq = *next + 3;
        *next += 4;
        insts.push(f64c(a, ra));
        insts.push(fun(op, ra, rd));
        insts.push(f64c(want, re));
        insts.push(fcmp(0x61, rd, re, rq));
        rq
    }

    /// One function whose entry block returns `ret`.
    fn function(
        index: u32,
        params: Vec<ValType>,
        results: Vec<ValType>,
        insts: Vec<Inst>,
        ret: u32,
    ) -> Function {
        let base: Vec<Reg> = (0..params.len() as u32).map(Reg).collect();
        Function {
            index,
            ty: FuncType {
                params: params.clone(),
                results,
            },
            entry: 0,
            blocks: vec![Block {
                params: base,
                param_types: params,
                insts,
                term: Terminator::Return(vec![Reg(ret)]),
            }],
        }
    }

    #[test]
    fn floating_point_arithmetic_and_comparisons() {
        let binary = [
            ("add", 0xA0, 1.5, 2.25, 3.75),
            ("sub", 0xA1, 1.0, 0.25, 0.75),
            ("mul", 0xA2, 2.0, 3.5, 7.0),
            ("div", 0xA3, 1.0, 4.0, 0.25),
            ("min", 0xA4, 3.0, 2.0, 2.0),
            ("max", 0xA5, 3.0, 2.0, 3.0),
        ];
        for (name, op, a, b, want) in binary {
            let mut insts = Vec::new();
            let mut next = 100u32;
            let check = pair(&mut insts, &mut next, op, a, b, want);
            check_one(name, insts, check);
        }
        let unary = [
            ("abs", 0x99, -3.5, 3.5),
            ("neg", 0x9A, 2.5, -2.5),
            ("sqrt", 0x9F, 9.0, 3.0),
        ];
        for (name, op, a, want) in unary {
            let mut insts = Vec::new();
            let mut next = 100u32;
            let check = single(&mut insts, &mut next, op, a, want);
            check_one(name, insts, check);
        }
    }

    /// Runs one function that returns `check` and demands a true result.
    fn check_one(name: &str, insts: Vec<Inst>, check: u32) {
        let program = Program {
            functions: vec![function(0, vec![], vec![ValType::I32], insts, check)],
        };
        assert_eq!(run_program(&program, &[]), 1, "{name}");
    }

    #[test]
    fn an_unordered_comparison_is_false() {
        let mut insts = Vec::new();
        let mut next = 100u32;
        let nanr = next;
        let oner = next + 1;
        next += 2;
        insts.push(f64c(f64::NAN, nanr));
        insts.push(f64c(1.0, oner));
        let mut checks = Vec::new();
        for op in [0x63u8, 0x65, 0x64] {
            let c = next;
            next += 1;
            insts.push(fcmp(op, nanr, oner, c));
            checks.push(c);
        }
        // The three are false, so they leave the count at three.
        let acc = next;
        next += 1;
        insts.push(konst(3, acc));
        insts.push(num(0x6B, [acc, checks[0]], next));
        let mut acc = next;
        next += 1;
        for c in &checks[1..] {
            let d = next;
            next += 1;
            insts.push(num(0x6B, [acc, *c], d));
            acc = d;
        }
        // `ne` is true for a NaN.
        let ne = next;
        next += 1;
        insts.push(fcmp(0x62, nanr, nanr, ne));
        let total = next;
        insts.push(num(0x6A, [acc, ne], total));
        let program = Program {
            functions: vec![function(0, vec![], vec![ValType::I32], insts, total)],
        };
        assert_eq!(run_program(&program, &[]), 4);
    }

    #[test]
    fn floats_travel_through_memory_and_calls() {
        let mut insts = Vec::new();
        let mut next = 100u32;
        let addr = next;
        let v = next + 1;
        let back = next + 2;
        let want = next + 3;
        let q1 = next + 4;
        next += 5;
        insts.push(konst(0, addr));
        insts.push(f64c(2.5, v));
        insts.push(Inst {
            op: Op::Store(
                StoreOp::F64,
                MemArg {
                    align: 0,
                    offset: 0,
                },
            ),
            src: vec![Reg(addr), Reg(v)],
            dst: Vec::new(),
            dst_ty: Vec::new(),
        });
        insts.push(Inst {
            op: Op::Load(
                LoadOp::F64,
                MemArg {
                    align: 0,
                    offset: 0,
                },
            ),
            src: vec![Reg(addr)],
            dst: vec![Reg(back)],
            dst_ty: vec![ValType::F64],
        });
        insts.push(f64c(2.5, want));
        insts.push(fcmp(0x61, back, want, q1));
        let got = next;
        let two = next + 1;
        let q2 = next + 2;
        next += 3;
        insts.push(Inst {
            op: Op::Call(1),
            src: Vec::new(),
            dst: vec![Reg(got)],
            dst_ty: vec![ValType::F64],
        });
        insts.push(f64c(6.25, two));
        insts.push(fcmp(0x61, got, two, q2));
        let both = next;
        insts.push(num(0x6A, [q1, q2], both));
        // The callee returns an f64, and a float parameter arrives as bits.
        let program = Program {
            functions: vec![
                function(0, vec![], vec![ValType::I32], insts, both),
                function(
                    1,
                    vec![ValType::F64],
                    vec![ValType::F64],
                    vec![f64c(6.25, 0)],
                    0,
                ),
                function(
                    2,
                    vec![ValType::F64],
                    vec![ValType::I32],
                    vec![f64c(1.5, 1), fcmp(0x61, 0, 1, 2)],
                    2,
                ),
            ],
        };
        let mut memory = vec![0u8; 4096];
        assert_eq!(run_memory(&program, &mut memory).expect("runs"), 2);
    }

    #[test]
    fn computes_42() {
        let program = Program {
            functions: vec![Function {
                index: 0,
                ty: FuncType {
                    params: vec![],
                    results: vec![ValType::I32],
                },
                entry: 0,
                blocks: vec![Block {
                    params: vec![],
                    param_types: vec![],
                    insts: vec![konst(40, 0), konst(2, 1), num(0x6A, [0, 1], 2)],
                    term: Terminator::Return(vec![Reg(2)]),
                }],
            }],
        };
        assert_eq!(run_program(&program, &[]), 42);
    }

    #[test]
    fn passes_arguments_and_multiplies() {
        // f(a, b) = a * 3 + b
        let program = Program {
            functions: vec![Function {
                index: 0,
                ty: FuncType {
                    params: vec![ValType::I32, ValType::I32],
                    results: vec![ValType::I32],
                },
                entry: 0,
                blocks: vec![Block {
                    params: vec![Reg(0), Reg(1)],
                    param_types: vec![ValType::I32, ValType::I32],
                    insts: vec![konst(3, 2), num(0x6C, [0, 2], 3), num(0x6A, [3, 1], 4)],
                    term: Terminator::Return(vec![Reg(4)]),
                }],
            }],
        };
        assert_eq!(run_program(&program, &[4, 5]), 17);
    }

    #[test]
    fn branches_to_the_larger_value() {
        let program = Program {
            functions: vec![Function {
                index: 0,
                ty: FuncType {
                    params: vec![ValType::I32, ValType::I32],
                    results: vec![ValType::I32],
                },
                entry: 0,
                blocks: vec![
                    Block {
                        params: vec![Reg(0), Reg(1)],
                        param_types: vec![ValType::I32, ValType::I32],
                        insts: vec![num(0x48, [0, 1], 2)],
                        term: Terminator::BrIf {
                            cond: Reg(2),
                            target: 1,
                            args: Vec::new(),
                            other: 2,
                        },
                    },
                    Block {
                        params: vec![],
                        param_types: vec![],
                        insts: vec![],
                        term: Terminator::Return(vec![Reg(1)]),
                    },
                    Block {
                        params: vec![],
                        param_types: vec![],
                        insts: vec![],
                        term: Terminator::Return(vec![Reg(0)]),
                    },
                ],
            }],
        };
        {
            let code = compile(&program, 0).expect("encodes");
            eprintln!("TEXT {:02X?}", code.text);
            let mut inst = [0u64; 64];
            let v = run(&code, 0, &[3, 9], &mut inst, &mut vec![0u8; 4096]).unwrap();
            eprintln!("RESULT {v}");
            assert_eq!(v, 9);
        }
        assert_eq!(run_program(&program, &[9, 3]), 9);
        assert_eq!(run_program(&program, &[7, 7]), 7);
    }

    #[test]
    fn calls_another_function() {
        // f0(a) = f1(a) + 1, f1(x) = x * 2
        let program = Program {
            functions: vec![
                Function {
                    index: 0,
                    ty: FuncType {
                        params: vec![ValType::I32],
                        results: vec![ValType::I32],
                    },
                    entry: 0,
                    blocks: vec![Block {
                        params: vec![Reg(0)],
                        param_types: vec![ValType::I32],
                        insts: vec![
                            Inst {
                                op: Op::Call(1),
                                src: vec![Reg(0)],
                                dst: vec![Reg(1)],
                                dst_ty: vec![ValType::I32],
                            },
                            konst(1, 2),
                            num(0x6A, [1, 2], 3),
                        ],
                        term: Terminator::Return(vec![Reg(3)]),
                    }],
                },
                Function {
                    index: 1,
                    ty: FuncType {
                        params: vec![ValType::I32],
                        results: vec![ValType::I32],
                    },
                    entry: 0,
                    blocks: vec![Block {
                        params: vec![Reg(0)],
                        param_types: vec![ValType::I32],
                        insts: vec![konst(2, 1), num(0x6C, [0, 1], 2)],
                        term: Terminator::Return(vec![Reg(2)]),
                    }],
                },
            ],
        };
        assert_eq!(run_program(&program, &[5]), 11);
    }

    #[test]
    fn spilled_values_survive() {
        // Twelve values that are all live at once: more than the nine integer
        // registers, so some of them live in the frame.
        let mut insts: Vec<Inst> = (0..12).map(|i| konst(i, i as u32)).collect();
        let mut acc = 0u32;
        for i in 1..12u32 {
            let dst = 12 + i;
            insts.push(num(0x6A, [acc, i], dst));
            acc = dst;
        }
        let program = Program {
            functions: vec![Function {
                index: 0,
                ty: FuncType {
                    params: vec![],
                    results: vec![ValType::I32],
                },
                entry: 0,
                blocks: vec![Block {
                    params: vec![],
                    param_types: vec![],
                    insts,
                    term: Terminator::Return(vec![Reg(acc)]),
                }],
            }],
        };
        assert_eq!(run_program(&program, &[]), 66);
    }

    #[test]
    fn globals_live_in_the_instance() {
        // g0 = 5; g1 = g0 + 1; return g1
        let program = Program {
            functions: vec![Function {
                index: 0,
                ty: FuncType {
                    params: vec![],
                    results: vec![ValType::I32],
                },
                entry: 0,
                blocks: vec![Block {
                    params: vec![],
                    param_types: vec![],
                    insts: vec![
                        konst(5, 0),
                        Inst {
                            op: Op::GlobalSet(0),
                            src: vec![Reg(0)],
                            dst: Vec::new(),
                            dst_ty: Vec::new(),
                        },
                        Inst {
                            op: Op::GlobalGet(0),
                            src: Vec::new(),
                            dst: vec![Reg(1)],
                            dst_ty: vec![ValType::I32],
                        },
                        konst(1, 2),
                        num(0x6A, [1, 2], 3),
                        Inst {
                            op: Op::GlobalSet(1),
                            src: vec![Reg(3)],
                            dst: Vec::new(),
                            dst_ty: Vec::new(),
                        },
                        Inst {
                            op: Op::GlobalGet(1),
                            src: Vec::new(),
                            dst: vec![Reg(4)],
                            dst_ty: vec![ValType::I32],
                        },
                    ],
                    term: Terminator::Return(vec![Reg(4)]),
                }],
            }],
        };
        let code = compile(&program, 0).expect("encodes");
        let mut instance = [0u64; 64];
        let mut memory = vec![0u8; 1 << 16];
        let v = run(&code, 0, &[], &mut instance, &mut memory).expect("runs");
        assert_eq!(v, 6);
        // Word 0 is the memory base, word 1 its size, word 2 the stack limit,
        // word 3 the trap code, words 4-5 the call table, word 6 the host
        // table, word 7 the grow hook and globals from 8.
        assert_eq!(instance[8], 5);
        assert_eq!(instance[9], 6);
    }

    fn one_block(insts: Vec<Inst>, result: u32) -> Program {
        Program {
            functions: vec![Function {
                index: 0,
                ty: FuncType {
                    params: vec![],
                    results: vec![ValType::I32],
                },
                entry: 0,
                blocks: vec![Block {
                    params: vec![],
                    param_types: vec![],
                    insts,
                    term: Terminator::Return(vec![Reg(result)]),
                }],
            }],
        }
    }

    fn address_inst(addr: u32, dst: u32) -> Inst {
        konst(addr as i32, dst)
    }

    fn store_at(op: StoreOp, value_reg: u32, addr_reg: u32) -> Inst {
        Inst {
            op: Op::Store(
                op,
                MemArg {
                    align: 0,
                    offset: 0,
                },
            ),
            src: vec![Reg(addr_reg), Reg(value_reg)],
            dst: Vec::new(),
            dst_ty: Vec::new(),
        }
    }

    fn load_at(op: LoadOp, addr_reg: u32, dst: u32, ty: ValType) -> Inst {
        Inst {
            op: Op::Load(
                op,
                MemArg {
                    align: 0,
                    offset: 0,
                },
            ),
            src: vec![Reg(addr_reg)],
            dst: vec![Reg(dst)],
            dst_ty: vec![ty],
        }
    }

    fn run_memory(program: &Program, memory: &mut [u8]) -> Result<u64, String> {
        let code = compile(program, 0).expect("encodes");
        let mut instance = [0u64; 64];
        run(&code, 0, &[], &mut instance, memory)
    }

    #[test]
    fn loads_and_stores_every_width() {
        let rows: Vec<(StoreOp, LoadOp, Const, ValType, u64)> = vec![
            (
                StoreOp::I32,
                LoadOp::I32,
                Const::I32(0x11223344),
                ValType::I32,
                0x11223344,
            ),
            (
                StoreOp::I32_8,
                LoadOp::I32S8,
                Const::I32(0xFF),
                ValType::I32,
                0xFFFF_FFFF,
            ),
            (
                StoreOp::I32_8,
                LoadOp::I32U8,
                Const::I32(0xFF),
                ValType::I32,
                0xFF,
            ),
            (
                StoreOp::I32_16,
                LoadOp::I32S16,
                Const::I32(0x8001),
                ValType::I32,
                0xFFFF_8001,
            ),
            (
                StoreOp::I32_16,
                LoadOp::I32U16,
                Const::I32(0x8001),
                ValType::I32,
                0x8001,
            ),
            (
                StoreOp::I64,
                LoadOp::I64,
                Const::I64(0x1122334455667788),
                ValType::I64,
                0x1122334455667788,
            ),
            (
                StoreOp::I64_8,
                LoadOp::I64S8,
                Const::I64(0x80),
                ValType::I64,
                0xFFFF_FFFF_FFFF_FF80,
            ),
            (
                StoreOp::I64_16,
                LoadOp::I64U16,
                Const::I64(0xBEEF),
                ValType::I64,
                0xBEEF,
            ),
            (
                StoreOp::I64_32,
                LoadOp::I64U32,
                Const::I64(0x1122334455667788),
                ValType::I64,
                0x55667788,
            ),
        ];
        for (store, load, value, ty, expected) in rows {
            let mut insts = vec![address_inst(0, 1)];
            let vreg = 2;
            insts.push(Inst {
                op: Op::Const(value),
                src: Vec::new(),
                dst: vec![Reg(vreg)],
                dst_ty: vec![ty],
            });
            insts.push(store_at(store, vreg, 1));
            insts.push(load_at(load, 1, 3, ty));
            let program = one_block(insts, 3);
            let mut memory = vec![0u8; 4096];
            let got = run_memory(&program, &mut memory).expect("runs");
            assert_eq!(got, expected, "{store:?} then {load:?}");
        }
    }

    #[test]
    fn sign_extension_on_load_from_a_known_memory() {
        let mut insts = vec![address_inst(0, 1)];
        insts.push(load_at(LoadOp::I64S32, 1, 2, ValType::I64));
        let program = one_program_result(insts, 2);
        let mut memory = vec![0u8; 4096];
        memory[..4].copy_from_slice(&0x8899AABBu32.to_le_bytes());
        let got = run_memory(&program, &mut memory).expect("runs");
        assert_eq!(got, 0xFFFF_FFFF_8899_AABB);
    }

    fn one_program_result(insts: Vec<Inst>, result: u32) -> Program {
        Program {
            functions: vec![Function {
                index: 0,
                ty: FuncType {
                    params: vec![],
                    results: vec![ValType::I64],
                },
                entry: 0,
                blocks: vec![Block {
                    params: vec![],
                    param_types: vec![],
                    insts,
                    term: Terminator::Return(vec![Reg(result)]),
                }],
            }],
        }
    }

    #[test]
    fn out_of_bounds_traps() {
        // Read the last two bytes as an i32: the check has to fire.
        let insts = vec![
            address_inst(4094, 1),
            load_at(LoadOp::I32, 1, 2, ValType::I32),
        ];
        let program = one_block(insts, 2);
        let mut memory = vec![0u8; 4096];
        let err = run_memory(&program, &mut memory).expect_err("must trap");
        assert!(err.contains("trap 1"), "{err}");

        // And a store past the end.
        let mut insts = vec![address_inst(4096, 1)];
        insts.push(Inst {
            op: Op::Const(Const::I32(1)),
            src: Vec::new(),
            dst: vec![Reg(2)],
            dst_ty: vec![ValType::I32],
        });
        insts.push(store_at(StoreOp::I32, 2, 1));
        insts.push(address_inst(0, 3));
        let program = one_block(insts, 3);
        assert!(run_memory(&program, &mut memory).is_err());
    }

    #[test]
    fn memory_fill_and_copy_stay_inside() {
        // fill 0..16 with 'A', copy it to 32, then read byte 47.
        let mut insts = vec![
            address_inst(0, 1),
            Inst {
                op: Op::Const(Const::I32(0x41)),
                src: Vec::new(),
                dst: vec![Reg(2)],
                dst_ty: vec![ValType::I32],
            },
            Inst {
                op: Op::Const(Const::I32(16)),
                src: Vec::new(),
                dst: vec![Reg(3)],
                dst_ty: vec![ValType::I32],
            },
            Inst {
                op: Op::MemoryFill,
                src: vec![Reg(1), Reg(2), Reg(3)],
                dst: Vec::new(),
                dst_ty: Vec::new(),
            },
            address_inst(32, 4),
            address_inst(0, 5),
            address_inst(16, 5),
            Inst {
                op: Op::Const(Const::I32(16)),
                src: Vec::new(),
                dst: vec![Reg(6)],
                dst_ty: vec![ValType::I32],
            },
            address_inst(16, 6),
        ];
        // memory.copy dst=4, src=5, len=6 -- use fresh registers for clarity.
        insts.retain(|i| i.dst.first() != Some(&Reg(5)));
        insts.push(address_inst(0, 5));
        insts.push(Inst {
            op: Op::MemoryCopy,
            src: vec![Reg(4), Reg(5), Reg(6)],
            dst: Vec::new(),
            dst_ty: Vec::new(),
        });
        insts.push(address_inst(47, 7));
        insts.push(load_at(LoadOp::I32U8, 7, 8, ValType::I32));
        let program = one_block(insts, 8);
        let mut memory = vec![0u8; 4096];
        let got = run_memory(&program, &mut memory).expect("runs");
        assert_eq!(got, 0x41);
    }

    #[test]
    fn memory_size_and_grow() {
        // memory.size with 65536 bytes of memory is one page.
        let size = one_block(
            vec![Inst {
                op: Op::MemorySize,
                src: Vec::new(),
                dst: vec![Reg(0)],
                dst_ty: vec![ValType::I32],
            }],
            0,
        );
        let mut memory = vec![0u8; 65536];
        assert_eq!(run_memory(&size, &mut memory).expect("runs"), 1);

        // There is no allocator until the runtime arrives, so grow fails with
        // -1, which the specification allows.
        let grow = one_block(
            vec![
                konst(1, 0),
                Inst {
                    op: Op::MemoryGrow,
                    src: vec![Reg(0)],
                    dst: vec![Reg(1)],
                    dst_ty: vec![ValType::I32],
                },
            ],
            1,
        );
        assert_eq!(run_memory(&grow, &mut memory).expect("runs"), 0xFFFF_FFFF);
    }

    #[test]
    fn bounds_check_uses_the_offset_not_the_base() {
        // At run time the instance's word 0 is a real pointer, so a check that
        // compares the absolute address to the size traps on every access.
        let insts = vec![
            address_inst(0, 1),
            Inst {
                op: Op::Const(Const::I32(7)),
                src: Vec::new(),
                dst: vec![Reg(2)],
                dst_ty: vec![ValType::I32],
            },
            store_at(StoreOp::I32, 2, 1),
            load_at(LoadOp::I32, 1, 3, ValType::I32),
        ];
        let program = one_block(insts, 3);
        let code = compile(&program, 0).expect("encodes");
        let mut instance = [0u64; 64];
        instance[0] = 1024;
        let mut memory = vec![0u8; 8192];
        let got = run(&code, 0, &[], &mut instance, &mut memory).expect("runs");
        assert_eq!(got, 7);
        assert_eq!(&memory[1024..1028], &7i32.to_le_bytes());

        // One byte past the end still traps with a non-zero base.
        let insts = vec![
            address_inst(8189, 1),
            Inst {
                op: Op::Const(Const::I32(7)),
                src: Vec::new(),
                dst: vec![Reg(2)],
                dst_ty: vec![ValType::I32],
            },
            store_at(StoreOp::I32, 2, 1),
            address_inst(0, 3),
        ];
        let program = one_block(insts, 3);
        let code = compile(&program, 0).expect("encodes");
        let err = run(&code, 0, &[], &mut instance, &mut memory).expect_err("must trap");
        assert!(err.contains("trap 1"), "{err}");
    }
    #[test]
    fn division_traps_instead_of_faulting() {
        let div =
            |a: i32, b: i32| one_block(vec![konst(a, 0), konst(b, 1), num(0x6D, [0, 1], 2)], 2);
        let mut memory = vec![0u8; 4096];
        let err = run_memory(&div(7, 0), &mut memory).expect_err("must trap");
        assert!(err.contains("trap 3"), "{err}");
        let err = run_memory(&div(i32::MIN, -1), &mut memory).expect_err("must trap");
        assert!(err.contains("trap 4"), "{err}");
        assert_eq!(run_memory(&div(7, 2), &mut memory).expect("runs"), 3);
    }

    #[test]
    fn unreachable_traps_with_its_own_code() {
        let program = Program {
            functions: vec![Function {
                index: 0,
                ty: FuncType {
                    params: vec![],
                    results: vec![],
                },
                entry: 0,
                blocks: vec![Block {
                    params: vec![],
                    param_types: vec![],
                    insts: vec![],
                    term: Terminator::Unreachable,
                }],
            }],
        };
        let mut memory = vec![0u8; 4096];
        let err = run_memory(&program, &mut memory).expect_err("must trap");
        assert!(err.contains("trap 2"), "{err}");
    }

    #[test]
    fn runaway_recursion_stops_at_the_stack_limit() {
        let program = Program {
            functions: vec![Function {
                index: 0,
                ty: FuncType {
                    params: vec![],
                    results: vec![],
                },
                entry: 0,
                blocks: vec![Block {
                    params: vec![],
                    param_types: vec![],
                    insts: vec![Inst {
                        op: Op::Call(0),
                        src: vec![],
                        dst: vec![],
                        dst_ty: vec![],
                    }],
                    term: Terminator::Return(vec![]),
                }],
            }],
        };
        let code = compile(&program, 0).expect("encodes");
        let mut instance = [0u64; 64];
        // Word 2 is the lowest stack address the generated code may use.
        instance[2] = (STACK - 8192) as u64;
        let mut memory = vec![0u8; 4096];
        let err = run(&code, 0, &[], &mut instance, &mut memory).expect_err("must trap");
        assert!(err.contains("trap 5"), "{err}");
    }

    #[test]
    fn memory_copy_checks_both_ranges() {
        // Copy 16 bytes from 4090: the source runs past the end.
        let insts = vec![
            konst(0, 0),
            konst(4090, 1),
            konst(16, 2),
            Inst {
                op: Op::MemoryCopy,
                src: vec![Reg(0), Reg(1), Reg(2)],
                dst: vec![],
                dst_ty: vec![],
            },
        ];
        let program = one_block(insts, 0);
        let mut memory = vec![0u8; 4096];
        let err = run_memory(&program, &mut memory).expect_err("must trap");
        assert!(err.contains("trap 1"), "{err}");
    }
    /// xorshift64*: the same small generator the engine fuzzer uses.
    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
        }

        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }
    }

    fn leb(mut v: u32, out: &mut Vec<u8>) {
        loop {
            let b = (v & 0x7F) as u8;
            v >>= 7;
            if v == 0 {
                out.push(b);
                return;
            }
            out.push(b | 0x80);
        }
    }

    fn sleb(mut v: i32, out: &mut Vec<u8>) {
        loop {
            let b = (v & 0x7F) as u8;
            v >>= 7;
            let done = (v == 0 && b & 0x40 == 0) || (v == -1 && b & 0x40 != 0);
            out.push(if done { b } else { b | 0x80 });
            if done {
                return;
            }
        }
    }

    /// A module from `(section id, body)` pairs: magic, version, then each
    /// section with its length.
    fn module(sections: &[(u8, Vec<u8>)]) -> Vec<u8> {
        let mut out = vec![0x00, b'a', b's', b'm', 1, 0, 0, 0];
        for (id, body) in sections {
            out.push(*id);
            leb(body.len() as u32, &mut out);
            out.extend_from_slice(body);
        }
        out
    }

    fn vec_of(items: &[u32]) -> Vec<u8> {
        let mut out = Vec::new();
        leb(items.len() as u32, &mut out);
        for i in items {
            leb(*i, &mut out);
        }
        out
    }

    fn types(entries: &[&[u8]]) -> Vec<u8> {
        let mut out = Vec::new();
        leb(entries.len() as u32, &mut out);
        for e in entries {
            out.extend_from_slice(e);
        }
        out
    }

    /// One code entry with `locals` i32 locals and the given instruction bytes.
    fn body(locals: u32, code: &[u8]) -> Vec<u8> {
        let mut entry = Vec::new();
        leb(locals, &mut entry);
        if locals > 0 {
            entry.push(1);
            entry.push(0x7f);
        }
        entry.extend_from_slice(code);
        entry.push(0x0b);
        let mut out = Vec::new();
        leb(entry.len() as u32, &mut out);
        out.extend_from_slice(&entry);
        out
    }

    fn code(bodies: &[Vec<u8>]) -> Vec<u8> {
        let mut out = Vec::new();
        leb(bodies.len() as u32, &mut out);
        for b in bodies {
            out.extend_from_slice(b);
        }
        out
    }

    fn memory(min: u32) -> Vec<u8> {
        let mut out = vec![1, 0];
        leb(min, &mut out);
        out
    }

    fn global_i32(init: i32) -> Vec<u8> {
        let mut out = vec![1, 0x7f, 1, 0x41];
        sleb(init, &mut out);
        out.push(0x0b);
        out
    }

    /// Four modules that need no host function and no `call_indirect`, and
    /// between them cover loops, calls, globals, memory, bulk memory,
    /// division, select, rotations and 64-bit shifts -- everything the
    /// backends implement today.
    fn fuzz_seeds() -> Vec<(&'static str, Vec<u8>)> {
        let t_param = &[0x60, 1, 0x7f, 1, 0x7f][..]; // (i32) -> i32
        let t_none = &[0x60, 0, 1, 0x7f][..]; // () -> i32

        // sum(0..n) in a loop, then store a global and add a loaded value.
        let sum = body(
            1,
            &[
                0x02, 0x40, // block
                0x03, 0x40, // loop
                0x20, 0x00, // local.get 0
                0x45, // i32.eqz
                0x0d, 0x01, // br_if 1
                0x20, 0x01, // local.get 1
                0x20, 0x00, // local.get 0
                0x6a, // i32.add
                0x21, 0x01, // local.set 1
                0x20, 0x00, // local.get 0
                0x41, 0x01, // i32.const 1
                0x6b, // i32.sub
                0x21, 0x00, // local.set 0
                0x0c, 0x00, // br 0
                0x0b, // end loop
                0x0b, // end block
                0x20, 0x01, // local.get 1
            ],
        );
        let main_sum = body(
            0,
            &[
                0x41, 0x05, // i32.const 5
                0x24, 0x00, // global.set 0
                0x41, 0x00, // i32.const 0
                0x23, 0x00, // global.get 0
                0x36, 0x02, 0x00, // i32.store
                0x41, 0x03, // i32.const 3
                0x10, 0x00, // call 0
                0x41, 0x00, // i32.const 0
                0x28, 0x02, 0x00, // i32.load
                0x6a, // i32.add
            ],
        );
        let loops = module(&[
            (1, types(&[t_param, t_none])),
            (3, vec_of(&[0, 1])),
            (5, memory(1)),
            (6, global_i32(0)),
            (10, code(&[sum, main_sum])),
        ]);

        // fak(n) = n <= 1 ? 1 : n * fak(n - 1), plus 7 / 2 through memory.
        let fak = body(
            0,
            &[
                0x20, 0x00, 0x41, 0x01, 0x4c, // n <= 1
                0x04, 0x7f, // if (result i32)
                0x41, 0x01, // 1
                0x05, // else
                0x20, 0x00, // n
                0x20, 0x00, 0x41, 0x01, 0x6b, 0x10, 0x00, 0x6c, // n * fak(n - 1)
                0x0b, // end if
            ],
        );
        let main_div = body(
            0,
            &[
                0x41, 0x00, 0x41, 0x07, 0x41, 0x02, 0x6d, 0x36, 0x02, 0x00, // mem[0] = 7 / 2
                0x41, 0x00, 0x28, 0x02, 0x00, // i32.load 0
                0x41, 0x05, 0x10, 0x00, // fak(5)
                0x6a, // i32.add
            ],
        );
        let recursion = module(&[
            (1, types(&[t_param, t_none])),
            (3, vec_of(&[0, 1])),
            (5, memory(1)),
            (6, global_i32(0)),
            (10, code(&[fak, main_div])),
        ]);

        // Fill 16 bytes, copy them, and read one back.
        let bulk = body(
            0,
            &[
                0x41, 0x00, 0x41, 0x2a, 0x41, 0x10, 0xfc, 0x0b, 0x00, // fill(0, 42, 16)
                0x41, 0x20, 0x41, 0x00, 0x41, 0x10, 0xfc, 0x0a, 0x00, 0x00, // copy(32, 0, 16)
                0x41, 0x2f, 0x2d, 0x00, 0x00, // i32.load8_u 47
            ],
        );
        let bulk = module(&[
            (1, types(&[t_none])),
            (3, vec_of(&[0])),
            (5, memory(1)),
            (10, code(&[bulk])),
        ]);

        // select, a rotation, and a 64-bit shift wrapped back to i32.
        let mixed = body(
            0,
            &[
                0x41, 0x01, 0x41, 0x02, 0x41, 0x00, 0x1b, // select
                0x41, 0x03, 0x77, // i32.rotl 3
                0x42, 0x01, 0x42, 0x3f, 0x86, // i64.const 1 << 63
                0xa7, // i32.wrap_i64
                0x6a, // i32.add
            ],
        );
        let mixed = module(&[
            (1, types(&[t_none])),
            (3, vec_of(&[0])),
            (5, memory(1)),
            (10, code(&[mixed])),
        ]);

        vec![
            ("loop", loops),
            ("recursion", recursion),
            ("bulk", bulk),
            ("mixed", mixed),
        ]
    }

    /// The seeds themselves must be valid, compile on both backends and run;
    /// otherwise the fuzzer would only be measuring its own bad bytes.
    #[test]
    fn module_seeds_compile_and_run() {
        for (name, wasm) in fuzz_seeds() {
            let module = varde_wasm::decode(&wasm).unwrap_or_else(|e| panic!("{name}: {e:?}"));
            varde_wasm::validate(&module).unwrap_or_else(|e| panic!("{name}: {e:?}"));
            let program = varde_aot::lower(&module).unwrap_or_else(|e| panic!("{name}: {e}"));
            let code = compile(&program, 0).unwrap_or_else(|e| panic!("{name}: {e}"));
            varde_aot::aarch64::compile(&program, 0).unwrap_or_else(|e| panic!("{name}: {e}"));
            let fun = program
                .functions
                .iter()
                .find(|f| f.ty.params.is_empty())
                .unwrap_or_else(|| panic!("{name}: no zero-parameter function"))
                .index;
            let mut instance = vec![0u64; 1024];
            let mut memory = vec![0u8; 1 << 16];
            run(&code, fun, &[], &mut instance, &mut memory)
                .unwrap_or_else(|e| panic!("{name}: {e}"));
        }
    }

    /// Task 6: a mutated module may be rejected anywhere along the way, but
    /// whatever gets through must run to a result or a trap -- never a crash,
    /// a hang or a panic in the generated code.
    #[test]
    fn fuzz_mutants_never_crash_the_generated_code() {
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        let (mut seeds, mut compiled, mut returned, mut trapped, mut looped) = (0, 0, 0, 0, 0);
        for (name, wasm) in fuzz_seeds() {
            let mut used = false;
            for _ in 0..200 {
                let mut bytes = wasm.clone();
                for _ in 0..1 + rng.below(4) {
                    match rng.below(3) {
                        0 => {
                            let i = rng.below(bytes.len());
                            bytes[i] ^= 1 << rng.below(8);
                        }
                        1 => {
                            let i = rng.below(bytes.len());
                            bytes[i] = rng.below(256) as u8;
                        }
                        _ => {
                            let n = 1 + rng.below(bytes.len());
                            bytes.truncate(n);
                        }
                    }
                }
                let Ok(module) = varde_wasm::decode(&bytes) else {
                    continue;
                };
                if varde_wasm::validate(&module).is_err() {
                    continue;
                }
                let Ok(program) = varde_aot::lower(&module) else {
                    continue;
                };
                let Ok(code) = compile(&program, 0) else {
                    continue;
                };
                // ARM64 has to encode the same program without panicking.
                if varde_aot::aarch64::compile(&program, 0).is_err() {
                    continue;
                }
                if code.entries.first().copied().flatten().is_none() {
                    continue;
                }
                compiled += 1;
                used = true;
                // Word 2 is the stack limit: a mutant whose base case vanished
                // then traps instead of running off the emulator stack.
                let mut instance = vec![0u64; 1024];
                instance[2] = (STACK - 4096) as u64;
                let mut memory = vec![0u8; 1 << 16];
                match run(&code, 0, &[], &mut instance, &mut memory) {
                    Ok(_) => returned += 1,
                    Err(e) if e.starts_with("trap ") => trapped += 1,
                    Err(e) if e.contains("ran out of steps") => looped += 1,
                    Err(e) => panic!("{name}: the generated code did not run: {e}"),
                }
            }
            if used {
                seeds += 1;
            }
        }
        println!(
            "fuzz: {seeds} seeds, {compiled} mutants compiled, {returned} returned, {trapped} trapped, {looped} ran out of steps"
        );
        assert!(
            compiled > 0,
            "no mutant got through validation and lowering"
        );
    }
    /// A table entry is (type index, code address); the emulator reads it from
    /// the same memory the linear accesses use.
    fn table_entry(memory: &mut [u8], at: usize, ty: u64, addr: u64) {
        memory[at..at + 8].copy_from_slice(&ty.to_le_bytes());
        memory[at + 8..at + 16].copy_from_slice(&addr.to_le_bytes());
    }

    fn indirect_program() -> Program {
        let callee = Function {
            index: 0,
            ty: FuncType {
                params: vec![ValType::I32],
                results: vec![ValType::I32],
            },
            entry: 0,
            blocks: vec![Block {
                params: vec![Reg(0)],
                param_types: vec![ValType::I32],
                insts: vec![konst(1, 1), num(0x6A, [0, 1], 2)],
                term: Terminator::Return(vec![Reg(2)]),
            }],
        };
        let caller = Function {
            index: 1,
            ty: FuncType {
                params: vec![],
                results: vec![ValType::I32],
            },
            entry: 0,
            blocks: vec![Block {
                params: vec![],
                param_types: vec![],
                insts: vec![
                    konst(41, 0),
                    konst(0, 1),
                    Inst {
                        op: Op::CallIndirect { ty: 0, table: 0 },
                        src: vec![Reg(0), Reg(1)],
                        dst: vec![Reg(2)],
                        dst_ty: vec![ValType::I32],
                    },
                ],
                term: Terminator::Return(vec![Reg(2)]),
            }],
        };
        Program {
            functions: vec![callee, caller],
        }
    }

    #[test]
    fn indirect_calls_are_checked() {
        let program = indirect_program();
        let code = compile(&program, 0).expect("encodes");
        let entry = code.entries[0].expect("the callee has code") as u64;
        let mut memory = vec![0u8; 4096];
        let mut instance = vec![0u64; 1024];
        instance[4] = 1024;
        instance[5] = 1;

        table_entry(&mut memory, 1024, 0, entry);
        assert_eq!(
            run(&code, 1, &[], &mut instance, &mut memory).expect("runs"),
            42
        );

        // A different signature smells the same to the hardware, so the type
        // index is checked before the call.
        table_entry(&mut memory, 1024, 1, entry);
        let err = run(&code, 1, &[], &mut instance, &mut memory).expect_err("must trap");
        assert!(err.contains("trap 7"), "{err}");

        // And an index outside the table traps as well.
        table_entry(&mut memory, 1024, 0, entry);
        instance[5] = 0;
        let err = run(&code, 1, &[], &mut instance, &mut memory).expect_err("must trap");
        assert!(err.contains("trap 6"), "{err}");
    }
}
