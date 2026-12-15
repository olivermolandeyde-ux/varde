// SPDX-License-Identifier: LicenseRef-VTL-1.0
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

impl Func {
    /// A fingerprint of the function's signature, locals and instructions.
    /// It is built by a canonical walk over the IR, not by `Debug` (D68):
    /// the same IR always gives the same bytes, and a difference in a
    /// parameter, a local type or an immediate always reaches two different
    /// inputs. It is not a cryptographic hash; see D68 for the risk.
    pub fn fingerprint(&self) -> u64 {
        let mut h = Fingerprint::new();
        h.head(self);
        h.instrs(&self.body);
        h.0
    }
}

/// A canonical byte encoding into FNV-1a 64. Lengths are part of the input,
/// so no two trees of instructions can encode to the same bytes by
/// concatenation.
pub struct Fingerprint(u64);

impl Default for Fingerprint {
    fn default() -> Self {
        Self::new()
    }
}

impl Fingerprint {
    pub fn new() -> Self {
        Fingerprint(0xcbf2_9ce4_8422_2325)
    }

    fn byte(&mut self, b: u8) {
        self.0 ^= u64::from(b);
        self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
    }

    fn u32(&mut self, v: u32) {
        for b in v.to_le_bytes() {
            self.byte(b);
        }
    }

    fn u64(&mut self, v: u64) {
        for b in v.to_le_bytes() {
            self.byte(b);
        }
    }

    fn i64(&mut self, v: i64) {
        self.u64(v as u64);
    }

    fn f64(&mut self, v: f64) {
        // Bits, not text: NaN payloads and -0.0 are part of the meaning.
        self.u64(v.to_bits());
    }

    fn valtype(&mut self, t: ValType) {
        self.byte(match t {
            ValType::I32 => 1,
            ValType::I64 => 2,
            ValType::F64 => 3,
        });
    }

    fn mem(&mut self, m: Mem) {
        self.byte(match m {
            Mem::I32 => 1,
            Mem::I64 => 2,
            Mem::F64 => 3,
            Mem::I32U8 => 4,
            Mem::I32Store8 => 5,
        });
    }

    fn blocktype(&mut self, b: BlockType) {
        match b {
            BlockType::Empty => self.byte(0),
            BlockType::Value(t) => {
                self.byte(1);
                self.valtype(t);
            }
        }
    }

    /// Signature and locals of a function (everything but the body).
    fn head(&mut self, f: &Func) {
        self.byte(0x10);
        self.u64(f.params.len() as u64);
        for t in &f.params {
            self.valtype(*t);
        }
        self.u64(f.results.len() as u64);
        for t in &f.results {
            self.valtype(*t);
        }
        self.u64(f.locals.len() as u64);
        for t in &f.locals {
            self.valtype(*t);
        }
        self.instrs(&f.body);
    }

    fn instrs(&mut self, body: &[Instr]) {
        self.u64(body.len() as u64);
        for i in body {
            self.instr(i, &mut Vec::new());
        }
    }

    /// One instruction. `Call` records its target in `calls`, so a module
    /// fingerprint can walk the callees without recursing here.
    fn instr(&mut self, i: &Instr, calls: &mut Vec<FuncId>) {
        match i {
            Instr::Unreachable => self.byte(0),
            Instr::Nop => self.byte(1),
            Instr::Block(bt, body) => {
                self.byte(2);
                self.blocktype(*bt);
                self.instrs(body);
            }
            Instr::Loop(bt, body) => {
                self.byte(3);
                self.blocktype(*bt);
                self.instrs(body);
            }
            Instr::If(bt, then, els) => {
                self.byte(4);
                self.blocktype(*bt);
                self.instrs(then);
                self.instrs(els);
            }
            Instr::Br(n) => {
                self.byte(5);
                self.u32(*n);
            }
            Instr::BrIf(n) => {
                self.byte(6);
                self.u32(*n);
            }
            Instr::Return => self.byte(7),
            Instr::Call(f) => {
                self.byte(8);
                self.u32(f.0);
                calls.push(*f);
            }
            Instr::CallImport(n) => {
                self.byte(9);
                self.u32(*n);
            }
            Instr::CallIndirect { params, results } => {
                self.byte(10);
                self.u64(params.len() as u64);
                for t in params {
                    self.valtype(*t);
                }
                self.u64(results.len() as u64);
                for t in results {
                    self.valtype(*t);
                }
            }
            Instr::Drop => self.byte(11),
            Instr::Select => self.byte(12),
            Instr::LocalGet(n) => {
                self.byte(13);
                self.u32(*n);
            }
            Instr::LocalSet(n) => {
                self.byte(14);
                self.u32(*n);
            }
            Instr::LocalTee(n) => {
                self.byte(15);
                self.u32(*n);
            }
            Instr::GlobalGet(g) => {
                self.byte(16);
                self.u32(g.0);
            }
            Instr::GlobalSet(g) => {
                self.byte(17);
                self.u32(g.0);
            }
            Instr::Load(m, offset) => {
                self.byte(18);
                self.mem(*m);
                self.u32(*offset);
            }
            Instr::Store(m, offset) => {
                self.byte(19);
                self.mem(*m);
                self.u32(*offset);
            }
            Instr::MemorySize => self.byte(20),
            Instr::MemoryGrow => self.byte(21),
            Instr::MemoryCopy => self.byte(22),
            Instr::I32Const(v) => {
                self.byte(23);
                self.u32(*v as u32);
            }
            Instr::I64Const(v) => {
                self.byte(24);
                self.i64(*v);
            }
            Instr::F64Const(v) => {
                self.byte(25);
                self.f64(*v);
            }
            Instr::Op(op) => {
                self.byte(26);
                self.u32(*op as u32);
            }
        }
    }
}

/// What a closure needs to be safe across a reload: the shape of its
/// captured environment and its calling convention (D67). The slots that
/// hold pointers are part of it, because a wrong layout would make the
/// generated code read the wrong offsets.
pub fn closure_layout(
    params: &[ValType],
    results: &[ValType],
    captures: usize,
    ptr_slots: &[u32],
    is_async: bool,
) -> u64 {
    let mut h = Fingerprint::new();
    h.byte(0x20);
    h.u64(params.len() as u64);
    for t in params {
        h.valtype(*t);
    }
    h.u64(results.len() as u64);
    for t in results {
        h.valtype(*t);
    }
    h.u64(captures as u64);
    h.u64(ptr_slots.len() as u64);
    for at in ptr_slots {
        h.u32(*at);
    }
    h.byte(u8::from(is_async));
    h.0 | 1
}

/// What the runtime check needs to know about one closure table slot.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ClosureEntry {
    /// Fingerprint of the captured environment and calling convention.
    pub layout: u64,
    /// Fingerprint of the function's instructions.
    pub code: u64,
    /// A handler built inside a `vis` block: it is recreated by every
    /// `render`, so a reload may change it without migrating state.
    pub transient: bool,
}

/// Direct call targets anywhere in a function body.
fn collect_calls(body: &[Instr], out: &mut Vec<FuncId>) {
    for i in body {
        match i {
            Instr::Block(_, b) | Instr::Loop(_, b) => collect_calls(b, out),
            Instr::If(_, then, els) => {
                collect_calls(then, out);
                collect_calls(els, out);
            }
            Instr::Call(f) => out.push(*f),
            _ => {}
        }
    }
}

/// FNV-1a 64 over bytes; cheap and deterministic.
pub fn fingerprint_bytes(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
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

/// Where a function of the program came from, for `varde build --debug`
/// (V12.6). Never part of the code, the fingerprints or the IR text.
#[derive(Debug, Clone, PartialEq)]
pub struct DebugFunc {
    pub func: FuncId,
    /// The name in the source (`lengde`, not a mangled instance name).
    pub name: String,
    /// The file of the declaration (0 is the standard library).
    pub file: usize,
    /// Byte offsets of the declaration in that file.
    pub start: usize,
    pub end: usize,
    pub params: Vec<String>,
}

/// The debug entries of a module. Two modules that differ only here are
/// equal: it is information about the source, not part of the program.
#[derive(Debug, Clone, Default)]
pub struct DebugInfo(pub Vec<DebugFunc>);

impl PartialEq for DebugInfo {
    fn eq(&self, _: &DebugInfo) -> bool {
        true
    }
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
    /// What each table slot holds, for the closure check (V8.2). Parallel
    /// to `table`; a default entry means "not a closure".
    pub closures: Vec<ClosureEntry>,
    /// Bytes placed in memory at `DATA_BASE` (string literals and such).
    pub data: Vec<u8>,
    /// Pages of memory at start (64 KiB each).
    pub memory_pages: u32,
    /// Exported memory name, if any.
    pub memory_export: Option<String>,
    /// Source positions of the functions (see `DebugInfo`).
    pub debug: DebugInfo,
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
                self.closures.push(ClosureEntry::default());
                self.table.len() as u32 - 1
            }
        }
    }

    /// Records that a table slot holds a closure with this layout and code.
    pub fn mark_closure(&mut self, slot: u32, entry: ClosureEntry) {
        if let Some(at) = self.closures.get_mut(slot as usize) {
            *at = entry;
        }
    }

    /// Fills in the fingerprint of every table slot, after lowering and
    /// optimisation (V8.2, D68). Every slot is covered, not only the ones
    /// that hold a closure: a function value's thunk and a drop function
    /// can also be kept by an app (in `HEADER` or `DROP`), and a preserved
    /// index must never reach different code. The fingerprint follows
    /// direct calls, so a thunk that calls a changed function changes too.
    pub fn seal_table(&mut self) {
        while self.closures.len() < self.table.len() {
            self.closures.push(ClosureEntry::default());
        }
        self.closures.truncate(self.table.len());
        for slot in 0..self.table.len() {
            if self.closures[slot].layout == 0 && self.closures[slot].code == 0 {
                self.closures[slot].layout = 1;
            }
            self.closures[slot].code = self.code_fingerprint(self.table[slot]) | 1;
        }
    }

    /// A fingerprint of the code reachable from `root` along direct calls.
    /// Indirect calls are not followed: a table slot's target is checked on
    /// its own, and the callers are checked too.
    pub fn code_fingerprint(&self, root: FuncId) -> u64 {
        fn walk(m: &Module, id: FuncId, seen: &mut Vec<FuncId>, h: &mut Fingerprint) {
            let f = m.func(id);
            h.byte(0x30);
            h.head(f);
            let mut calls = Vec::new();
            collect_calls(&f.body, &mut calls);
            for c in calls {
                if !seen.contains(&c) {
                    seen.push(c);
                    walk(m, c, seen, h);
                }
            }
        }
        let mut h = Fingerprint::new();
        let mut seen = vec![root];
        walk(self, root, &mut seen, &mut h);
        h.0
    }

    /// The closure table as the payload of the `varde.closures` custom
    /// section (V8.2): a version, then one 24-byte entry per table slot. It
    /// cannot live in linear memory, because the allocator's heap base is
    /// fixed before the table is known and would overwrite it.
    pub fn closure_table_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(4 + self.table.len() * 24);
        bytes.extend_from_slice(&varde_rt::CLOSURE_TABLE_VERSION.to_le_bytes());
        for slot in 0..self.table.len() {
            let entry = self.closures.get(slot).copied().unwrap_or_default();
            let (layout, code) = if entry.layout == 0 && entry.code == 0 {
                (0, 0)
            } else {
                (entry.layout | 1, entry.code | 1)
            };
            bytes.extend_from_slice(&layout.to_le_bytes());
            bytes.extend_from_slice(&code.to_le_bytes());
            bytes.extend_from_slice(&u64::from(entry.transient).to_le_bytes());
        }
        bytes
    }
}
