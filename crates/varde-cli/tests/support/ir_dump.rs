// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! The text form of an IR module (plan v10.5 §4, D126): the contract between
//! the Rust backend and the Varde backend. `compiler/ir_dump.varde` writes
//! exactly this text and reads it back.
//!
//! One item per line. Names are quoted; a byte outside printable ASCII, a
//! `"` and a `\` are written `\xHH`. Lists of value types are written
//! `i32,i64`, empty as `-`. A float constant is its bits in hex, so NaN
//! payloads and `-0.0` are part of the text. An `if` has an `else` line only
//! when its else branch is not empty. Indentation is for people; the reader
//! ignores it.

use varde_ir::ir::{
    BlockType, ClosureEntry, Func, FuncId, Global, GlobalId, Import, Instr, Mem, Module, Op,
    ValType,
};

pub fn val(t: ValType) -> &'static str {
    match t {
        ValType::I32 => "i32",
        ValType::I64 => "i64",
        ValType::F64 => "f64",
    }
}

pub fn vals(ts: &[ValType]) -> String {
    if ts.is_empty() {
        "-".into()
    } else {
        ts.iter().map(|t| val(*t)).collect::<Vec<_>>().join(",")
    }
}

fn block_type(bt: BlockType) -> &'static str {
    match bt {
        BlockType::Empty => "empty",
        BlockType::Value(t) => val(t),
    }
}

fn mem(m: Mem) -> &'static str {
    match m {
        Mem::I32 => "i32",
        Mem::I64 => "i64",
        Mem::F64 => "f64",
        Mem::I32U8 => "i32u8",
        Mem::I32Store8 => "i32store8",
    }
}

pub fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for b in s.bytes() {
        if (0x20..0x7f).contains(&b) && b != b'"' && b != b'\\' {
            out.push(b as char);
        } else {
            out.push_str(&format!("\\x{b:02x}"));
        }
    }
    out.push('"');
    out
}

fn instr_line(i: &Instr) -> String {
    match i {
        Instr::Unreachable => "unreachable".into(),
        Instr::Nop => "nop".into(),
        Instr::Br(d) => format!("br {d}"),
        Instr::BrIf(d) => format!("br_if {d}"),
        Instr::Return => "return".into(),
        Instr::Call(f) => format!("call {}", f.0),
        Instr::CallImport(n) => format!("call_import {n}"),
        Instr::CallIndirect { params, results } => {
            format!("call_indirect {} {}", vals(params), vals(results))
        }
        Instr::Drop => "drop".into(),
        Instr::Select => "select".into(),
        Instr::LocalGet(n) => format!("local.get {n}"),
        Instr::LocalSet(n) => format!("local.set {n}"),
        Instr::LocalTee(n) => format!("local.tee {n}"),
        Instr::GlobalGet(g) => format!("global.get {}", g.0),
        Instr::GlobalSet(g) => format!("global.set {}", g.0),
        Instr::Load(m, o) => format!("load {} {o}", mem(*m)),
        Instr::Store(m, o) => format!("store {} {o}", mem(*m)),
        Instr::MemorySize => "memory.size".into(),
        Instr::MemoryGrow => "memory.grow".into(),
        Instr::MemoryCopy => "memory.copy".into(),
        Instr::I32Const(v) => format!("i32.const {v}"),
        Instr::I64Const(v) => format!("i64.const {v}"),
        Instr::F64Const(v) => format!("f64.const 0x{:016x}", v.to_bits()),
        Instr::Op(o) => format!("op {o:?}"),
        Instr::Block(..) | Instr::Loop(..) | Instr::If(..) => unreachable!("structured"),
    }
}

fn body(out: &mut String, instrs: &[Instr], depth: usize) {
    let pad = "  ".repeat(depth);
    for i in instrs {
        match i {
            Instr::Block(bt, b) => {
                out.push_str(&format!("{pad}block {}\n", block_type(*bt)));
                body(out, b, depth + 1);
                out.push_str(&format!("{pad}end\n"));
            }
            Instr::Loop(bt, b) => {
                out.push_str(&format!("{pad}loop {}\n", block_type(*bt)));
                body(out, b, depth + 1);
                out.push_str(&format!("{pad}end\n"));
            }
            Instr::If(bt, then, els) => {
                out.push_str(&format!("{pad}if {}\n", block_type(*bt)));
                body(out, then, depth + 1);
                if !els.is_empty() {
                    out.push_str(&format!("{pad}else\n"));
                    body(out, els, depth + 1);
                }
                out.push_str(&format!("{pad}end\n"));
            }
            _ => out.push_str(&format!("{pad}{}\n", instr_line(i))),
        }
    }
}

pub fn dump(m: &Module) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "MEMORY {} {}\n",
        m.memory_pages,
        m.memory_export.as_deref().map_or("-".to_string(), quote)
    ));
    out.push_str(&format!("IMPORTS {}\n", m.imports.len()));
    for (i, imp) in m.imports.iter().enumerate() {
        out.push_str(&format!(
            "IMPORT {i} {} {} {} {}\n",
            quote(&imp.module),
            quote(&imp.name),
            vals(&imp.params),
            vals(&imp.results)
        ));
    }
    out.push_str(&format!("GLOBALS {}\n", m.globals.len()));
    for (i, g) in m.globals.iter().enumerate() {
        out.push_str(&format!(
            "GLOBAL {i} {} {} {} {}\n",
            quote(&g.name),
            val(g.ty),
            if g.mutable { "mut" } else { "const" },
            instr_line(&g.init)
        ));
    }
    out.push_str(&format!("FUNCS {}\n", m.funcs.len()));
    for (i, f) in m.funcs.iter().enumerate() {
        out.push_str(&format!(
            "FUNC {i} {} {} {} {} {}\n",
            quote(&f.name),
            vals(&f.params),
            vals(&f.results),
            vals(&f.locals),
            f.export.as_deref().map_or("-".to_string(), quote)
        ));
        body(&mut out, &f.body, 1);
        out.push_str("ENDFUNC\n");
    }
    out.push_str(&format!(
        "TABLE {}{}\n",
        m.table.len(),
        m.table
            .iter()
            .map(|f| format!(" {}", f.0))
            .collect::<String>()
    ));
    out.push_str(&format!("CLOSURES {}\n", m.closures.len()));
    for (i, c) in m.closures.iter().enumerate() {
        out.push_str(&format!(
            "CLOSURE {i} {:016x} {:016x} {}\n",
            c.layout,
            c.code,
            u8::from(c.transient)
        ));
    }
    out.push_str(&format!(
        "DATA {} {}\n",
        m.data.len(),
        m.data
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    ));
    out
}

// ----- random modules -----

/// A small deterministic generator (an LCG; the dump tests need the same
/// modules every run, and nothing here needs good randomness).
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 11
    }

    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }

    fn pick<T: Copy>(&mut self, xs: &[T]) -> T {
        xs[self.below(xs.len() as u64) as usize]
    }
}

pub const ALL_OPS: [Op; 76] = {
    use Op::*;
    [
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
    ]
};

const MEMS: [Mem; 5] = [Mem::I32, Mem::I64, Mem::F64, Mem::I32U8, Mem::I32Store8];
const VALS: [ValType; 3] = [ValType::I32, ValType::I64, ValType::F64];

fn val_list(r: &mut Rng, max: u64) -> Vec<ValType> {
    (0..r.below(max + 1)).map(|_| r.pick(&VALS)).collect()
}

fn block_ty(r: &mut Rng) -> BlockType {
    if r.below(2) == 0 {
        BlockType::Empty
    } else {
        BlockType::Value(r.pick(&VALS))
    }
}

/// Numbers at the edges of their ranges as often as ordinary ones.
fn edge_u32(r: &mut Rng) -> u32 {
    match r.below(6) {
        0 => 0,
        1 => 127,
        2 => 128,
        3 => u32::MAX,
        4 => r.next() as u32,
        _ => r.below(300) as u32,
    }
}

fn edge_i64(r: &mut Rng) -> i64 {
    match r.below(9) {
        0 => 0,
        1 => -1,
        2 => i64::MIN,
        3 => i64::MAX,
        4 => 63,
        5 => 64,
        6 => -64,
        7 => -65,
        _ => r.next() as i64 >> r.below(60),
    }
}

fn edge_f64(r: &mut Rng) -> f64 {
    match r.below(12) {
        0 => 0.0,
        1 => -0.0,
        2 => f64::NAN,
        3 => f64::from_bits(0x7ff0_0000_0000_0001), // a signalling NaN payload
        4 => f64::from_bits(0xfff8_dead_beef_0000),
        5 => f64::INFINITY,
        6 => f64::NEG_INFINITY,
        7 => f64::MIN_POSITIVE,
        8 => f64::from_bits(1), // the smallest subnormal
        9 => f64::MAX,
        10 => f64::from_bits(r.next() << 11 | r.below(2048)),
        _ => (r.below(2_000_000) as f64 - 1_000_000.0) / 8.0,
    }
}

fn leaf(r: &mut Rng, funcs: u32, imports: u32, globals: u32) -> Instr {
    match r.below(26) {
        0 => Instr::Unreachable,
        1 => Instr::Nop,
        2 => Instr::Br(edge_u32(r)),
        3 => Instr::BrIf(edge_u32(r)),
        4 => Instr::Return,
        5 => Instr::Call(FuncId(r.below(u64::from(funcs)) as u32)),
        6 => Instr::CallImport(r.below(u64::from(imports) + 1) as u32),
        7 => Instr::CallIndirect {
            params: val_list(r, 3),
            results: val_list(r, 2),
        },
        8 => Instr::Drop,
        9 => Instr::Select,
        10 => Instr::LocalGet(edge_u32(r)),
        11 => Instr::LocalSet(edge_u32(r)),
        12 => Instr::LocalTee(edge_u32(r)),
        13 => Instr::GlobalGet(GlobalId(r.below(u64::from(globals) + 1) as u32)),
        14 => Instr::GlobalSet(GlobalId(r.below(u64::from(globals) + 1) as u32)),
        15 => Instr::Load(r.pick(&MEMS), edge_u32(r)),
        16 => Instr::Store(r.pick(&MEMS), edge_u32(r)),
        17 => Instr::MemorySize,
        18 => Instr::MemoryGrow,
        19 => Instr::MemoryCopy,
        20 => Instr::I32Const(match r.below(5) {
            0 => i32::MIN,
            1 => i32::MAX,
            2 => -1,
            _ => edge_i64(r) as i32,
        }),
        21 | 22 => Instr::I64Const(edge_i64(r)),
        23 => Instr::F64Const(edge_f64(r)),
        _ => Instr::Op(r.pick(&ALL_OPS)),
    }
}

fn instrs(r: &mut Rng, depth: u32, funcs: u32, imports: u32, globals: u32) -> Vec<Instr> {
    let n = r.below(if depth == 0 { 14 } else { 6 });
    (0..n)
        .map(|_| {
            if depth < 4 && r.below(6) == 0 {
                let inner = |r: &mut Rng| instrs(r, depth + 1, funcs, imports, globals);
                match r.below(3) {
                    0 => Instr::Block(block_ty(r), inner(r)),
                    1 => Instr::Loop(block_ty(r), inner(r)),
                    _ => {
                        let then = inner(r);
                        // About a third of the branches have no else.
                        let els = if r.below(3) == 0 { vec![] } else { inner(r) };
                        Instr::If(block_ty(r), then, els)
                    }
                }
            } else {
                leaf(r, funcs, imports, globals)
            }
        })
        .collect()
}

fn name(r: &mut Rng) -> String {
    const PIECES: [&str; 12] = [
        "main",
        "rt_alloc",
        "a b",
        "q\"uote",
        "back\\slash",
        "æøå",
        "名前",
        "\n",
        "",
        "x",
        "tindr",
        "log_write",
    ];
    let mut s = String::new();
    for _ in 0..r.below(3) + 1 {
        s.push_str(r.pick(&PIECES));
    }
    s
}

/// A module of random content; not valid WebAssembly, since the encoder
/// copies structure and checks nothing.
pub fn random_module(seed: u64) -> Module {
    let mut r = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0x5555);
    let imports: Vec<Import> = (0..r.below(5))
        .map(|_| Import {
            module: name(&mut r),
            name: name(&mut r),
            params: val_list(&mut r, 3),
            results: val_list(&mut r, 2),
        })
        .collect();
    let globals: Vec<Global> = (0..r.below(4))
        .map(|_| {
            let g = leaf(&mut r, 0, 0, 0);
            Global {
                name: name(&mut r),
                ty: r.pick(&VALS),
                mutable: r.below(2) == 0,
                init: match g {
                    Instr::Br(_) | Instr::BrIf(_) | Instr::Return => Instr::I32Const(7),
                    other => other,
                },
            }
        })
        .collect();
    let nfuncs = r.below(6) as u32;
    let funcs: Vec<Func> = (0..nfuncs)
        .map(|_| Func {
            name: name(&mut r),
            params: val_list(&mut r, 4),
            results: val_list(&mut r, 2),
            // Runs of equal types, so the run-length coding of the locals
            // is exercised.
            locals: {
                let mut v = Vec::new();
                for _ in 0..r.below(4) {
                    let t = r.pick(&VALS);
                    v.extend(std::iter::repeat_n(t, r.below(130) as usize));
                }
                v
            },
            body: instrs(
                &mut r,
                0,
                nfuncs,
                imports.len() as u32,
                globals.len() as u32,
            ),
            export: (r.below(3) == 0).then(|| name(&mut r)),
        })
        .collect();
    let table: Vec<FuncId> = if nfuncs == 0 {
        vec![]
    } else {
        (0..r.below(5))
            .map(|_| FuncId(r.below(u64::from(nfuncs)) as u32))
            .collect()
    };
    let closures: Vec<ClosureEntry> = (0..table.len() + r.below(2) as usize)
        .map(|_| ClosureEntry {
            layout: if r.below(3) == 0 {
                u64::MAX
            } else {
                r.next() << 11 | r.below(2048)
            },
            code: if r.below(3) == 0 { 0 } else { r.next() },
            transient: r.below(2) == 0,
        })
        .collect();
    let data: Vec<u8> = (0..if r.below(3) == 0 { 0 } else { r.below(400) })
        .map(|_| r.next() as u8)
        .collect();
    Module {
        imports,
        funcs,
        globals,
        table,
        closures,
        data,
        memory_pages: match r.below(4) {
            0 => 0,
            1 => 1,
            2 => 200,
            _ => r.next() as u32,
        },
        memory_export: (r.below(2) == 0).then(|| name(&mut r)),
        debug: Default::default(),
    }
}

/// One module that holds every operation, every memory kind and every
/// instruction at least once.
pub fn every_instruction_module() -> Module {
    let mut m = random_module(1);
    let mut body: Vec<Instr> = ALL_OPS.iter().map(|o| Instr::Op(*o)).collect();
    for mm in MEMS {
        body.push(Instr::Load(mm, 0));
        body.push(Instr::Store(mm, u32::MAX));
    }
    body.push(Instr::MemorySize);
    body.push(Instr::MemoryGrow);
    body.push(Instr::MemoryCopy);
    body.push(Instr::Select);
    body.push(Instr::Drop);
    body.push(Instr::Return);
    body.push(Instr::Unreachable);
    body.push(Instr::Nop);
    body.push(Instr::If(
        BlockType::Value(ValType::F64),
        vec![Instr::Nop],
        vec![],
    ));
    m.funcs.push(Func {
        name: "every".into(),
        params: vec![],
        results: vec![],
        locals: vec![ValType::I32, ValType::F64, ValType::F64, ValType::I32],
        body,
        export: Some("every".into()),
    });
    m
}
