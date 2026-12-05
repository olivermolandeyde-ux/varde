// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Validation (D38): a module that does not validate is never run.
//!
//! Function bodies are checked with the specification's algorithm: an
//! operand stack of types and control frames that remember where the frame
//! starts, what it produces, and whether it is unreachable. A frame that is
//! unreachable accepts anything, which is how `unreachable` and `br` make
//! the rest of a block valid whatever it is.

use alloc::vec;
use alloc::vec::Vec;

use crate::ValType::{self, F32, F64, I32, I64};
use crate::decode::{ExternType, FuncType, Module};
use crate::instr::{BlockType, Instr, LoadOp, StoreOp};

/// Where a module went wrong: a function and an instruction index, or
/// neither for the module itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct At {
    pub func: Option<u32>,
    pub instr: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invalid {
    pub at: At,
    pub kind: InvalidKind,
}

impl Invalid {
    fn module(kind: InvalidKind) -> Self {
        Self {
            at: At::default(),
            kind,
        }
    }

    fn body(func: u32, instr: usize, kind: InvalidKind) -> Self {
        Self {
            at: At {
                func: Some(func),
                instr: Some(instr),
            },
            kind,
        }
    }
}

impl core::fmt::Display for Invalid {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match (&self.at.func, &self.at.instr) {
            (Some(func), Some(instr)) => write!(f, "function {func}, instruction {instr}: ")?,
            (Some(func), None) => write!(f, "function {func}: ")?,
            _ => {}
        }
        write!(f, "{}", self.kind)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InvalidKind {
    StackUnderflow,
    StackHeight {
        expected: usize,
        found: usize,
    },
    TypeMismatch {
        expected: ValType,
        found: ValType,
    },
    UnknownType(u32),
    UnknownFunc(u32),
    UnknownLocal(u32),
    UnknownGlobal(u32),
    UnknownLabel(u32),
    ImmutableGlobal(u32),
    UnknownExport {
        kind: &'static str,
        index: u32,
    },
    BadStartFunction,
    BadConstExpr,
    DataOffsetNotI32,
    NoMemory,
    NoTable,
    ElseWithoutIf,
    IfWithoutElse,
    BadBrTable,
    /// A memory access asking for a larger alignment than its type allows.
    AlignmentTooLarge {
        align: u32,
        natural: u32,
    },
    /// Memory limits that cannot exist: over 65536 pages, or min above max.
    BadMemoryLimits {
        min: u32,
        max: Option<u32>,
    },
    TooManyFrames,
}

impl core::fmt::Display for InvalidKind {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        fn t(v: ValType) -> &'static str {
            match v {
                I32 => "i32",
                I64 => "i64",
                F32 => "f32",
                F64 => "f64",
            }
        }
        match self {
            InvalidKind::StackUnderflow => write!(f, "the stack is empty"),
            InvalidKind::StackHeight { expected, found } => {
                write!(f, "expected {expected} values on the stack, found {found}")
            }
            InvalidKind::TypeMismatch { expected, found } => {
                write!(f, "expected {}, found {}", t(*expected), t(*found))
            }
            InvalidKind::UnknownType(i) => write!(f, "unknown type {i}"),
            InvalidKind::UnknownFunc(i) => write!(f, "unknown function {i}"),
            InvalidKind::UnknownLocal(i) => write!(f, "unknown local {i}"),
            InvalidKind::UnknownGlobal(i) => write!(f, "unknown global {i}"),
            InvalidKind::UnknownLabel(i) => write!(f, "unknown label {i}"),
            InvalidKind::ImmutableGlobal(i) => write!(f, "global {i} is not mutable"),
            InvalidKind::UnknownExport { kind, index } => {
                write!(f, "export of {kind} {index}, which does not exist")
            }
            InvalidKind::BadStartFunction => {
                write!(f, "the start function must take and give nothing")
            }
            InvalidKind::BadConstExpr => write!(f, "not a constant expression"),
            InvalidKind::DataOffsetNotI32 => write!(f, "a segment offset must be i32"),
            InvalidKind::NoMemory => write!(f, "the module has no memory"),
            InvalidKind::NoTable => write!(f, "the module has no table"),
            InvalidKind::ElseWithoutIf => write!(f, "'else' without 'if'"),
            InvalidKind::IfWithoutElse => write!(f, "'if' produces a value but has no 'else'"),
            InvalidKind::BadBrTable => write!(f, "'br_table' labels produce different types"),
            InvalidKind::AlignmentTooLarge { align, natural } => write!(
                f,
                "alignment 2^{align} is larger than the natural 2^{natural}"
            ),
            InvalidKind::BadMemoryLimits { min, max } => match max {
                Some(max) => write!(
                    f,
                    "memory limits {min}..{max} are not valid: the minimum may not be above the maximum, and both are at most 65536 pages"
                ),
                None => write!(f, "memory minimum {min} is above the 65536-page limit"),
            },
            InvalidKind::TooManyFrames => write!(f, "too many nested blocks"),
        }
    }
}

/// Checks the whole module. Function indices include the imported ones,
/// as the specification counts them.
pub fn validate(m: &Module<'_>) -> Result<(), Invalid> {
    // Function indices: imports first, then the defined ones.
    let mut func_types: Vec<u32> = Vec::new();
    let mut tables = 0usize;
    let mut memories = 0usize;
    let mut globals: Vec<(ValType, bool)> = Vec::new();
    for imp in &m.imports {
        match &imp.ty {
            ExternType::Func(t) => {
                if *t as usize >= m.types.len() {
                    return Err(Invalid::module(InvalidKind::UnknownType(*t)));
                }
                func_types.push(*t);
            }
            ExternType::Table(_) => tables += 1,
            ExternType::Memory(_) => memories += 1,
            ExternType::Global(g) => globals.push((g.ty, g.mutable)),
        }
    }
    let imported_globals = globals.len();
    for t in &m.funcs {
        if *t as usize >= m.types.len() {
            return Err(Invalid::module(InvalidKind::UnknownType(*t)));
        }
        func_types.push(*t);
    }
    tables += m.tables.len();
    memories += m.memories.len();
    for mem in &m.memories {
        let too_large = |pages: u32| pages > 65_536;
        if too_large(mem.min) || mem.max.is_some_and(|max| max < mem.min || too_large(max)) {
            return Err(Invalid::module(InvalidKind::BadMemoryLimits {
                min: mem.min,
                max: mem.max,
            }));
        }
    }
    for g in &m.globals {
        globals.push((g.ty.ty, g.ty.mutable));
    }

    // Exports name something that exists.
    for e in &m.exports {
        let (kind, count) = match e.kind {
            crate::ExternKind::Func => ("function", func_types.len()),
            crate::ExternKind::Table => ("table", tables),
            crate::ExternKind::Memory => ("memory", memories),
            crate::ExternKind::Global => ("global", globals.len()),
        };
        if e.index as usize >= count {
            return Err(Invalid::module(InvalidKind::UnknownExport {
                kind,
                index: e.index,
            }));
        }
    }
    if let Some(start) = m.start {
        let ty = func_types
            .get(start as usize)
            .ok_or(Invalid::module(InvalidKind::UnknownFunc(start)))?;
        let f = &m.types[*ty as usize];
        if !f.params.is_empty() || !f.results.is_empty() {
            return Err(Invalid::module(InvalidKind::BadStartFunction));
        }
    }

    // Globals and segment offsets are constant expressions.
    for (i, g) in m.globals.iter().enumerate() {
        const_check(&g.init, g.ty.ty, &globals[..imported_globals], i).map_err(Invalid::module)?;
    }
    if !m.elems.is_empty() && tables == 0 {
        return Err(Invalid::module(InvalidKind::NoTable));
    }
    if !m.data.is_empty() && memories == 0 {
        return Err(Invalid::module(InvalidKind::NoMemory));
    }
    for e in &m.elems {
        const_check(&e.offset, I32, &globals[..imported_globals], usize::MAX)
            .map_err(|_| Invalid::module(InvalidKind::DataOffsetNotI32))?;
        for f in &e.funcs {
            if *f as usize >= func_types.len() {
                return Err(Invalid::module(InvalidKind::UnknownFunc(*f)));
            }
        }
    }
    for d in &m.data {
        const_check(&d.offset, I32, &globals[..imported_globals], usize::MAX)
            .map_err(|_| Invalid::module(InvalidKind::DataOffsetNotI32))?;
    }

    let ctx = Ctx {
        types: &m.types,
        func_types: &func_types,
        globals: &globals,
        has_table: tables > 0,
        has_memory: memories > 0,
    };
    for (i, body) in m.codes.iter().enumerate() {
        let func = (m.imports.len() + i) as u32;
        let ty = &m.types[*func_types
            .get(func as usize)
            .ok_or(Invalid::module(InvalidKind::UnknownFunc(func)))?
            as usize];
        check_body(&ctx, func, ty, body)?;
    }
    Ok(())
}

/// A constant expression: a constant, or an imported immutable global,
/// then `end`.
fn const_check(
    expr: &[Instr],
    expected: ValType,
    imported: &[(ValType, bool)],
    _for_global: usize,
) -> Result<(), InvalidKind> {
    let mut stack: Vec<ValType> = Vec::new();
    let mut done = false;
    for ins in expr {
        if done {
            return Err(InvalidKind::BadConstExpr);
        }
        match ins {
            Instr::I32Const(_) => stack.push(I32),
            Instr::I64Const(_) => stack.push(I64),
            Instr::F32Const(_) => stack.push(F32),
            Instr::F64Const(_) => stack.push(F64),
            Instr::GlobalGet(i) => match imported.get(*i as usize) {
                Some((ty, false)) => stack.push(*ty),
                Some(_) => return Err(InvalidKind::ImmutableGlobal(*i)),
                None => return Err(InvalidKind::UnknownGlobal(*i)),
            },
            Instr::End => done = true,
            _ => return Err(InvalidKind::BadConstExpr),
        }
    }
    if !done || stack != [expected] {
        return Err(InvalidKind::BadConstExpr);
    }
    Ok(())
}

struct Ctx<'a> {
    types: &'a [FuncType],
    func_types: &'a [u32],
    globals: &'a [(ValType, bool)],
    has_table: bool,
    has_memory: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Func,
    Block,
    Loop,
    If,
}

struct Frame {
    kind: Kind,
    results: Vec<ValType>,
    height: usize,
    unreachable: bool,
    has_else: bool,
}

fn block_results(bt: BlockType) -> Vec<ValType> {
    match bt {
        BlockType::Empty => Vec::new(),
        BlockType::Value(v) => vec![v],
    }
}

fn check_body(ctx: &Ctx<'_>, func: u32, ty: &FuncType, body: &crate::Body) -> Result<(), Invalid> {
    let mut locals: Vec<ValType> = ty.params.clone();
    locals.extend_from_slice(&body.locals);
    let mut v = Body {
        ctx,
        locals: &locals,
        func_results: &ty.results,
        stack: Vec::new(),
        ctrls: vec![Frame {
            kind: Kind::Func,
            results: ty.results.clone(),
            height: 0,
            unreachable: false,
            has_else: false,
        }],
    };
    for (i, ins) in body.instrs.iter().enumerate() {
        v.step(ins).map_err(|k| Invalid::body(func, i, k))?;
    }
    if !v.ctrls.is_empty() {
        return Err(Invalid::body(
            func,
            body.instrs.len(),
            InvalidKind::StackUnderflow,
        ));
    }
    Ok(())
}

struct Body<'a> {
    ctx: &'a Ctx<'a>,
    locals: &'a [ValType],
    func_results: &'a [ValType],
    stack: Vec<ValType>,
    ctrls: Vec<Frame>,
}

impl Body<'_> {
    fn frame(&self) -> &Frame {
        self.ctrls.last().expect("a control frame")
    }

    fn push(&mut self, t: ValType) {
        self.stack.push(t);
    }

    fn reachable(&mut self) {
        if let Some(f) = self.ctrls.last_mut() {
            f.unreachable = true;
            f.height = self.stack.len();
            self.stack.truncate(f.height);
        }
    }

    fn pop_any(&mut self) -> Result<ValType, InvalidKind> {
        let f = self.ctrls.last().ok_or(InvalidKind::StackUnderflow)?;
        if self.stack.len() == f.height {
            if f.unreachable {
                return Ok(I32);
            }
            return Err(InvalidKind::StackUnderflow);
        }
        Ok(self.stack.pop().expect("checked above"))
    }

    fn pop(&mut self, expect: ValType) -> Result<(), InvalidKind> {
        let f = self.ctrls.last().ok_or(InvalidKind::StackUnderflow)?;
        // Unreachable code is polymorphic: it has whatever the next
        // instruction needs, whatever type that is.
        if self.stack.len() == f.height {
            if f.unreachable {
                return Ok(());
            }
            return Err(InvalidKind::StackUnderflow);
        }
        let found = self.stack.pop().expect("checked above");
        if found != expect {
            return Err(InvalidKind::TypeMismatch {
                expected: expect,
                found,
            });
        }
        Ok(())
    }

    fn pop_all(&mut self, types: &[ValType]) -> Result<(), InvalidKind> {
        for t in types.iter().rev() {
            self.pop(*t)?;
        }
        Ok(())
    }

    fn push_all(&mut self, types: &[ValType]) {
        self.stack.extend_from_slice(types);
    }

    fn push_frame(&mut self, kind: Kind, results: Vec<ValType>) {
        self.ctrls.push(Frame {
            kind,
            results,
            height: self.stack.len(),
            unreachable: false,
            has_else: false,
        });
    }

    /// Checks that the innermost frame produced what it promised and
    /// removes its values.
    fn close_frame(&mut self) -> Result<Frame, InvalidKind> {
        let f = self.ctrls.pop().ok_or(InvalidKind::StackUnderflow)?;
        if f.unreachable {
            self.stack.truncate(f.height);
        } else {
            let want = f.height + f.results.len();
            if self.stack.len() != want {
                return Err(InvalidKind::StackHeight {
                    expected: want,
                    found: self.stack.len(),
                });
            }
            for (i, r) in f.results.iter().enumerate() {
                if self.stack[f.height + i] != *r {
                    return Err(InvalidKind::TypeMismatch {
                        expected: *r,
                        found: self.stack[f.height + i],
                    });
                }
            }
            self.stack.truncate(f.height);
        }
        Ok(f)
    }

    /// The types a branch to this depth gives.
    fn label_types(&self, depth: u32) -> Result<Vec<ValType>, InvalidKind> {
        let n = self.ctrls.len();
        let i = n
            .checked_sub(1 + depth as usize)
            .ok_or(InvalidKind::UnknownLabel(depth))?;
        let f = &self.ctrls[i];
        Ok(if f.kind == Kind::Loop {
            Vec::new()
        } else {
            f.results.clone()
        })
    }

    fn func_ty(&self, index: u32) -> Result<&FuncType, InvalidKind> {
        let t = self
            .ctx
            .func_types
            .get(index as usize)
            .ok_or(InvalidKind::UnknownFunc(index))?;
        Ok(&self.ctx.types[*t as usize])
    }

    fn step(&mut self, ins: &Instr) -> Result<(), InvalidKind> {
        match ins {
            Instr::Unreachable => self.reachable(),
            Instr::Nop => {}
            Instr::Block(bt) => {
                let r = block_results(*bt);
                self.push_frame(Kind::Block, r);
            }
            Instr::Loop(bt) => {
                let r = block_results(*bt);
                self.push_frame(Kind::Loop, r);
            }
            Instr::If(bt) => {
                self.pop(I32)?;
                let r = block_results(*bt);
                self.push_frame(Kind::If, r);
            }
            Instr::Else => {
                let f = self.frame();
                if f.kind != Kind::If {
                    return Err(InvalidKind::ElseWithoutIf);
                }
                let f = self.close_frame()?;
                self.push_frame(Kind::If, f.results);
                if let Some(top) = self.ctrls.last_mut() {
                    top.has_else = true;
                }
            }
            Instr::End => {
                let f = self.close_frame()?;
                if f.kind == Kind::If && !f.has_else && !f.results.is_empty() {
                    return Err(InvalidKind::IfWithoutElse);
                }
                self.push_all(&f.results);
            }
            Instr::Br(depth) => {
                let ts = self.label_types(*depth)?;
                self.pop_all(&ts)?;
                self.reachable();
            }
            Instr::BrIf(depth) => {
                self.pop(I32)?;
                let ts = self.label_types(*depth)?;
                self.pop_all(&ts)?;
                self.push_all(&ts);
            }
            Instr::BrTable { labels, default } => {
                self.pop(I32)?;
                let want = self.label_types(*default)?;
                for l in labels {
                    let ts = self.label_types(*l)?;
                    if ts != want {
                        return Err(InvalidKind::BadBrTable);
                    }
                }
                self.pop_all(&want)?;
                self.reachable();
            }
            Instr::Return => {
                let results = self.func_results.to_vec();
                self.pop_all(&results)?;
                self.reachable();
            }
            Instr::Call(index) => {
                let ty = self.func_ty(*index)?.clone();
                self.pop_all(&ty.params)?;
                self.push_all(&ty.results);
            }
            Instr::CallIndirect { ty, table } => {
                if !self.ctx.has_table || *table != 0 {
                    return Err(InvalidKind::NoTable);
                }
                let t = self
                    .ctx
                    .types
                    .get(*ty as usize)
                    .cloned()
                    .ok_or(InvalidKind::UnknownType(*ty))?;
                self.pop(I32)?;
                self.pop_all(&t.params)?;
                self.push_all(&t.results);
            }
            Instr::Drop => {
                self.pop_any()?;
            }
            Instr::Select => {
                self.pop(I32)?;
                let a = self.pop_any()?;
                self.pop(a)?;
                self.push(a);
            }
            Instr::LocalGet(i) => {
                let t = *self
                    .locals
                    .get(*i as usize)
                    .ok_or(InvalidKind::UnknownLocal(*i))?;
                self.push(t);
            }
            Instr::LocalSet(i) => {
                let t = *self
                    .locals
                    .get(*i as usize)
                    .ok_or(InvalidKind::UnknownLocal(*i))?;
                self.pop(t)?;
            }
            Instr::LocalTee(i) => {
                let t = *self
                    .locals
                    .get(*i as usize)
                    .ok_or(InvalidKind::UnknownLocal(*i))?;
                self.pop(t)?;
                self.push(t);
            }
            Instr::GlobalGet(i) => {
                let (t, _) = *self
                    .ctx
                    .globals
                    .get(*i as usize)
                    .ok_or(InvalidKind::UnknownGlobal(*i))?;
                self.push(t);
            }
            Instr::GlobalSet(i) => {
                let (t, mutable) = *self
                    .ctx
                    .globals
                    .get(*i as usize)
                    .ok_or(InvalidKind::UnknownGlobal(*i))?;
                if !mutable {
                    return Err(InvalidKind::ImmutableGlobal(*i));
                }
                self.pop(t)?;
            }
            Instr::Load(op, m) => {
                self.need_memory()?;
                let natural = load_align(*op);
                if m.align > natural {
                    return Err(InvalidKind::AlignmentTooLarge {
                        align: m.align,
                        natural,
                    });
                }
                self.pop(I32)?;
                self.push(load_type(*op));
            }
            Instr::Store(op, m) => {
                self.need_memory()?;
                let natural = store_align(*op);
                if m.align > natural {
                    return Err(InvalidKind::AlignmentTooLarge {
                        align: m.align,
                        natural,
                    });
                }
                self.pop(store_type(*op))?;
                self.pop(I32)?;
            }
            Instr::MemorySize => {
                self.need_memory()?;
                self.push(I32);
            }
            Instr::MemoryGrow => {
                self.need_memory()?;
                self.pop(I32)?;
                self.push(I32);
            }
            Instr::MemoryCopy | Instr::MemoryFill => {
                self.need_memory()?;
                self.pop(I32)?;
                self.pop(I32)?;
                self.pop(I32)?;
            }
            Instr::I32Const(_) => self.push(I32),
            Instr::I64Const(_) => self.push(I64),
            Instr::F32Const(_) => self.push(F32),
            Instr::F64Const(_) => self.push(F64),
            Instr::Num(op) => {
                let (params, results) = num_sig(op.raw());
                self.pop_all(params)?;
                self.push_all(results);
            }
            Instr::TruncSat(sub) => {
                let from = if *sub < 2 || (4..6).contains(sub) {
                    F32
                } else {
                    F64
                };
                let to = if *sub < 4 { I32 } else { I64 };
                self.pop(from)?;
                self.push(to);
            }
        }
        Ok(())
    }

    fn need_memory(&self) -> Result<(), InvalidKind> {
        if self.ctx.has_memory {
            Ok(())
        } else {
            Err(InvalidKind::NoMemory)
        }
    }
}

fn load_type(op: LoadOp) -> ValType {
    match op {
        LoadOp::I32 | LoadOp::I32S8 | LoadOp::I32U8 | LoadOp::I32S16 | LoadOp::I32U16 => I32,
        LoadOp::I64
        | LoadOp::I64S8
        | LoadOp::I64U8
        | LoadOp::I64S16
        | LoadOp::I64U16
        | LoadOp::I64S32
        | LoadOp::I64U32 => I64,
        LoadOp::F32 => F32,
        LoadOp::F64 => F64,
    }
}

fn store_type(op: StoreOp) -> ValType {
    match op {
        StoreOp::I32 | StoreOp::I32_8 | StoreOp::I32_16 => I32,
        StoreOp::I64 | StoreOp::I64_8 | StoreOp::I64_16 | StoreOp::I64_32 => I64,
        StoreOp::F32 => F32,
        StoreOp::F64 => F64,
    }
}

/// The largest alignment, as a power of two, a load may ask for.
fn load_align(op: LoadOp) -> u32 {
    match op {
        LoadOp::I32 | LoadOp::F32 => 2,
        LoadOp::I64 | LoadOp::F64 => 3,
        LoadOp::I32S8 | LoadOp::I32U8 | LoadOp::I64S8 | LoadOp::I64U8 => 0,
        LoadOp::I32S16 | LoadOp::I32U16 | LoadOp::I64S16 | LoadOp::I64U16 => 1,
        LoadOp::I64S32 | LoadOp::I64U32 => 2,
    }
}

/// The largest alignment, as a power of two, a store may ask for.
fn store_align(op: StoreOp) -> u32 {
    match op {
        StoreOp::I32 | StoreOp::F32 => 2,
        StoreOp::I64 | StoreOp::F64 => 3,
        StoreOp::I32_8 | StoreOp::I64_8 => 0,
        StoreOp::I32_16 | StoreOp::I64_16 => 1,
        StoreOp::I64_32 => 2,
    }
}

/// The operand and result types of a numeric opcode (0x45–0xC4).
fn num_sig(op: u8) -> (&'static [ValType], &'static [ValType]) {
    match op {
        0x45 => (&[I32], &[I32]),
        0x46..=0x4f => (&[I32, I32], &[I32]),
        0x50 => (&[I64], &[I32]),
        0x51..=0x5a => (&[I64, I64], &[I32]),
        0x5b..=0x60 => (&[F32, F32], &[I32]),
        0x61..=0x66 => (&[F64, F64], &[I32]),
        0x67..=0x69 => (&[I32], &[I32]),
        0x6a..=0x78 => (&[I32, I32], &[I32]),
        0x79..=0x7b => (&[I64], &[I64]),
        0x7c..=0x8a => (&[I64, I64], &[I64]),
        0x8b..=0x91 => (&[F32], &[F32]),
        0x92..=0x98 => (&[F32, F32], &[F32]),
        0x99..=0x9f => (&[F64], &[F64]),
        0xa0..=0xa6 => (&[F64, F64], &[F64]),
        0xa7 => (&[I64], &[I32]),
        0xa8..=0xa9 => (&[F32], &[I32]),
        0xaa..=0xab => (&[F64], &[I32]),
        0xac..=0xad => (&[I32], &[I64]),
        0xae..=0xaf => (&[F32], &[I64]),
        0xb0..=0xb1 => (&[F64], &[I64]),
        0xb2..=0xb3 => (&[I32], &[F32]),
        0xb4..=0xb5 => (&[I64], &[F32]),
        0xb6 => (&[F64], &[F32]),
        0xb7..=0xb8 => (&[I32], &[F64]),
        0xb9..=0xba => (&[I64], &[F64]),
        0xbb => (&[F32], &[F64]),
        0xbc => (&[F32], &[I32]),
        0xbd => (&[F64], &[I64]),
        0xbe => (&[I32], &[F32]),
        0xbf => (&[I64], &[F64]),
        0xc0..=0xc1 => (&[I32], &[I32]),
        _ => (&[I64], &[I64]),
    }
}
