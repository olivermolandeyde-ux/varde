// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Compile-time evaluation (V11.13, D167): an interpreter for the IR.
//!
//! `comptime expr` is lowered to a function of its own that takes nothing
//! and returns the value. When the whole module has been lowered, this
//! machine runs that function on the module's initial memory and globals,
//! and the call is replaced by the constant it returned. The code is pure
//! (§13), so nothing it does can be seen except its result.
//!
//! Every value is an `i64`: an `i32` sign-extended, an `f64` as its bits.
//! The limits are counted the same way in `compiler/comptime.varde`, so
//! both compilers stop at the same place.

use crate::ir::{BlockType, DATA_BASE, FuncId, GlobalId, Instr, Mem, Module, Op, ValType};

/// Instructions one evaluation may run.
pub const STEP_LIMIT: u64 = 10_000_000;
/// Calls that may be open at once.
pub const DEPTH_LIMIT: usize = 250;
/// Memory one evaluation may grow to, in pages of 64 KiB.
const MAX_PAGES: usize = 1024;
const PAGE: usize = 65536;

/// Why code trapped, as far as the user is told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trap {
    DivideByZero,
    Overflow,
    /// A failed check: an index out of range, an unwrapped nil, a number
    /// that does not fit its type, or anything else that traps.
    Check,
    /// An error was thrown.
    Thrown,
}

/// What running a function came to.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// The constant the function returned.
    Value(Instr),
    /// The code trapped, or threw an error.
    Trap(Trap),
    /// The step or call limit was reached.
    TooLong,
    /// The code uses something the machine does not run (a host call).
    Unsupported,
}

/// How an instruction list ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flow {
    Next,
    /// Out of this many more enclosing blocks.
    Br(u32),
    Return,
    /// A trap, the limit or an unsupported instruction: `Machine::stop`.
    Stop,
}

pub struct Machine<'m> {
    m: &'m Module,
    /// The global that holds the error being thrown, or 0.
    err: usize,
    mem: Vec<u8>,
    globals: Vec<i64>,
    stack: Vec<i64>,
    steps: u64,
    depth: usize,
    stop: Option<Outcome>,
    /// The function a trap happened in.
    current: String,
}

fn canonical_nan(v: f64) -> f64 {
    if v.is_nan() { f64::NAN } else { v }
}

fn bits(v: f64) -> i64 {
    canonical_nan(v).to_bits() as i64
}

fn float(v: i64) -> f64 {
    f64::from_bits(v as u64)
}

fn truth(b: bool) -> i64 {
    i64::from(b)
}

impl<'m> Machine<'m> {
    /// A machine on the module's memory as the program starts.
    pub fn new(m: &'m Module, err: GlobalId) -> Self {
        let mut mem = vec![0u8; m.memory_pages as usize * PAGE];
        let at = DATA_BASE as usize;
        if at + m.data.len() <= mem.len() {
            mem[at..at + m.data.len()].copy_from_slice(&m.data);
        }
        let globals = m
            .globals
            .iter()
            .map(|g| match g.init {
                Instr::I32Const(v) => i64::from(v),
                Instr::I64Const(v) => v,
                Instr::F64Const(v) => bits(v),
                _ => 0,
            })
            .collect();
        Machine {
            m,
            err: err.0 as usize,
            mem,
            globals,
            stack: Vec::new(),
            steps: 0,
            depth: 0,
            stop: None,
            current: String::new(),
        }
    }

    /// Runs a function of no parameters and one result.
    pub fn run(&mut self, f: FuncId) -> Outcome {
        self.steps = 0;
        self.depth = 0;
        self.stop = None;
        self.stack.clear();
        // The error register: a function that throws leaves it set.
        self.globals[self.err] = 0;
        self.call(f);
        if let Some(out) = self.stop.take() {
            return out;
        }
        let ty = self.m.func(f).results.first().copied();
        let v = self.stack.pop().unwrap_or(0);
        if self.globals[self.err] != 0 {
            return Outcome::Trap(Trap::Thrown);
        }
        match ty {
            Some(ValType::I32) => Outcome::Value(Instr::I32Const(v as i32)),
            Some(ValType::I64) => Outcome::Value(Instr::I64Const(v)),
            Some(ValType::F64) => Outcome::Value(Instr::F64Const(float(v))),
            None => Outcome::Unsupported,
        }
    }

    fn halt(&mut self, out: Outcome) -> Flow {
        if self.stop.is_none() {
            self.stop = Some(out);
        }
        Flow::Stop
    }

    fn trap(&mut self, why: &str) -> Flow {
        // The runtime's checked arithmetic traps with `unreachable`.
        let kind = if why == "integer divide by zero" {
            Trap::DivideByZero
        } else if why == "integer overflow"
            || (why == "unreachable" && self.current.ends_with("_ovf"))
        {
            Trap::Overflow
        } else {
            Trap::Check
        };
        self.halt(Outcome::Trap(kind))
    }

    fn pop(&mut self) -> i64 {
        self.stack.pop().unwrap_or(0)
    }

    fn call(&mut self, id: FuncId) -> Flow {
        if self.depth >= DEPTH_LIMIT {
            return self.halt(Outcome::TooLong);
        }
        let m = self.m;
        let Some(func) = m.funcs.get(id.0 as usize) else {
            return self.trap("undefined function");
        };
        let at = self.stack.len().saturating_sub(func.params.len());
        let mut locals: Vec<i64> = self.stack.split_off(at);
        locals.resize(func.params.len() + func.locals.len(), 0);
        let base = self.stack.len();
        let outer = std::mem::replace(&mut self.current, func.name.clone());
        self.depth += 1;
        let flow = self.exec(&func.body, &mut locals);
        self.depth -= 1;
        self.current = outer;
        if flow == Flow::Stop {
            return flow;
        }
        // The results are the top of the stack; drop what is under them.
        let keep = func.results.len();
        let top = self.stack.len();
        if top > base + keep {
            self.stack.drain(base..top - keep);
        }
        Flow::Next
    }

    /// A block, loop or `if` arm: the result stays, the rest goes.
    fn block(&mut self, bt: BlockType, body: &[Instr], is_loop: bool, locals: &mut [i64]) -> Flow {
        let base = self.stack.len();
        loop {
            let flow = self.exec(body, locals);
            match flow {
                Flow::Next => return Flow::Next,
                Flow::Br(0) if is_loop => {
                    self.stack.truncate(base);
                }
                Flow::Br(0) => {
                    self.unwind(bt, base);
                    return Flow::Next;
                }
                Flow::Br(n) => return Flow::Br(n - 1),
                other => return other,
            }
        }
    }

    fn unwind(&mut self, bt: BlockType, base: usize) {
        match bt {
            BlockType::Empty => self.stack.truncate(base),
            BlockType::Value(_) => {
                let v = self.pop();
                self.stack.truncate(base);
                self.stack.push(v);
            }
        }
    }

    fn exec(&mut self, body: &[Instr], locals: &mut [i64]) -> Flow {
        for i in body {
            self.steps += 1;
            if self.steps > STEP_LIMIT {
                return self.halt(Outcome::TooLong);
            }
            let flow = self.instr(i, locals);
            if flow != Flow::Next {
                return flow;
            }
        }
        Flow::Next
    }

    fn address(&mut self, offset: u32, size: usize) -> Option<usize> {
        let base = self.pop() as u32 as usize;
        let at = base + offset as usize;
        (at + size <= self.mem.len()).then_some(at)
    }

    fn instr(&mut self, i: &Instr, locals: &mut [i64]) -> Flow {
        match i {
            Instr::Unreachable => return self.trap("unreachable"),
            Instr::Nop => {}
            Instr::Block(bt, body) => return self.block(*bt, body, false, locals),
            Instr::Loop(bt, body) => return self.block(*bt, body, true, locals),
            Instr::If(bt, then, els) => {
                let c = self.pop();
                let arm = if c as i32 != 0 { then } else { els };
                return self.block(*bt, arm, false, locals);
            }
            Instr::Br(n) => return Flow::Br(*n),
            Instr::BrIf(n) => {
                if self.pop() as i32 != 0 {
                    return Flow::Br(*n);
                }
            }
            Instr::Return => return Flow::Return,
            Instr::Call(f) => return self.call(*f),
            Instr::CallImport(_) => return self.halt(Outcome::Unsupported),
            Instr::CallIndirect { .. } => {
                let at = self.pop() as u32 as usize;
                let Some(f) = self.m.table.get(at).copied() else {
                    return self.trap("undefined element");
                };
                return self.call(f);
            }
            Instr::Drop => {
                self.pop();
            }
            Instr::Select => {
                let c = self.pop();
                let b = self.pop();
                let a = self.pop();
                self.stack.push(if c as i32 != 0 { a } else { b });
            }
            Instr::LocalGet(n) => self.stack.push(locals[*n as usize]),
            Instr::LocalSet(n) => locals[*n as usize] = self.pop(),
            Instr::LocalTee(n) => locals[*n as usize] = self.stack.last().copied().unwrap_or(0),
            Instr::GlobalGet(g) => self.stack.push(self.globals[g.0 as usize]),
            Instr::GlobalSet(g) => self.globals[g.0 as usize] = self.pop(),
            Instr::Load(mem, offset) => return self.load(*mem, *offset),
            Instr::Store(mem, offset) => return self.store(*mem, *offset),
            Instr::MemorySize => self.stack.push((self.mem.len() / PAGE) as i64),
            Instr::MemoryGrow => {
                let by = self.pop() as u32 as usize;
                let have = self.mem.len() / PAGE;
                if have + by > MAX_PAGES {
                    self.stack.push(-1);
                } else {
                    self.mem.resize((have + by) * PAGE, 0);
                    self.stack.push(have as i64);
                }
            }
            Instr::MemoryCopy => {
                let len = self.pop() as u32 as usize;
                let src = self.pop() as u32 as usize;
                let dst = self.pop() as u32 as usize;
                if src + len > self.mem.len() || dst + len > self.mem.len() {
                    return self.trap("out of bounds memory access");
                }
                self.mem.copy_within(src..src + len, dst);
            }
            Instr::I32Const(v) => self.stack.push(i64::from(*v)),
            Instr::I64Const(v) => self.stack.push(*v),
            Instr::F64Const(v) => self.stack.push(bits(*v)),
            Instr::Op(op) => return self.op(*op),
        }
        Flow::Next
    }

    fn load(&mut self, mem: Mem, offset: u32) -> Flow {
        let size = match mem {
            Mem::I32 => 4,
            Mem::I64 | Mem::F64 => 8,
            Mem::I32U8 | Mem::I32Store8 => 1,
        };
        let Some(at) = self.address(offset, size) else {
            return self.trap("out of bounds memory access");
        };
        let b = &self.mem[at..at + size];
        let v = match mem {
            Mem::I32 => i64::from(i32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            Mem::I64 | Mem::F64 => {
                i64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])
            }
            Mem::I32U8 | Mem::I32Store8 => i64::from(b[0]),
        };
        self.stack.push(v);
        Flow::Next
    }

    fn store(&mut self, mem: Mem, offset: u32) -> Flow {
        let v = self.pop();
        let size = match mem {
            Mem::I32 => 4,
            Mem::I64 | Mem::F64 => 8,
            Mem::I32U8 | Mem::I32Store8 => 1,
        };
        let Some(at) = self.address(offset, size) else {
            return self.trap("out of bounds memory access");
        };
        let bytes = v.to_le_bytes();
        self.mem[at..at + size].copy_from_slice(&bytes[..size]);
        Flow::Next
    }

    fn op(&mut self, op: Op) -> Flow {
        use Op::*;
        match op {
            // Comparisons that give an `i32`.
            I32Eqz | I64Eqz => {
                let a = self.pop();
                let a = if op == I32Eqz { i64::from(a as i32) } else { a };
                self.stack.push(truth(a == 0));
            }
            I32Eq | I32Ne | I32LtS | I32LtU | I32GtS | I32GtU | I32LeS | I32LeU | I32GeS
            | I32GeU => {
                let b = self.pop() as i32;
                let a = self.pop() as i32;
                let r = match op {
                    I32Eq => a == b,
                    I32Ne => a != b,
                    I32LtS => a < b,
                    I32LtU => (a as u32) < b as u32,
                    I32GtS => a > b,
                    I32GtU => a as u32 > b as u32,
                    I32LeS => a <= b,
                    I32LeU => a as u32 <= b as u32,
                    I32GeS => a >= b,
                    _ => a as u32 >= b as u32,
                };
                self.stack.push(truth(r));
            }
            I64Eq | I64Ne | I64LtS | I64LtU | I64GtS | I64GtU | I64LeS | I64LeU | I64GeS
            | I64GeU => {
                let b = self.pop();
                let a = self.pop();
                let r = match op {
                    I64Eq => a == b,
                    I64Ne => a != b,
                    I64LtS => a < b,
                    I64LtU => (a as u64) < b as u64,
                    I64GtS => a > b,
                    I64GtU => a as u64 > b as u64,
                    I64LeS => a <= b,
                    I64LeU => a as u64 <= b as u64,
                    I64GeS => a >= b,
                    _ => a as u64 >= b as u64,
                };
                self.stack.push(truth(r));
            }
            F64Eq | F64Ne | F64Lt | F64Gt | F64Le | F64Ge => {
                let b = float(self.pop());
                let a = float(self.pop());
                let r = match op {
                    F64Eq => a == b,
                    F64Ne => a != b,
                    F64Lt => a < b,
                    F64Gt => a > b,
                    F64Le => a <= b,
                    _ => a >= b,
                };
                self.stack.push(truth(r));
            }
            I32Add | I32Sub | I32Mul | I32And | I32Or | I32Xor | I32Shl | I32ShrU | I32ShrS => {
                let b = self.pop() as i32;
                let a = self.pop() as i32;
                let r = match op {
                    I32Add => a.wrapping_add(b),
                    I32Sub => a.wrapping_sub(b),
                    I32Mul => a.wrapping_mul(b),
                    I32And => a & b,
                    I32Or => a | b,
                    I32Xor => a ^ b,
                    I32Shl => a.wrapping_shl(b as u32),
                    I32ShrU => (a as u32).wrapping_shr(b as u32) as i32,
                    _ => a.wrapping_shr(b as u32),
                };
                self.stack.push(i64::from(r));
            }
            I32DivU | I32RemU => {
                let b = self.pop() as i32 as u32;
                let a = self.pop() as i32 as u32;
                if b == 0 {
                    return self.trap("integer divide by zero");
                }
                let r = if op == I32DivU { a / b } else { a % b };
                self.stack.push(i64::from(r as i32));
            }
            I64Add | I64Sub | I64Mul | I64And | I64Or | I64Xor | I64Shl | I64ShrS | I64ShrU => {
                let b = self.pop();
                let a = self.pop();
                let r = match op {
                    I64Add => a.wrapping_add(b),
                    I64Sub => a.wrapping_sub(b),
                    I64Mul => a.wrapping_mul(b),
                    I64And => a & b,
                    I64Or => a | b,
                    I64Xor => a ^ b,
                    I64Shl => a.wrapping_shl(b as u32),
                    I64ShrS => a.wrapping_shr(b as u32),
                    _ => (a as u64).wrapping_shr(b as u32) as i64,
                };
                self.stack.push(r);
            }
            I64DivS | I64RemS => {
                let b = self.pop();
                let a = self.pop();
                if b == 0 {
                    return self.trap("integer divide by zero");
                }
                if op == I64DivS {
                    if a == i64::MIN && b == -1 {
                        return self.trap("integer overflow");
                    }
                    self.stack.push(a / b);
                } else {
                    self.stack.push(a.wrapping_rem(b));
                }
            }
            I64DivU | I64RemU => {
                let b = self.pop() as u64;
                let a = self.pop() as u64;
                if b == 0 {
                    return self.trap("integer divide by zero");
                }
                self.stack
                    .push(if op == I64DivU { a / b } else { a % b } as i64);
            }
            F64Abs | F64Neg | F64Ceil | F64Floor | F64Trunc | F64Nearest | F64Sqrt => {
                let a = float(self.pop());
                let r = match op {
                    F64Abs => a.abs(),
                    F64Neg => -a,
                    F64Ceil => a.ceil(),
                    F64Floor => a.floor(),
                    F64Trunc => a.trunc(),
                    F64Nearest => a.round_ties_even(),
                    _ => a.sqrt(),
                };
                self.stack.push(bits(r));
            }
            F64Add | F64Sub | F64Mul | F64Div => {
                let b = float(self.pop());
                let a = float(self.pop());
                let r = match op {
                    F64Add => a + b,
                    F64Sub => a - b,
                    F64Mul => a * b,
                    _ => a / b,
                };
                self.stack.push(bits(r));
            }
            I32WrapI64 => {
                let a = self.pop();
                self.stack.push(i64::from(a as i32));
            }
            I64ExtendI32S => {
                let a = self.pop();
                self.stack.push(i64::from(a as i32));
            }
            I64ExtendI32U => {
                let a = self.pop();
                self.stack.push(i64::from(a as i32 as u32));
            }
            I64TruncF64S => {
                let a = float(self.pop());
                if a.is_nan()
                    || a >= 9_223_372_036_854_775_808.0
                    || a < -9_223_372_036_854_775_808.0
                {
                    return self.trap("invalid conversion to integer");
                }
                self.stack.push(a as i64);
            }
            F64ConvertI64S => {
                let a = self.pop();
                self.stack.push(bits(a as f64));
            }
            F64ConvertI64U => {
                let a = self.pop();
                self.stack.push(bits(a as u64 as f64));
            }
            // `Float32` arithmetic is left to the program.
            F32DemoteF64 | F64PromoteF32 => return self.halt(Outcome::Unsupported),
            I64ReinterpretF64 | F64ReinterpretI64 => {}
            I64Extend8S => {
                let a = self.pop();
                self.stack.push(i64::from(a as i8));
            }
            I64Extend16S => {
                let a = self.pop();
                self.stack.push(i64::from(a as i16));
            }
            I64Extend32S => {
                let a = self.pop();
                self.stack.push(i64::from(a as i32));
            }
        }
        Flow::Next
    }
}

/// Replaces every `call` of a function in `values` by its constant.
pub fn replace_calls(body: &mut [Instr], values: &[(FuncId, Instr)]) {
    for i in body.iter_mut() {
        match i {
            Instr::Block(_, b) | Instr::Loop(_, b) => replace_calls(b, values),
            Instr::If(_, t, e) => {
                replace_calls(t, values);
                replace_calls(e, values);
            }
            Instr::Call(f) => {
                if let Some((_, c)) = values.iter().find(|(id, _)| id == f) {
                    *i = c.clone();
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::{Func, Global};

    /// A function of `steps` instructions that returns 7.
    fn module_of(steps: u64) -> (Module, FuncId, GlobalId) {
        let mut m = Module::default();
        let err = m.add_global(Global {
            name: "err".into(),
            ty: ValType::I32,
            mutable: true,
            init: Instr::I32Const(0),
        });
        let mut body = vec![Instr::Nop; steps as usize - 1];
        body.push(Instr::I64Const(7));
        let f = m.add_func(Func {
            name: "f".into(),
            params: vec![],
            results: vec![ValType::I64],
            locals: vec![],
            body,
            export: None,
        });
        (m, f, err)
    }

    /// The limit is on the number of instructions run: exactly the limit is
    /// fine, one more is too long (D167).
    #[test]
    fn the_step_limit_is_exact() {
        let (m, f, err) = module_of(STEP_LIMIT);
        assert_eq!(
            Machine::new(&m, err).run(f),
            Outcome::Value(Instr::I64Const(7))
        );
        let (m, f, err) = module_of(STEP_LIMIT + 1);
        assert_eq!(Machine::new(&m, err).run(f), Outcome::TooLong);
    }
}
