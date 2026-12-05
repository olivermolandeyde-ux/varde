// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Module decoding (D36, D37).

use alloc::vec::Vec;

use crate::instr::{BlockType, Instr, LoadOp, MemArg, NumOp, StoreOp};
use crate::reader::Reader;
use crate::{Error, ErrorKind, ValType};

/// The locals of one function: one entry per local, in slot order.
#[derive(Debug, Clone, PartialEq)]
pub struct Body {
    pub locals: Vec<ValType>,
    pub instrs: Vec<Instr>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FuncType {
    pub params: Vec<ValType>,
    pub results: Vec<ValType>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub min: u32,
    pub max: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TableType {
    pub limits: Limits,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlobalType {
    pub ty: ValType,
    pub mutable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternType {
    Func(u32),
    Table(TableType),
    Memory(Limits),
    Global(GlobalType),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import<'a> {
    pub module: &'a str,
    pub name: &'a str,
    pub ty: ExternType,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternKind {
    Func,
    Table,
    Memory,
    Global,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Export<'a> {
    pub name: &'a str,
    pub kind: ExternKind,
    pub index: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Global {
    pub ty: GlobalType,
    pub init: Vec<Instr>,
}

/// An active element segment for table 0.
#[derive(Debug, Clone, PartialEq)]
pub struct Elem {
    pub offset: Vec<Instr>,
    pub funcs: Vec<u32>,
}

/// An active data segment for memory 0.
#[derive(Debug, Clone, PartialEq)]
pub struct Data<'a> {
    pub offset: Vec<Instr>,
    pub bytes: &'a [u8],
}

/// A custom section, kept by name so a host can read build metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Custom<'a> {
    pub name: &'a str,
    pub data: &'a [u8],
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Module<'a> {
    pub version: u32,
    pub types: Vec<FuncType>,
    pub imports: Vec<Import<'a>>,
    /// Type indices of the defined functions, in function-index order.
    pub funcs: Vec<u32>,
    pub tables: Vec<TableType>,
    pub memories: Vec<Limits>,
    pub globals: Vec<Global>,
    pub exports: Vec<Export<'a>>,
    pub start: Option<u32>,
    pub elems: Vec<Elem>,
    pub codes: Vec<Body>,
    pub data: Vec<Data<'a>>,
    /// Custom sections, in the order they appear (V8.2).
    pub custom: Vec<Custom<'a>>,
}

/// Decodes one module. Names and data segments borrow `wasm`.
pub fn decode(wasm: &[u8]) -> Result<Module<'_>, Error> {
    let mut r = Reader::new(wasm);
    if r.bytes(4)? != b"\0asm" {
        return Err(Error::new(0, ErrorKind::BadMagic));
    }
    // The version is four raw bytes, not a LEB128 number.
    let v = r.bytes(4)?;
    let version = u32::from_le_bytes([v[0], v[1], v[2], v[3]]);
    if version != 1 {
        return Err(Error::new(4, ErrorKind::BadVersion(version)));
    }
    let mut m = Module {
        version,
        ..Module::default()
    };
    let mut last = 0u8;
    let mut data_count = None;
    while !r.eof() {
        let at = r.offset();
        let id = r.byte()?;
        let size = r.u32()? as usize;
        let start = r.offset();
        let body = r.bytes(size)?;
        let mut s = Reader::with_base(body, start);
        if id == 0 {
            // A custom section: a name and then anything. Keep it, so the
            // host can read the closure table (V8.2).
            let name = s.name()?;
            let used = s.offset() - start;
            let data = &body[used..];
            m.custom.push(Custom { name, data });
            continue;
        }
        if id > 12 {
            return Err(Error::new(at, ErrorKind::BadSectionId(id)));
        }
        // A section id may appear once; custom sections (id 0) are the
        // exception and are handled above.
        if id <= last {
            return Err(Error::new(at, ErrorKind::SectionsOutOfOrder(id)));
        }
        last = id;
        match id {
            1 => types(&mut s, &mut m)?,
            2 => imports(&mut s, &mut m)?,
            3 => funcs(&mut s, &mut m)?,
            4 => tables(&mut s, &mut m)?,
            5 => memories(&mut s, &mut m)?,
            6 => globals(&mut s, &mut m)?,
            7 => exports(&mut s, &mut m)?,
            8 => m.start = Some(s.u32()?),
            9 => elems(&mut s, &mut m)?,
            10 => codes(&mut s, &mut m)?,
            11 => data(&mut s, &mut m)?,
            12 => data_count = Some(s.u32()?),
            _ => return Err(Error::new(at, ErrorKind::UnsupportedSection(id))),
        }
        if !s.eof() {
            return Err(Error::new(at, ErrorKind::SectionNotConsumed(id)));
        }
    }
    if m.funcs.len() != m.codes.len() {
        return Err(Error::new(
            wasm.len(),
            ErrorKind::FuncCountMismatch {
                funcs: m.funcs.len(),
                codes: m.codes.len(),
            },
        ));
    }
    if let Some(declared) = data_count
        && declared as usize != m.data.len()
    {
        return Err(Error::new(
            wasm.len(),
            ErrorKind::DataCountMismatch {
                declared,
                found: m.data.len(),
            },
        ));
    }
    Ok(m)
}

/// A vector length that the remaining bytes could possibly hold.
fn count(r: &mut Reader) -> Result<usize, Error> {
    let at = r.offset();
    let n = r.u32()? as usize;
    // Every entry takes at least one byte.
    if n > r.remaining() {
        return Err(Error::new(at, ErrorKind::CountTooLarge));
    }
    Ok(n)
}

fn val_type(r: &mut Reader) -> Result<ValType, Error> {
    let at = r.offset();
    match r.byte()? {
        0x7f => Ok(ValType::I32),
        0x7e => Ok(ValType::I64),
        0x7d => Ok(ValType::F32),
        0x7c => Ok(ValType::F64),
        other => Err(Error::new(at, ErrorKind::BadValType(other))),
    }
}

fn val_types(r: &mut Reader) -> Result<Vec<ValType>, Error> {
    let n = count(r)?;
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        out.push(val_type(r)?);
    }
    Ok(out)
}

fn limits(r: &mut Reader) -> Result<Limits, Error> {
    let at = r.offset();
    match r.byte()? {
        0 => Ok(Limits {
            min: r.u32()?,
            max: None,
        }),
        1 => {
            let min = r.u32()?;
            let max = r.u32()?;
            Ok(Limits {
                min,
                max: Some(max),
            })
        }
        other => Err(Error::new(at, ErrorKind::BadLimits(other))),
    }
}

fn types(r: &mut Reader, m: &mut Module<'_>) -> Result<(), Error> {
    let n = count(r)?;
    for _ in 0..n {
        let at = r.offset();
        let form = r.byte()?;
        if form != 0x60 {
            return Err(Error::new(at, ErrorKind::BadTypeForm(form)));
        }
        let params = val_types(r)?;
        let results = val_types(r)?;
        m.types.push(FuncType { params, results });
    }
    Ok(())
}

fn imports<'a>(r: &mut Reader<'a>, m: &mut Module<'a>) -> Result<(), Error> {
    let n = count(r)?;
    for _ in 0..n {
        let module = r.name()?;
        let name = r.name()?;
        let at = r.offset();
        let ty = match r.byte()? {
            0 => ExternType::Func(r.u32()?),
            1 => {
                let t = r.byte()?;
                if t != 0x70 {
                    return Err(Error::new(at, ErrorKind::UnsupportedTable(t)));
                }
                ExternType::Table(TableType { limits: limits(r)? })
            }
            2 => ExternType::Memory(limits(r)?),
            3 => ExternType::Global(global_type(r)?),
            other => return Err(Error::new(at, ErrorKind::BadImportKind(other))),
        };
        m.imports.push(Import { module, name, ty });
    }
    Ok(())
}

fn global_type(r: &mut Reader) -> Result<GlobalType, Error> {
    let ty = val_type(r)?;
    let at = r.offset();
    let mutable = match r.byte()? {
        0 => false,
        1 => true,
        other => return Err(Error::new(at, ErrorKind::BadLimits(other))),
    };
    Ok(GlobalType { ty, mutable })
}

fn funcs(r: &mut Reader, m: &mut Module<'_>) -> Result<(), Error> {
    let n = count(r)?;
    for _ in 0..n {
        m.funcs.push(r.u32()?);
    }
    Ok(())
}

fn tables(r: &mut Reader, m: &mut Module<'_>) -> Result<(), Error> {
    let n = count(r)?;
    for _ in 0..n {
        let at = r.offset();
        let elem = r.byte()?;
        if elem != 0x70 {
            return Err(Error::new(at, ErrorKind::UnsupportedTable(elem)));
        }
        m.tables.push(TableType { limits: limits(r)? });
    }
    Ok(())
}

fn memories(r: &mut Reader, m: &mut Module<'_>) -> Result<(), Error> {
    let n = count(r)?;
    for _ in 0..n {
        m.memories.push(limits(r)?);
    }
    Ok(())
}

fn globals(r: &mut Reader, m: &mut Module<'_>) -> Result<(), Error> {
    let n = count(r)?;
    for _ in 0..n {
        let ty = global_type(r)?;
        let init = expr(r)?;
        m.globals.push(Global { ty, init });
    }
    Ok(())
}

fn exports<'a>(r: &mut Reader<'a>, m: &mut Module<'a>) -> Result<(), Error> {
    let n = count(r)?;
    for _ in 0..n {
        let name = r.name()?;
        let at = r.offset();
        let kind = match r.byte()? {
            0 => ExternKind::Func,
            1 => ExternKind::Table,
            2 => ExternKind::Memory,
            3 => ExternKind::Global,
            other => return Err(Error::new(at, ErrorKind::BadExportKind(other))),
        };
        m.exports.push(Export {
            name,
            kind,
            index: r.u32()?,
        });
    }
    Ok(())
}

fn elems(r: &mut Reader, m: &mut Module<'_>) -> Result<(), Error> {
    let n = count(r)?;
    for _ in 0..n {
        let at = r.offset();
        let flags = r.u32()?;
        if flags != 0 {
            return Err(Error::new(at, ErrorKind::UnsupportedElement(flags)));
        }
        let offset = expr(r)?;
        let n = count(r)?;
        let mut funcs = Vec::with_capacity(n);
        for _ in 0..n {
            funcs.push(r.u32()?);
        }
        m.elems.push(Elem { offset, funcs });
    }
    Ok(())
}

fn data<'a>(r: &mut Reader<'a>, m: &mut Module<'a>) -> Result<(), Error> {
    let n = count(r)?;
    for _ in 0..n {
        let at = r.offset();
        let flags = r.u32()?;
        if flags != 0 {
            return Err(Error::new(at, ErrorKind::UnsupportedData(flags)));
        }
        let offset = expr(r)?;
        let len = r.u32()? as usize;
        let bytes = r.bytes(len)?;
        m.data.push(Data { offset, bytes });
    }
    Ok(())
}

fn codes(r: &mut Reader, m: &mut Module<'_>) -> Result<(), Error> {
    let n = count(r)?;
    for _ in 0..n {
        let at = r.offset();
        let size = r.u32()? as usize;
        let start = r.offset();
        let body = r.bytes(size)?;
        let mut b = Reader::with_base(body, start);
        let groups = count(&mut b)?;
        let mut locals = Vec::new();
        let mut total: u64 = 0;
        for _ in 0..groups {
            let n = b.u32()?;
            total += u64::from(n);
            if total > 1_000_000 {
                return Err(Error::new(b.offset(), ErrorKind::TooManyLocals));
            }
            let ty = val_type(&mut b)?;
            for _ in 0..n {
                locals.push(ty);
            }
        }
        let instrs = expr(&mut b)?;
        if !b.eof() {
            return Err(Error::new(at, ErrorKind::SectionNotConsumed(10)));
        }
        m.codes.push(Body { locals, instrs });
    }
    Ok(())
}

/// An expression: instructions up to the `end` that closes it, at nesting
/// depth 0.
fn expr(r: &mut Reader) -> Result<Vec<Instr>, Error> {
    let mut out = Vec::new();
    let mut depth = 1usize;
    loop {
        let i = instr(r)?;
        match &i {
            Instr::Block(_) | Instr::Loop(_) | Instr::If(_) => depth += 1,
            Instr::End => depth -= 1,
            _ => {}
        }
        let done = depth == 0;
        out.push(i);
        if done {
            return Ok(out);
        }
    }
}

fn instr(r: &mut Reader) -> Result<Instr, Error> {
    let at = r.offset();
    let op = r.byte()?;
    Ok(match op {
        0x00 => Instr::Unreachable,
        0x01 => Instr::Nop,
        0x02 => Instr::Block(block_type(r)?),
        0x03 => Instr::Loop(block_type(r)?),
        0x04 => Instr::If(block_type(r)?),
        0x05 => Instr::Else,
        0x0b => Instr::End,
        0x0c => Instr::Br(r.u32()?),
        0x0d => Instr::BrIf(r.u32()?),
        0x0e => {
            let n = count(r)?;
            let mut labels = Vec::with_capacity(n);
            for _ in 0..n {
                labels.push(r.u32()?);
            }
            Instr::BrTable {
                labels,
                default: r.u32()?,
            }
        }
        0x0f => Instr::Return,
        0x10 => Instr::Call(r.u32()?),
        0x11 => {
            let ty = r.u32()?;
            let table = r.u32()?;
            if table != 0 {
                return Err(Error::new(at, ErrorKind::UnsupportedOpcode(op)));
            }
            Instr::CallIndirect { ty, table }
        }
        0x1a => Instr::Drop,
        0x1b => Instr::Select,
        0x20 => Instr::LocalGet(r.u32()?),
        0x21 => Instr::LocalSet(r.u32()?),
        0x22 => Instr::LocalTee(r.u32()?),
        0x23 => Instr::GlobalGet(r.u32()?),
        0x24 => Instr::GlobalSet(r.u32()?),
        0x28..=0x35 => Instr::Load(load_op(op), mem_arg(r)?),
        0x36..=0x3e => Instr::Store(store_op(op), mem_arg(r)?),
        0x3f => {
            zero(r, op)?;
            Instr::MemorySize
        }
        0x40 => {
            zero(r, op)?;
            Instr::MemoryGrow
        }
        0x41 => Instr::I32Const(r.i32()?),
        0x42 => Instr::I64Const(r.i64()?),
        0x43 => {
            let b = r.bytes(4)?;
            Instr::F32Const(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        }
        0x44 => {
            let b = r.bytes(8)?;
            Instr::F64Const(u64::from_le_bytes([
                b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
            ]))
        }
        0x45..=0xc4 => Instr::Num(NumOp::new(op)),
        0xfc => {
            let sub = r.u32()?;
            match sub {
                0..=7 => Instr::TruncSat(sub),
                // Both instructions carry reserved memory indices, which must
                // be zero and must be consumed.
                10 => {
                    zero(r, op)?;
                    zero(r, op)?;
                    Instr::MemoryCopy
                }
                11 => {
                    zero(r, op)?;
                    Instr::MemoryFill
                }
                _ => return Err(Error::new(at, ErrorKind::UnsupportedOpcode(op))),
            }
        }
        _ => return Err(Error::new(at, ErrorKind::UnsupportedOpcode(op))),
    })
}

/// The byte after `memory.size`, `memory.grow`, `memory.copy` and
/// `memory.fill` must be 0 (one memory).
fn zero(r: &mut Reader, op: u8) -> Result<(), Error> {
    let at = r.offset();
    let b = r.byte()?;
    if b != 0 {
        return Err(Error::new(at, ErrorKind::UnsupportedOpcode(op)));
    }
    Ok(())
}

fn block_type(r: &mut Reader) -> Result<BlockType, Error> {
    let at = r.offset();
    let b = r.byte()?;
    // `0x40` is the empty type; the value types are negative LEB128 bytes.
    match b {
        0x40 => Ok(BlockType::Empty),
        0x7f => Ok(BlockType::Value(ValType::I32)),
        0x7e => Ok(BlockType::Value(ValType::I64)),
        0x7d => Ok(BlockType::Value(ValType::F32)),
        0x7c => Ok(BlockType::Value(ValType::F64)),
        other => Err(Error::new(at, ErrorKind::UnsupportedBlockType(other))),
    }
}

fn mem_arg(r: &mut Reader) -> Result<MemArg, Error> {
    let align = r.u32()?;
    // Bit 6 marks a memory index; with one memory it is never set.
    if align & 0x40 != 0 {
        return Err(Error::new(r.offset(), ErrorKind::UnsupportedOpcode(0x28)));
    }
    // Bits above the flag byte are not defined: the text format calls this
    // malformed, and `align.wast` checks it.
    if align >= 0x80 {
        return Err(Error::new(r.offset(), ErrorKind::BadMemArgFlags(align)));
    }
    Ok(MemArg {
        align,
        offset: r.u32()?,
    })
}

fn load_op(op: u8) -> LoadOp {
    match op {
        0x28 => LoadOp::I32,
        0x29 => LoadOp::I64,
        0x2a => LoadOp::F32,
        0x2b => LoadOp::F64,
        0x2c => LoadOp::I32S8,
        0x2d => LoadOp::I32U8,
        0x2e => LoadOp::I32S16,
        0x2f => LoadOp::I32U16,
        0x30 => LoadOp::I64S8,
        0x31 => LoadOp::I64U8,
        0x32 => LoadOp::I64S16,
        0x33 => LoadOp::I64U16,
        0x34 => LoadOp::I64S32,
        _ => LoadOp::I64U32,
    }
}

fn store_op(op: u8) -> StoreOp {
    match op {
        0x36 => StoreOp::I32,
        0x37 => StoreOp::I64,
        0x38 => StoreOp::F32,
        0x39 => StoreOp::F64,
        0x3a => StoreOp::I32_8,
        0x3b => StoreOp::I32_16,
        0x3c => StoreOp::I64_8,
        0x3d => StoreOp::I64_16,
        _ => StoreOp::I64_32,
    }
}
