// SPDX-License-Identifier: Apache-2.0
//! The IR: WebAssembly's structure (blocks, loops, locals, loads, stores,
//! calls) with named functions and globals, so the lowering and the
//! optimisations can work on it before it is encoded (D21–D23).

/// A WebAssembly value type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ValType {
    I32,
    I64,
    F64,
}

/// What a block, loop or `if` leaves on the stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockType {
    Empty,
    Value(ValType),
}

/// A function of the module (not an import).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FuncId(pub u32);

/// A global variable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GlobalId(pub u32);

/// Numeric and memory instructions without immediates, named as in the
/// WebAssembly specification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Op {
    I32Eqz,
    I32Eq,
    I32Ne,
    I32LtS,
    I32LtU,
    I32GtS,
    I32GtU,
    I32LeS,
    I32LeU,
    I32GeS,
    I32GeU,
    I64Eqz,
    I64Eq,
    I64Ne,
    I64LtS,
    I64LtU,
    I64GtS,
    I64GtU,
    I64LeS,
    I64LeU,
    I64GeS,
    I64GeU,
    F64Eq,
    F64Ne,
    F64Lt,
    F64Gt,
    F64Le,
    F64Ge,
    I32Add,
    I32Sub,
    I32Mul,
    I32DivU,
    I32RemU,
    I32And,
    I32Or,
    I32Xor,
    I32Shl,
    I32ShrU,
    I32ShrS,
    I64Add,
    I64Sub,
    I64Mul,
    I64DivS,
    I64DivU,
    I64RemS,
    I64RemU,
    I64And,
    I64Or,
    I64Xor,
    I64Shl,
    I64ShrS,
    I64ShrU,
    F64Abs,
    F64Neg,
    F64Ceil,
    F64Floor,
    F64Trunc,
    F64Nearest,
    F64Sqrt,
    F64Add,
    F64Sub,
    F64Mul,
    F64Div,
    I32WrapI64,
    I64ExtendI32S,
    I64ExtendI32U,
    I64TruncF64S,
    F64ConvertI64S,
    F64ConvertI64U,
    F32DemoteF64,
    F64PromoteF32,
    I64ReinterpretF64,
    F64ReinterpretI64,
    I64Extend8S,
    I64Extend16S,
    I64Extend32S,
}

/// Width and sign of a memory access.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mem {
    I32,
    I64,
    F64,
    /// One byte, zero-extended into an i32.
    I32U8,
    /// Store the low byte of an i32.
    I32Store8,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Instr {
    Unreachable,
    Nop,
    Block(BlockType, Vec<Instr>),
    Loop(BlockType, Vec<Instr>),
    If(BlockType, Vec<Instr>, Vec<Instr>),
    /// Branch out of the n-th enclosing block (or to the start of a loop).
    Br(u32),
    BrIf(u32),
    Return,
    Call(FuncId),
    /// Call an import by its index among the imports.
    CallImport(u32),
    /// Call the function in the table at the index on top of the stack.
    CallIndirect {
        params: Vec<ValType>,
        results: Vec<ValType>,
    },
    Drop,
    /// `a`, `b`, `cond` on the stack: `cond != 0 ? a : b`.
    Select,
    LocalGet(u32),
    LocalSet(u32),
    LocalTee(u32),
    GlobalGet(GlobalId),
    GlobalSet(GlobalId),
    Load(Mem, u32),
    Store(Mem, u32),
    MemorySize,
    MemoryGrow,
    /// Copies `len` bytes (top) from `src` to `dst` (bulk memory).
    MemoryCopy,
    I32Const(i32),
    I64Const(i64),
    F64Const(f64),
    Op(Op),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Func {
    pub name: String,
    pub params: Vec<ValType>,
    pub results: Vec<ValType>,
    /// Locals after the parameters.
    pub locals: Vec<ValType>,
    pub body: Vec<Instr>,
    /// Exported under this name.
    pub export: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Import {
    pub module: String,
    pub name: String,
    pub params: Vec<ValType>,
    pub results: Vec<ValType>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Global {
    pub name: String,
    pub ty: ValType,
    pub mutable: bool,
    pub init: Instr,
}

/// A whole module.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Module {
    pub imports: Vec<Import>,
    pub funcs: Vec<Func>,
    pub globals: Vec<Global>,
    /// Functions reachable by `CallIndirect`; the table index is the
    /// position here.
    pub table: Vec<FuncId>,
    /// Bytes placed in memory at `DATA_BASE` (string literals and such).
    pub data: Vec<u8>,
    /// Pages of memory at start (64 KiB each).
    pub memory_pages: u32,
    /// Exported memory name, if any.
    pub memory_export: Option<String>,
}

/// Where static data starts. Address 0 is never valid, so 0 can mean nil.
pub const DATA_BASE: u32 = 16;

impl Module {
    pub fn add_func(&mut self, f: Func) -> FuncId {
        self.funcs.push(f);
        FuncId(self.funcs.len() as u32 - 1)
    }

    pub fn add_global(&mut self, g: Global) -> GlobalId {
        self.globals.push(g);
        GlobalId(self.globals.len() as u32 - 1)
    }

    pub fn func(&self, id: FuncId) -> &Func {
        &self.funcs[id.0 as usize]
    }

    pub fn func_mut(&mut self, id: FuncId) -> &mut Func {
        &mut self.funcs[id.0 as usize]
    }

    /// Adds bytes to the static data and returns their address.
    pub fn add_data(&mut self, bytes: &[u8]) -> u32 {
        // Keep everything 8-byte aligned, as heap blocks are.
        while !self.data.len().is_multiple_of(8) {
            self.data.push(0);
        }
        let at = DATA_BASE + self.data.len() as u32;
        self.data.extend_from_slice(bytes);
        at
    }

    /// The table index of `f`, adding it if needed.
    pub fn table_index(&mut self, f: FuncId) -> u32 {
        match self.table.iter().position(|g| *g == f) {
            Some(i) => i as u32,
            None => {
                self.table.push(f);
                self.table.len() as u32 - 1
            }
        }
    }
}
