// SPDX-License-Identifier: Apache-2.0
//! D41: an x86-64 emulator for the subset the encoder emits.
//!
//! It lives in the tests, is written against the manual rather than against
//! the encoder, and refuses anything it does not know. Together with the
//! instruction-byte tests it is how x86-64 is proven on an ARM64 machine.
//! The instance table stands in for `r15`: word 0 is the memory base, word 1
//! its size, word 2 the stack limit and word 3 the trap code, so the globals
//! start at word 4.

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

struct Emu {
    r: [u64; 16],
    stack: Vec<u8>,
    memory: Vec<u8>,
    instance: Vec<u64>,
    text: Vec<u8>,
    rip: usize,
    /// The last `cmp a, b` (and `sub`, which sets the same flags).
    flags: (u64, u64, bool),
}

impl Emu {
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

    fn condition(&self, cc: u8) -> bool {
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
        if first == 0x66 {
            size16 = true;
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
                self.flags = (a, b, rex.w);
            }
            0x85 => {
                let (reg, rm) = self.modrm(&rex);
                let a = self.read(rm, rex.w);
                let b = self.r[reg as usize];
                self.flags = (a & b, 0, rex.w);
            }
            0xFF => {
                let (ext, rm) = self.modrm(&rex);
                let v = self.read(rm, rex.w);
                match ext {
                    0 => self.write(rm, v.wrapping_add(1), rex.w),
                    1 => self.write(rm, v.wrapping_sub(1), rex.w),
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
                    self.flags = (a, b, rex.w);
                } else {
                    let r = self.alu(op, a, b, rex.w);
                    self.write(rm, r, rex.w);
                    if op == 0x29 {
                        self.flags = (a, b, rex.w);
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
                    7 => self.flags = (a, imm, rex.w),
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
    let mut emu = Emu {
        r: [0; 16],
        stack: vec![0; STACK],
        memory: memory.to_vec(),
        instance: instance.to_vec(),
        text: code.text.clone(),
        rip: 0,
        flags: (0, 0, true),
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
    for _ in 0..2_000_000 {
        if emu.exec()? == Step::Done {
            instance.copy_from_slice(&emu.instance);
            memory.copy_from_slice(&emu.memory);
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
        // word 3 the trap code and globals from word 4.
        assert_eq!(instance[4], 5);
        assert_eq!(instance[5], 6);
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
}
