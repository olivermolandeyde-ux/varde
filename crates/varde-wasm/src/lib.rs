// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! A WebAssembly engine in Varde's own code (V6, `docs/milestones/v6.md`).
//!
//! `no_std` + `alloc`, no dependencies: this crate goes into Tindr. The
//! decoder borrows the module bytes (D36) and reports every problem with
//! the byte offset where it was found; it never panics.
#![no_std]

extern crate alloc;

pub mod decode;
pub mod instr;
pub mod interp;
pub mod reader;
pub mod validate;

pub use decode::{
    Body, Data, Elem, Export, ExternKind, ExternType, FuncType, Global, GlobalType, Import, Limits,
    Module, TableType, decode,
};
pub use instr::{BlockType, Instr, LoadOp, MemArg, NumOp, StoreOp};
pub use interp::{
    Host, Instance, LoadError, Memory, NoHost, Profile, Step, Stop, Trap, Value, read_str,
};
pub use reader::Reader;
pub use validate::{At, Invalid, InvalidKind, validate};

use core::fmt;

/// The value types of the MVP, which is all Varde emits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ValType {
    I32,
    I64,
    F32,
    F64,
}

/// Where in the bytes decoding stopped, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub offset: usize,
    pub kind: ErrorKind,
}

impl Error {
    pub fn new(offset: usize, kind: ErrorKind) -> Self {
        Self { offset, kind }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorKind {
    /// The bytes ended in the middle of something.
    UnexpectedEnd,
    /// Not a WebAssembly module.
    BadMagic,
    /// A version this engine does not read.
    BadVersion(u32),
    /// LEB128 with too many bytes, or with bits set above the value's size.
    BadLeb,
    /// A name that is not UTF-8.
    BadUtf8,
    /// A section id that does not exist.
    BadSectionId(u8),
    /// A section after one with a higher id.
    SectionsOutOfOrder(u8),
    /// A section with bytes left over after its contents.
    SectionNotConsumed(u8),
    /// A value type outside the MVP.
    BadValType(u8),
    /// A type section entry that is not a function type.
    BadTypeForm(u8),
    /// Memory or table limits with an unknown flag.
    BadLimits(u8),
    /// An export kind outside the MVP.
    BadExportKind(u8),
    /// An import kind outside the MVP.
    BadImportKind(u8),
    /// A block type this engine does not read (a type index, not a value).
    UnsupportedBlockType(u8),
    /// A memory access whose alignment field has bits above the flags set.
    BadMemArgFlags(u32),
    /// An instruction this engine does not read yet.
    UnsupportedOpcode(u8),
    /// A section this engine does not read.
    UnsupportedSection(u8),
    /// An element segment with flags other than 0.
    UnsupportedElement(u32),
    /// A data segment with flags other than 0.
    UnsupportedData(u32),
    /// A table that is not `funcref`.
    UnsupportedTable(u8),
    /// A count or length that does not fit in the remaining bytes.
    LengthOverflow,
    /// More locals in one function than this engine allows.
    TooManyLocals,
    /// `func` and `code` sections disagree.
    FuncCountMismatch { funcs: usize, codes: usize },
    /// The data count section disagrees with the data section.
    DataCountMismatch { declared: u32, found: usize },
    /// A vector count larger than what the remaining bytes can hold.
    CountTooLarge,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.kind {
            ErrorKind::UnexpectedEnd => {
                write!(f, "unexpected end of module at byte {}", self.offset)
            }
            ErrorKind::BadMagic => write!(f, "not a WebAssembly module at byte {}", self.offset),
            ErrorKind::BadVersion(v) => {
                write!(f, "unsupported version {v} at byte {}", self.offset)
            }
            ErrorKind::BadLeb => write!(f, "bad LEB128 number at byte {}", self.offset),
            ErrorKind::BadUtf8 => write!(f, "name is not UTF-8 at byte {}", self.offset),
            ErrorKind::BadSectionId(id) => {
                write!(f, "unknown section id {id} at byte {}", self.offset)
            }
            ErrorKind::SectionsOutOfOrder(id) => {
                write!(f, "section {id} is out of order at byte {}", self.offset)
            }
            ErrorKind::SectionNotConsumed(id) => {
                write!(f, "section {id} has bytes left at byte {}", self.offset)
            }
            ErrorKind::BadValType(t) => {
                write!(f, "unknown value type 0x{t:02x} at byte {}", self.offset)
            }
            ErrorKind::BadTypeForm(t) => {
                write!(
                    f,
                    "type entry is not a function (0x{t:02x}) at byte {}",
                    self.offset
                )
            }
            ErrorKind::BadLimits(l) => {
                write!(f, "bad limits flag 0x{l:02x} at byte {}", self.offset)
            }
            ErrorKind::BadExportKind(k) => {
                write!(f, "unknown export kind {k} at byte {}", self.offset)
            }
            ErrorKind::BadImportKind(k) => {
                write!(f, "unknown import kind {k} at byte {}", self.offset)
            }
            ErrorKind::UnsupportedBlockType(t) => {
                write!(
                    f,
                    "unsupported block type 0x{t:02x} at byte {}",
                    self.offset
                )
            }
            ErrorKind::UnsupportedOpcode(op) => {
                write!(f, "unsupported opcode 0x{op:02x} at byte {}", self.offset)
            }
            ErrorKind::BadMemArgFlags(flags) => {
                write!(f, "bad memory flags {flags} at byte {}", self.offset)
            }
            ErrorKind::UnsupportedSection(id) => {
                write!(f, "unsupported section {id} at byte {}", self.offset)
            }
            ErrorKind::UnsupportedElement(flags) => {
                write!(
                    f,
                    "unsupported element flags {flags} at byte {}",
                    self.offset
                )
            }
            ErrorKind::UnsupportedData(flags) => {
                write!(f, "unsupported data flags {flags} at byte {}", self.offset)
            }
            ErrorKind::UnsupportedTable(t) => {
                write!(
                    f,
                    "unsupported table type 0x{t:02x} at byte {}",
                    self.offset
                )
            }
            ErrorKind::LengthOverflow => write!(f, "length overflows at byte {}", self.offset),
            ErrorKind::TooManyLocals => write!(f, "too many locals at byte {}", self.offset),
            ErrorKind::FuncCountMismatch { funcs, codes } => write!(
                f,
                "{funcs} functions but {codes} bodies at byte {}",
                self.offset
            ),
            ErrorKind::DataCountMismatch { declared, found } => write!(
                f,
                "data count says {declared} but there are {found} segments at byte {}",
                self.offset
            ),
            ErrorKind::CountTooLarge => {
                write!(f, "count larger than the module at byte {}", self.offset)
            }
        }
    }
}
