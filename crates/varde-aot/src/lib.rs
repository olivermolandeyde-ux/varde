// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Ahead-of-time compilation for WebAssembly (V7, D41–D42).
//!
//! The first stage turns a validated module into a control-flow graph of
//! basic blocks over virtual registers. WebAssembly's operand stack does not
//! survive: every value lives in a register, and every edge passes the values
//! its target block takes as parameters. The machine backends (x86-64 and
//! ARM64) only have to walk these blocks.
//!
//! Nothing here runs yet; this stage is the shared front end for both
//! backends, and it refuses what the MVP decoder cannot represent instead of
//! guessing.

#![no_std]

extern crate alloc;

pub mod aarch64;
mod cse;
mod dce;
mod opt;
mod rc;
pub use opt::{I64_ADD_OVERFLOWS, I64_MUL_OVERFLOWS, I64_MULH_S, I64_SUB_OVERFLOWS, Target};
pub mod regalloc;
pub mod runtime;
mod shrink;
pub mod x86_64;

pub use regalloc::{Allocation, FrameLayout, Interval, PhysReg, allocate};
pub use x86_64::Code;

use alloc::vec;
use alloc::vec::Vec;

use varde_wasm::instr::{BlockType, LoadOp, MemArg, StoreOp};
use varde_wasm::{Body, ExternType, FuncType, Instr, Module, ValType};

/// A virtual register, numbered per function.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Reg(pub u32);
impl Reg {
    /// The register as an index, for tables in the allocator and backends.
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// An index into `Function::blocks`.
pub type BlockId = u32;

/// Trap codes written to instance word 3 (D45). Zero means no trap; the
/// runtime turns anything else into a `Trap` at the call boundary.
pub const TRAP_BOUNDS: u8 = 1;
pub const TRAP_UNREACHABLE: u8 = 2;
pub const TRAP_DIV_ZERO: u8 = 3;
pub const TRAP_INT_OVERFLOW: u8 = 4;
pub const TRAP_STACK: u8 = 5;
/// `call_indirect` with an index outside the table.
pub const TRAP_INDIRECT: u8 = 6;
/// `call_indirect` where the table entry holds another signature.
pub const TRAP_INDIRECT_TYPE: u8 = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Const {
    I32(i32),
    I64(i64),
    F32(u32),
    F64(u64),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    /// A constant into `dst`.
    Const(Const),
    /// `dst = src[0]`: locals, globals and every edge copy.
    Copy,
    /// A numeric opcode, 0x45–0xC4.
    Num(u8),
    /// A saturating truncation, 0–7.
    TruncSat(u32),
    Load(LoadOp, MemArg),
    Store(StoreOp, MemArg),
    GlobalGet(u32),
    GlobalSet(u32),
    MemorySize,
    MemoryGrow,
    MemoryCopy,
    MemoryFill,
    Select,
    /// A call of a defined function or an imported host function.
    Call(u32),
    CallIndirect {
        ty: u32,
        table: u32,
    },
    Unreachable,
}

impl Op {
    /// True for the operations that call out of the function: a defined or
    /// imported function, an indirect call, and `memory.grow` (a host hook).
    /// Everything not preserved by the callee is lost across them, which is
    /// why a value that is live over one may not stay in a caller-saved
    /// register.
    pub fn is_call(&self) -> bool {
        matches!(self, Op::Call(_) | Op::CallIndirect { .. } | Op::MemoryGrow)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Inst {
    pub op: Op,
    /// The operands in stack order: `src[0]` was pushed first.
    pub src: Vec<Reg>,
    /// The registers the instruction writes (one per result) and their types.
    pub dst: Vec<Reg>,
    pub dst_ty: Vec<ValType>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Terminator {
    /// Continue in `target`, which takes no values.
    Fall(BlockId),
    Br {
        target: BlockId,
        args: Vec<Reg>,
    },
    BrIf {
        cond: Reg,
        target: BlockId,
        args: Vec<Reg>,
        /// Where execution continues when `cond` is zero; it takes no values
        /// and the values are still in their registers.
        other: BlockId,
    },
    BrTable {
        index: Reg,
        targets: Vec<BlockId>,
        default: BlockId,
        args: Vec<Reg>,
    },
    Return(Vec<Reg>),
    Unreachable,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    /// The registers the block takes. An edge copies into them.
    pub params: Vec<Reg>,
    pub param_types: Vec<ValType>,
    pub insts: Vec<Inst>,
    pub term: Terminator,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Function {
    /// The function's index in the module, imports counted first.
    pub index: u32,
    pub ty: FuncType,
    /// Always 0 after lowering: blocks are renumbered in creation order.
    pub entry: BlockId,
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Program {
    pub functions: Vec<Function>,
}

/// Why a module cannot be lowered yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unsupported {
    pub what: &'static str,
}

impl Unsupported {
    pub(crate) fn new(what: &'static str) -> Self {
        Self { what }
    }
}

impl core::fmt::Display for Unsupported {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "cannot lower: {}", self.what)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Func,
    Block,
    Loop,
    If,
}

#[derive(Clone)]
struct Frame {
    kind: Kind,
    /// Where a branch to this label goes (the loop header, or the join).
    branch: BlockId,
    /// The values a branch to this label carries.
    branch_types: Vec<ValType>,
    /// Where the block continues when it ends.
    join: BlockId,
    /// The value stack's height when the block started, so a block whose body
    /// ended in unreachable code does not eat the enclosing values.
    height: usize,
    pub results: Vec<ValType>,
    else_block: Option<BlockId>,
    has_else: bool,
}

struct Build<'a> {
    types: &'a [FuncType],
    func_types: &'a [u32],
    globals: &'a [(ValType, bool)],
    local_types: Vec<ValType>,
    locals: Vec<Reg>,
    /// Where each local's value currently lives (D58).
    local_cur: Vec<Reg>,
    blocks: Vec<Block>,
    current: BlockId,
    stack: Vec<(Reg, ValType)>,
    frames: Vec<Frame>,
    next_reg: u32,
    ty: FuncType,
}

impl<'a> Build<'a> {
    fn fresh(&mut self, _ty: ValType) -> Reg {
        let r = Reg(self.next_reg);
        self.next_reg += 1;
        r
    }

    /// Writes local `i`. The value stays in its own register and the canonical
    /// local register is only written when the block ends, so a read costs
    /// nothing and several writes in one block cost a single copy (D58).
    fn set_local(&mut self, i: usize, v: Reg, t: ValType) {
        let old = self.local_cur[i];
        if old == v {
            return;
        }
        // A read of the old value that is still on the stack must keep seeing
        // it, so it moves to a fresh register before the canonical is rewritten.
        if self.stack.iter().any(|(r, _)| *r == old) {
            let keep = self.value(Op::Copy, vec![old], t);
            for (r, _) in self.stack.iter_mut() {
                if *r == old {
                    *r = keep;
                }
            }
        }
        self.local_cur[i] = v;
    }

    /// Writes the current values back into the canonical local registers, which
    /// is what the next block reads.
    fn flush_locals(&mut self) {
        let mut pending: Vec<(usize, Reg)> = Vec::new();
        for i in 0..self.locals.len() {
            let cur = self.local_cur[i];
            if cur != self.locals[i] {
                pending.push((i, cur));
            }
        }
        if pending.is_empty() {
            return;
        }
        // A current value may be another local's canonical register (`local.get
        // 1; local.set 0`). Writing the canonicals would then overwrite a value
        // that is still needed, so those move to a fresh register first.
        for item in &mut pending {
            let (i, cur) = *item;
            if self.locals.contains(&cur) {
                let t = self.local_types[i];
                *item = (i, self.value(Op::Copy, vec![cur], t));
            }
        }
        for (i, cur) in pending {
            let t = self.local_types[i];
            self.inst(Op::Copy, vec![cur], vec![self.locals[i]], vec![t]);
            self.local_cur[i] = self.locals[i];
        }
    }

    fn new_block(&mut self, types: &[ValType]) -> BlockId {
        let mut params = Vec::new();
        for t in types {
            params.push(self.fresh(*t));
        }
        self.blocks.push(Block {
            params,
            param_types: types.to_vec(),
            insts: Vec::new(),
            term: Terminator::Fall(u32::MAX),
        });
        (self.blocks.len() - 1) as BlockId
    }

    fn inst(&mut self, op: Op, src: Vec<Reg>, dst: Vec<Reg>, dst_ty: Vec<ValType>) {
        self.blocks[self.current as usize].insts.push(Inst {
            op,
            src,
            dst,
            dst_ty,
        });
    }

    /// Emits an instruction with one fresh destination and returns it.
    fn value(&mut self, op: Op, src: Vec<Reg>, dst_ty: ValType) -> Reg {
        let dst = self.fresh(dst_ty);
        self.inst(op, src, vec![dst], vec![dst_ty]);
        dst
    }

    fn pop(&mut self, ty: Option<ValType>) -> (Reg, ValType) {
        match self.stack.pop() {
            Some(v) => v,
            // Unreachable code may read a stack the validator left open. The
            // block is dropped later, so a fresh register is harmless.
            None => {
                let t = ty.unwrap_or(ValType::I32);
                (self.fresh(t), t)
            }
        }
    }

    fn pop_n(&mut self, types: &[ValType]) -> Vec<Reg> {
        let mut regs = Vec::new();
        for t in types.iter().rev() {
            regs.push(self.pop(Some(*t)).0);
        }
        regs.reverse();
        regs
    }

    /// The top `n` values, in stack order, without popping them. Unreachable
    /// code may not have all of them; the missing ones are fresh and the
    /// block they feed is dropped.
    fn peek_n(&mut self, n: usize) -> Vec<Reg> {
        let mut regs = Vec::new();
        let have = n.min(self.stack.len());
        let start = self.stack.len() - have;
        for (r, _) in &self.stack[start..] {
            regs.push(*r);
        }
        for _ in have..n {
            regs.push(self.fresh(ValType::I32));
        }
        regs
    }

    fn terminate(&mut self, term: Terminator) {
        self.flush_locals();
        self.blocks[self.current as usize].term = term;
        self.current = self.new_block(&[]);
    }

    fn frame(&self, depth: u32) -> Result<Frame, Unsupported> {
        let i = self
            .frames
            .len()
            .checked_sub(depth as usize + 1)
            .ok_or(Unsupported::new("a label deeper than the blocks"))?;
        Ok(self.frames[i].clone())
    }

    fn func_type(&self, index: u32) -> Result<FuncType, Unsupported> {
        let t = *self
            .func_types
            .get(index as usize)
            .ok_or(Unsupported::new("a call of an unknown function"))?;
        self.types
            .get(t as usize)
            .cloned()
            .ok_or(Unsupported::new("an unknown function type"))
    }

    /// The values a block that falls through hands to its join.
    ///
    /// A body that ended in unreachable code (a `br`, `br_table`, `return` or
    /// `unreachable`) never falls through, but the stack still holds the
    /// enclosing expression's values. Popping results from it would take one of
    /// those and leave the code after the block reading the wrong value, so the
    /// stack is put back where the block started and the results are fresh.
    fn block_args(&mut self, f: &Frame) -> Vec<Reg> {
        let n = f.results.len();
        if self.stack.len() >= f.height + n {
            return self.pop_n(&f.results);
        }
        self.stack.truncate(f.height);
        (0..n).map(|i| self.fresh(f.results[i])).collect()
    }

    /// Where a block ends: a branch to its join, carrying the results.
    fn close_block(&mut self, join: BlockId, args: Vec<Reg>) {
        self.flush_locals();
        self.blocks[self.current as usize].term = Terminator::Br { target: join, args };
        self.current = join;
        let (params, types) = {
            let b = &self.blocks[join as usize];
            (b.params.clone(), b.param_types.clone())
        };
        for (r, t) in params.into_iter().zip(types) {
            self.stack.push((r, t));
        }
    }

    fn run(&mut self, instrs: &[Instr]) -> Result<(), Unsupported> {
        for instr in instrs {
            match instr {
                Instr::Unreachable => {
                    self.inst(Op::Unreachable, vec![], vec![], vec![]);
                    self.terminate(Terminator::Unreachable);
                }
                Instr::Nop => {}
                Instr::Block(bt) => {
                    let results = results_of(*bt);
                    let join = self.new_block(&results);
                    self.frames.push(Frame {
                        kind: Kind::Block,
                        branch: join,
                        height: self.stack.len(),
                        branch_types: results.clone(),
                        join,
                        results,
                        else_block: None,
                        has_else: false,
                    });
                }
                Instr::Loop(bt) => {
                    let results = results_of(*bt);
                    let header = self.new_block(&[]);
                    let join = self.new_block(&results);
                    self.terminate(Terminator::Fall(header));
                    self.current = header;
                    self.frames.push(Frame {
                        kind: Kind::Loop,
                        branch: header,
                        height: self.stack.len(),
                        branch_types: Vec::new(),
                        join,
                        results,
                        else_block: None,
                        has_else: false,
                    });
                }
                Instr::If(bt) => {
                    let results = results_of(*bt);
                    let cond = self.pop(Some(ValType::I32)).0;
                    let then_b = self.new_block(&[]);
                    let else_b = self.new_block(&[]);
                    let join = self.new_block(&results);
                    self.terminate(Terminator::BrIf {
                        cond,
                        target: then_b,
                        args: Vec::new(),
                        other: else_b,
                    });
                    self.current = then_b;
                    self.frames.push(Frame {
                        kind: Kind::If,
                        branch: join,
                        height: self.stack.len(),
                        branch_types: results.clone(),
                        join,
                        results,
                        else_block: Some(else_b),
                        has_else: false,
                    });
                }
                Instr::Else => {
                    let f = self
                        .frames
                        .last()
                        .cloned()
                        .ok_or(Unsupported::new("an else without a block"))?;
                    if f.kind != Kind::If {
                        return Err(Unsupported::new("an else outside an if"));
                    }
                    let args = self.block_args(&f);
                    self.flush_locals();
                    self.blocks[self.current as usize].term = Terminator::Br {
                        target: f.join,
                        args,
                    };
                    self.current = f
                        .else_block
                        .ok_or(Unsupported::new("an if without an else block"))?;
                    if let Some(last) = self.frames.last_mut() {
                        last.has_else = true;
                    }
                }
                Instr::End => {
                    let f = self
                        .frames
                        .pop()
                        .ok_or(Unsupported::new("an end without a block"))?;
                    let args = self.block_args(&f);
                    if f.kind == Kind::Func {
                        self.terminate(Terminator::Return(args));
                        continue;
                    }
                    self.close_block(f.join, args);
                    if f.kind == Kind::If && !f.has_else {
                        let else_b = f
                            .else_block
                            .ok_or(Unsupported::new("an if without an else block"))?;
                        let params = self.blocks[f.join as usize].params.len();
                        if params != 0 {
                            return Err(Unsupported::new("an if with results and no else"));
                        }
                        self.blocks[else_b as usize].term = Terminator::Br {
                            target: f.join,
                            args: Vec::new(),
                        };
                    }
                }
                Instr::Br(depth) => {
                    let f = self.frame(*depth)?;
                    let args = self.pop_n(&f.branch_types);
                    self.terminate(Terminator::Br {
                        target: f.branch,
                        args,
                    });
                }
                Instr::BrIf(depth) => {
                    let f = self.frame(*depth)?;
                    let cond = self.pop(Some(ValType::I32)).0;
                    let args = self.peek_n(f.branch_types.len());
                    let other = self.new_block(&[]);
                    self.terminate(Terminator::BrIf {
                        cond,
                        target: f.branch,
                        args,
                        other,
                    });
                    self.current = other;
                }
                Instr::BrTable { labels, default } => {
                    let index = self.pop(Some(ValType::I32)).0;
                    let f = self.frame(*default)?;
                    let args = self.pop_n(&f.branch_types);
                    let mut targets = Vec::new();
                    for label in labels {
                        targets.push(self.frame(*label)?.branch);
                    }
                    let def = f.branch;
                    self.terminate(Terminator::BrTable {
                        index,
                        targets,
                        default: def,
                        args,
                    });
                }
                Instr::Return => {
                    let results = self.ty.results.clone();
                    let args = self.pop_n(&results);
                    self.terminate(Terminator::Return(args));
                }
                Instr::Call(index) => {
                    let ty = self.func_type(*index)?;
                    let args = self.pop_n(&ty.params);
                    let results = ty.results.clone();
                    let mut dsts = Vec::new();
                    for t in &results {
                        dsts.push(self.fresh(*t));
                    }
                    self.inst(Op::Call(*index), args, dsts.clone(), results.clone());
                    for (reg, t) in dsts.into_iter().zip(results) {
                        self.stack.push((reg, t));
                    }
                }
                Instr::CallIndirect { ty, table } => {
                    let fty = self
                        .types
                        .get(*ty as usize)
                        .cloned()
                        .ok_or(Unsupported::new("a call_indirect with an unknown type"))?;
                    // The index is on top of the stack, above the arguments.
                    let index = self.pop(Some(ValType::I32)).0;
                    let mut args = self.pop_n(&fty.params);
                    args.push(index);
                    let results = fty.results.clone();
                    let mut dsts = Vec::new();
                    for t in &results {
                        dsts.push(self.fresh(*t));
                    }
                    self.inst(
                        Op::CallIndirect {
                            ty: *ty,
                            table: *table,
                        },
                        args,
                        dsts.clone(),
                        results.clone(),
                    );
                    for (reg, t) in dsts.into_iter().zip(results) {
                        self.stack.push((reg, t));
                    }
                }
                Instr::Drop => {
                    self.pop(None);
                }
                Instr::Select => {
                    let cond = self.pop(Some(ValType::I32)).0;
                    let b = self.pop(None).0;
                    let (a, t) = self.pop(None);
                    let dst = self.value(Op::Select, vec![a, b, cond], t);
                    self.stack.push((dst, t));
                }
                Instr::LocalGet(i) => {
                    let t = *self
                        .local_types
                        .get(*i as usize)
                        .ok_or(Unsupported::new("a local that does not exist"))?;
                    let v = self.local_cur[*i as usize];
                    self.stack.push((v, t));
                }
                Instr::LocalSet(i) => {
                    let t = *self
                        .local_types
                        .get(*i as usize)
                        .ok_or(Unsupported::new("a local that does not exist"))?;
                    let v = self.pop(Some(t)).0;
                    self.set_local(*i as usize, v, t);
                }
                Instr::LocalTee(i) => {
                    let t = *self
                        .local_types
                        .get(*i as usize)
                        .ok_or(Unsupported::new("a local that does not exist"))?;
                    let v = self.pop(Some(t)).0;
                    self.set_local(*i as usize, v, t);
                    self.stack.push((v, t));
                }
                Instr::GlobalGet(i) => {
                    let (t, _) = *self
                        .globals
                        .get(*i as usize)
                        .ok_or(Unsupported::new("a global that does not exist"))?;
                    let dst = self.value(Op::GlobalGet(*i), vec![], t);
                    self.stack.push((dst, t));
                }
                Instr::GlobalSet(i) => {
                    let (t, _) = *self
                        .globals
                        .get(*i as usize)
                        .ok_or(Unsupported::new("a global that does not exist"))?;
                    let v = self.pop(Some(t)).0;
                    self.inst(Op::GlobalSet(*i), vec![v], vec![], vec![]);
                }
                Instr::Load(op, mem) => {
                    let addr = self.pop(Some(ValType::I32)).0;
                    let t = load_type(*op);
                    let dst = self.value(Op::Load(*op, *mem), vec![addr], t);
                    self.stack.push((dst, t));
                }
                Instr::Store(op, mem) => {
                    let t = store_type(*op);
                    let v = self.pop(Some(t)).0;
                    let addr = self.pop(Some(ValType::I32)).0;
                    self.inst(Op::Store(*op, *mem), vec![addr, v], vec![], vec![]);
                }
                Instr::MemorySize => {
                    let dst = self.value(Op::MemorySize, vec![], ValType::I32);
                    self.stack.push((dst, ValType::I32));
                }
                Instr::MemoryGrow => {
                    let delta = self.pop(Some(ValType::I32)).0;
                    let dst = self.value(Op::MemoryGrow, vec![delta], ValType::I32);
                    self.stack.push((dst, ValType::I32));
                }
                Instr::MemoryCopy => {
                    let len = self.pop(Some(ValType::I32)).0;
                    let from = self.pop(Some(ValType::I32)).0;
                    let to = self.pop(Some(ValType::I32)).0;
                    self.inst(Op::MemoryCopy, vec![to, from, len], vec![], vec![]);
                }
                Instr::MemoryFill => {
                    let len = self.pop(Some(ValType::I32)).0;
                    let byte = self.pop(Some(ValType::I32)).0;
                    let to = self.pop(Some(ValType::I32)).0;
                    self.inst(Op::MemoryFill, vec![to, byte, len], vec![], vec![]);
                }
                Instr::I32Const(v) => {
                    let dst = self.value(Op::Const(Const::I32(*v)), vec![], ValType::I32);
                    self.stack.push((dst, ValType::I32));
                }
                Instr::I64Const(v) => {
                    let dst = self.value(Op::Const(Const::I64(*v)), vec![], ValType::I64);
                    self.stack.push((dst, ValType::I64));
                }
                Instr::F32Const(bits) => {
                    let dst = self.value(Op::Const(Const::F32(*bits)), vec![], ValType::F32);
                    self.stack.push((dst, ValType::F32));
                }
                Instr::F64Const(bits) => {
                    let dst = self.value(Op::Const(Const::F64(*bits)), vec![], ValType::F64);
                    self.stack.push((dst, ValType::F64));
                }
                Instr::Num(op) => {
                    let raw = op.raw();
                    let arity = num_arity(raw);
                    let t = num_result(raw);
                    let mut operands = Vec::new();
                    for _ in 0..arity {
                        operands.push(self.pop(None).0);
                    }
                    operands.reverse();
                    let dst = self.value(Op::Num(raw), operands, t);
                    self.stack.push((dst, t));
                }
                Instr::TruncSat(n) => {
                    let t = if *n < 4 { ValType::I32 } else { ValType::I64 };
                    let v = self.pop(None).0;
                    let dst = self.value(Op::TruncSat(*n), vec![v], t);
                    self.stack.push((dst, t));
                }
            }
        }
        Ok(())
    }
}

fn results_of(bt: BlockType) -> Vec<ValType> {
    match bt {
        BlockType::Empty => Vec::new(),
        BlockType::Value(t) => vec![t],
    }
}

fn global_types(module: &Module<'_>) -> Vec<(ValType, bool)> {
    let mut out = Vec::new();
    for imp in &module.imports {
        if let ExternType::Global(g) = imp.ty {
            out.push((g.ty, g.mutable));
        }
    }
    for g in &module.globals {
        out.push((g.ty.ty, g.ty.mutable));
    }
    out
}

fn load_type(op: LoadOp) -> ValType {
    match op {
        LoadOp::I32 | LoadOp::I32S8 | LoadOp::I32U8 | LoadOp::I32S16 | LoadOp::I32U16 => {
            ValType::I32
        }
        LoadOp::I64
        | LoadOp::I64S8
        | LoadOp::I64U8
        | LoadOp::I64S16
        | LoadOp::I64U16
        | LoadOp::I64S32
        | LoadOp::I64U32 => ValType::I64,
        LoadOp::F32 => ValType::F32,
        LoadOp::F64 => ValType::F64,
    }
}

fn store_type(op: StoreOp) -> ValType {
    match op {
        StoreOp::I32 | StoreOp::I32_8 | StoreOp::I32_16 => ValType::I32,
        StoreOp::I64 | StoreOp::I64_8 | StoreOp::I64_16 | StoreOp::I64_32 => ValType::I64,
        StoreOp::F32 => ValType::F32,
        StoreOp::F64 => ValType::F64,
    }
}

/// How many values a numeric opcode pops.
fn num_arity(op: u8) -> usize {
    match op {
        0x45 | 0x50 => 1,
        0x46..=0x4f | 0x51..=0x5a | 0x5b..=0x66 => 2,
        0x67..=0x69 => 1,
        0x6a..=0x78 => 2,
        0x79..=0x7b => 1,
        0x7c..=0x8a => 2,
        0x8b..=0x91 => 1,
        0x92..=0x98 => 2,
        0x99..=0x9f => 1,
        0xa0..=0xa6 => 2,
        _ => 1,
    }
}

/// The type a numeric opcode leaves on the stack.
fn num_result(op: u8) -> ValType {
    match op {
        0x45..=0x78 => ValType::I32,
        0x79..=0x8a => ValType::I64,
        0x8b..=0x98 => ValType::F32,
        0x99..=0xa6 => ValType::F64,
        0xa7..=0xab => ValType::I32,
        0xac..=0xb1 => ValType::I64,
        0xb2..=0xb6 => ValType::F32,
        0xb7..=0xbb => ValType::F64,
        0xbc => ValType::I32,
        0xbd => ValType::I64,
        0xbe => ValType::F32,
        0xbf => ValType::F64,
        0xc0..=0xc1 => ValType::I32,
        _ => ValType::I64,
    }
}

fn targets(term: &Terminator) -> Vec<BlockId> {
    match term {
        Terminator::Fall(t) => vec![*t],
        Terminator::Br { target, .. } => vec![*target],
        Terminator::BrIf { target, other, .. } => vec![*target, *other],
        Terminator::BrTable {
            targets, default, ..
        } => {
            let mut out = targets.clone();
            out.push(*default);
            out
        }
        Terminator::Return(_) | Terminator::Unreachable => Vec::new(),
    }
}

fn remap(term: Terminator, map: &[BlockId]) -> Terminator {
    let m = |id: BlockId| map[id as usize];
    match term {
        Terminator::Fall(t) => Terminator::Fall(m(t)),
        Terminator::Br { target, args } => Terminator::Br {
            target: m(target),
            args,
        },
        Terminator::BrIf {
            cond,
            target,
            args,
            other,
        } => Terminator::BrIf {
            cond,
            target: m(target),
            args,
            other: m(other),
        },
        Terminator::BrTable {
            index,
            targets,
            default,
            args,
        } => Terminator::BrTable {
            index,
            targets: targets.into_iter().map(m).collect(),
            default: m(default),
            args,
        },
        other => other,
    }
}

/// Drops blocks no edge reaches and renumbers the rest.
fn prune(blocks: Vec<Block>) -> Result<Vec<Block>, Unsupported> {
    let n = blocks.len();
    let mut seen = vec![false; n];
    let mut order = Vec::new();
    let mut stack = vec![0u32];
    seen[0] = true;
    while let Some(id) = stack.pop() {
        order.push(id);
        for target in targets(&blocks[id as usize].term) {
            let i = target as usize;
            if i >= n {
                return Err(Unsupported::new("a branch target outside the function"));
            }
            if !seen[i] {
                seen[i] = true;
                stack.push(target);
            }
        }
    }
    order.sort_unstable();
    let mut map = vec![u32::MAX; n];
    for (new, old) in order.iter().enumerate() {
        map[*old as usize] = new as u32;
    }
    let mut blocks: Vec<Option<Block>> = blocks.into_iter().map(Some).collect();
    let mut out = Vec::new();
    for old in order {
        let b = blocks[old as usize]
            .take()
            .ok_or(Unsupported::new("a block reached twice"))?;
        if matches!(b.term, Terminator::Fall(u32::MAX)) {
            return Err(Unsupported::new("a block without a terminator"));
        }
        out.push(Block {
            params: b.params,
            param_types: b.param_types,
            insts: b.insts,
            term: remap(b.term, &map),
        });
    }
    Ok(out)
}

fn lower_function(
    module: &Module<'_>,
    func_types: &[u32],
    globals: &[(ValType, bool)],
    index: u32,
    code: &Body,
) -> Result<Function, Unsupported> {
    let type_index = *func_types
        .get(index as usize)
        .ok_or(Unsupported::new("a function without a type"))?;
    let ty = module
        .types
        .get(type_index as usize)
        .cloned()
        .ok_or(Unsupported::new("an unknown type index"))?;
    let mut b = Build {
        types: &module.types,
        func_types,
        globals,
        local_types: Vec::new(),
        locals: Vec::new(),
        local_cur: Vec::new(),
        blocks: Vec::new(),
        current: 0,
        stack: Vec::new(),
        frames: Vec::new(),
        next_reg: 0,
        ty: ty.clone(),
    };
    let entry = b.new_block(&ty.params);
    b.current = entry;
    let mut locals = b.blocks[entry as usize].params.clone();
    let mut local_types = ty.params.clone();
    for t in &code.locals {
        let r = b.fresh(*t);
        let c = match t {
            ValType::I32 => Const::I32(0),
            ValType::I64 => Const::I64(0),
            ValType::F32 => Const::F32(0),
            ValType::F64 => Const::F64(0),
        };
        b.blocks[entry as usize].insts.push(Inst {
            op: Op::Const(c),
            src: Vec::new(),
            dst: vec![r],
            dst_ty: vec![*t],
        });
        locals.push(r);
        local_types.push(*t);
    }
    b.locals = locals;
    b.local_types = local_types;
    b.local_cur = b.locals.clone();
    b.frames.push(Frame {
        kind: Kind::Func,
        branch: entry,
        height: b.stack.len(),
        branch_types: ty.results.clone(),
        join: entry,
        results: ty.results.clone(),
        else_block: None,
        has_else: false,
    });
    b.run(&code.instrs)?;
    if !b.frames.is_empty() {
        return Err(Unsupported::new("a function that does not end"));
    }
    let mut blocks = prune(b.blocks)?;
    dce::eliminate(&mut blocks);
    Ok(Function {
        index,
        ty,
        entry: 0,
        blocks,
    })
}

/// Lowers every defined function of a validated module and optimises the
/// result (`opt.rs`).
pub fn lower(module: &Module<'_>) -> Result<Program, Unsupported> {
    lower_for(module, opt::Target::Portable)
}

/// `lower`, optimised for x86-64: also uses the operations only that backend
/// has (the overflow tests of checked arithmetic).
pub fn lower_x86_64(module: &Module<'_>) -> Result<Program, Unsupported> {
    lower_for(module, opt::Target::X86_64)
}

/// `lower_x86_64` for a module that keeps its memory typed, as the modules of
/// the Varde compiler do (see `opt::Target::X86_64Typed`).
pub fn lower_x86_64_typed(module: &Module<'_>) -> Result<Program, Unsupported> {
    lower_for(module, opt::Target::X86_64Typed)
}

fn lower_for(module: &Module<'_>, target: opt::Target) -> Result<Program, Unsupported> {
    let mut program = lower_unoptimized(module)?;
    opt::optimize(&mut program, target);
    Ok(program)
}

/// Lowering and dead-store elimination only: the front end as the V7 tests
/// look at it, and the baseline the optimiser's own tests compare with.
pub fn lower_unoptimized(module: &Module<'_>) -> Result<Program, Unsupported> {
    let mut func_types = Vec::new();
    for imp in &module.imports {
        match imp.ty {
            ExternType::Func(t) => func_types.push(t),
            _ => return Err(Unsupported::new("an import that is not a function")),
        }
    }
    func_types.extend_from_slice(&module.funcs);
    let globals = global_types(module);
    let mut functions = Vec::new();
    for (i, code) in module.codes.iter().enumerate() {
        let index = (module.imports.len() + i) as u32;
        functions.push(lower_function(module, &func_types, &globals, index, code)?);
    }
    Ok(Program { functions })
}
