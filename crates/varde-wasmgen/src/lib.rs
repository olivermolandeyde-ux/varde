// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Encodes a `varde_ir::Module` as a WebAssembly binary module.
//! Written from the WebAssembly Core Specification, binary format chapter.

use varde_ir::ir::{BlockType, Func, Instr, Mem, Module, Op, ValType};

type TypeOf<'a> = dyn FnMut(&[ValType], &[ValType]) -> u32 + 'a;

/// Builds the binary.
pub fn emit(module: &Module) -> Vec<u8> {
    emit_with(module, None)
}

/// Builds the binary with a `varde.debug` section (V12.6): one text line per
/// function of the program, `func<TAB>index<TAB>name<TAB>file<TAB>line<TAB>
/// column<TAB>params`, where `index` is the WebAssembly function index, `file`
/// the number given with its source, and the position is 1-based (columns in
/// characters). `sources` pairs a file number with its text. The code is the
/// same as without the section.
pub fn emit_debug(module: &Module, sources: &[(usize, &str)]) -> Vec<u8> {
    emit_with(module, Some(sources))
}

fn emit_with(module: &Module, sources: Option<&[(usize, &str)]>) -> Vec<u8> {
    let mut types: Vec<(Vec<ValType>, Vec<ValType>)> = Vec::new();
    let mut type_of = |params: &[ValType], results: &[ValType]| -> u32 {
        match types.iter().position(|(p, r)| p == params && r == results) {
            Some(i) => i as u32,
            None => {
                types.push((params.to_vec(), results.to_vec()));
                types.len() as u32 - 1
            }
        }
    };
    let import_types: Vec<u32> = module
        .imports
        .iter()
        .map(|i| type_of(&i.params, &i.results))
        .collect();
    let func_types: Vec<u32> = module
        .funcs
        .iter()
        .map(|f| type_of(&f.params, &f.results))
        .collect();
    let imports = module.imports.len() as u32;
    let mut bodies = Vec::new();
    for f in &module.funcs {
        bodies.push(code(f, imports, &mut type_of));
    }
    let mut globals = Vec::new();
    for g in &module.globals {
        globals.push(valtype(g.ty));
        globals.push(u8::from(g.mutable));
        instr(&mut globals, &g.init, imports, &mut type_of);
        globals.push(0x0b);
    }

    let mut out = b"\0asm\x01\0\0\0".to_vec();

    let mut sec = Vec::new();
    uleb(&mut sec, types.len() as u64);
    for (params, results) in &types {
        sec.push(0x60);
        uleb(&mut sec, params.len() as u64);
        sec.extend(params.iter().map(|t| valtype(*t)));
        uleb(&mut sec, results.len() as u64);
        sec.extend(results.iter().map(|t| valtype(*t)));
    }
    section(&mut out, 1, &sec);

    if !module.imports.is_empty() {
        let mut sec = Vec::new();
        uleb(&mut sec, module.imports.len() as u64);
        for (imp, ty) in module.imports.iter().zip(&import_types) {
            name(&mut sec, &imp.module);
            name(&mut sec, &imp.name);
            sec.push(0x00);
            uleb(&mut sec, *ty as u64);
        }
        section(&mut out, 2, &sec);
    }

    let mut sec = Vec::new();
    uleb(&mut sec, func_types.len() as u64);
    for t in &func_types {
        uleb(&mut sec, *t as u64);
    }
    section(&mut out, 3, &sec);

    // Always present: `call_indirect` needs table 0 even when it is empty.
    {
        let mut sec = vec![1, 0x70, 0x00];
        uleb(&mut sec, module.table.len() as u64);
        section(&mut out, 4, &sec);
    }

    let mut sec = vec![1, 0x00];
    uleb(&mut sec, module.memory_pages.max(1) as u64);
    section(&mut out, 5, &sec);

    if !module.globals.is_empty() {
        let mut sec = Vec::new();
        uleb(&mut sec, module.globals.len() as u64);
        sec.extend(globals);
        section(&mut out, 6, &sec);
    }

    let mut exports: Vec<(String, u8, u32)> = Vec::new();
    if let Some(m) = &module.memory_export {
        exports.push((m.clone(), 0x02, 0));
    }
    for (i, f) in module.funcs.iter().enumerate() {
        if let Some(e) = &f.export {
            exports.push((e.clone(), 0x00, imports + i as u32));
        }
    }
    let mut sec = Vec::new();
    uleb(&mut sec, exports.len() as u64);
    for (n, kind, idx) in &exports {
        name(&mut sec, n);
        sec.push(*kind);
        uleb(&mut sec, *idx as u64);
    }
    section(&mut out, 7, &sec);

    if !module.table.is_empty() {
        let mut sec = vec![1, 0x00, 0x41, 0x00, 0x0b];
        uleb(&mut sec, module.table.len() as u64);
        for f in &module.table {
            uleb(&mut sec, (imports + f.0) as u64);
        }
        section(&mut out, 9, &sec);
    }

    let mut sec = Vec::new();
    uleb(&mut sec, bodies.len() as u64);
    for b in bodies {
        uleb(&mut sec, b.len() as u64);
        sec.extend(b);
    }
    section(&mut out, 10, &sec);

    // The closure table travels in a custom section, never in memory: it
    // is build metadata for the hot reload check (V8.2).
    if !module.closures.is_empty() {
        let mut sec = Vec::new();
        name(&mut sec, "varde.closures");
        sec.extend_from_slice(&module.closure_table_bytes());
        section(&mut out, 0, &sec);
    }

    if !module.data.is_empty() {
        let mut sec = vec![1, 0x00, 0x41];
        sleb(&mut sec, varde_ir::ir::DATA_BASE as i64);
        sec.push(0x0b);
        uleb(&mut sec, module.data.len() as u64);
        sec.extend_from_slice(&module.data);
        section(&mut out, 11, &sec);
    }

    if let Some(sources) = sources {
        let mut sec = Vec::new();
        name(&mut sec, "varde.debug");
        sec.extend_from_slice(debug_text(module, sources, imports).as_bytes());
        section(&mut out, 0, &sec);
    }
    out
}

fn debug_text(module: &Module, sources: &[(usize, &str)], imports: u32) -> String {
    let mut text = String::from("varde.debug 1\n");
    for d in &module.debug.0 {
        let Some((_, src)) = sources.iter().find(|(file, _)| *file == d.file) else {
            continue;
        };
        let start = d.start.min(src.len());
        let before = &src[..start];
        let line = before.matches('\n').count() + 1;
        let column = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
        text.push_str(&format!(
            "func\t{}\t{}\t{}\t{}\t{}\t{}\n",
            d.func.0 + imports,
            d.name,
            d.file,
            line,
            column,
            d.params.join(",")
        ));
    }
    text
}

fn code(f: &Func, imports: u32, type_of: &mut TypeOf) -> Vec<u8> {
    let mut body = Vec::new();
    // Locals, run-length encoded by type.
    let mut runs: Vec<(u32, ValType)> = Vec::new();
    for t in &f.locals {
        match runs.last_mut() {
            Some((n, last)) if last == t => *n += 1,
            _ => runs.push((1, *t)),
        }
    }
    uleb(&mut body, runs.len() as u64);
    for (n, t) in runs {
        uleb(&mut body, n as u64);
        body.push(valtype(t));
    }
    for i in &f.body {
        instr(&mut body, i, imports, type_of);
    }
    body.push(0x0b);
    body
}

fn valtype(t: ValType) -> u8 {
    match t {
        ValType::I32 => 0x7f,
        ValType::I64 => 0x7e,
        ValType::F64 => 0x7c,
    }
}

fn blocktype(out: &mut Vec<u8>, bt: BlockType) {
    match bt {
        BlockType::Empty => out.push(0x40),
        BlockType::Value(t) => out.push(valtype(t)),
    }
}

fn instr(out: &mut Vec<u8>, i: &Instr, imports: u32, type_of: &mut TypeOf) {
    match i {
        Instr::Unreachable => out.push(0x00),
        Instr::Nop => out.push(0x01),
        Instr::Block(bt, body) | Instr::Loop(bt, body) => {
            out.push(if matches!(i, Instr::Block(..)) {
                0x02
            } else {
                0x03
            });
            blocktype(out, *bt);
            for x in body {
                instr(out, x, imports, type_of);
            }
            out.push(0x0b);
        }
        Instr::If(bt, then, els) => {
            out.push(0x04);
            blocktype(out, *bt);
            for x in then {
                instr(out, x, imports, type_of);
            }
            if !els.is_empty() {
                out.push(0x05);
                for x in els {
                    instr(out, x, imports, type_of);
                }
            }
            out.push(0x0b);
        }
        Instr::Br(d) => {
            out.push(0x0c);
            uleb(out, *d as u64);
        }
        Instr::BrIf(d) => {
            out.push(0x0d);
            uleb(out, *d as u64);
        }
        Instr::Return => out.push(0x0f),
        Instr::Call(f) => {
            out.push(0x10);
            uleb(out, (imports + f.0) as u64);
        }
        Instr::CallImport(i) => {
            out.push(0x10);
            uleb(out, *i as u64);
        }
        Instr::CallIndirect { params, results } => {
            out.push(0x11);
            uleb(out, type_of(params, results) as u64);
            out.push(0x00);
        }
        Instr::Drop => out.push(0x1a),
        Instr::Select => out.push(0x1b),
        Instr::LocalGet(n) => {
            out.push(0x20);
            uleb(out, *n as u64);
        }
        Instr::LocalSet(n) => {
            out.push(0x21);
            uleb(out, *n as u64);
        }
        Instr::LocalTee(n) => {
            out.push(0x22);
            uleb(out, *n as u64);
        }
        Instr::GlobalGet(g) => {
            out.push(0x23);
            uleb(out, g.0 as u64);
        }
        Instr::GlobalSet(g) => {
            out.push(0x24);
            uleb(out, g.0 as u64);
        }
        Instr::Load(m, offset) | Instr::Store(m, offset) => {
            let load = matches!(i, Instr::Load(..));
            let (op, align) = match (m, load) {
                (Mem::I32, true) => (0x28, 2),
                (Mem::I64, true) => (0x29, 3),
                (Mem::F64, true) => (0x2b, 3),
                (Mem::I32U8, _) => (0x2d, 0),
                (Mem::I32, false) => (0x36, 2),
                (Mem::I64, false) => (0x37, 3),
                (Mem::F64, false) => (0x39, 3),
                (Mem::I32Store8, _) => (0x3a, 0),
            };
            out.push(op);
            uleb(out, align);
            uleb(out, *offset as u64);
        }
        Instr::MemorySize => out.extend([0x3f, 0x00]),
        Instr::MemoryGrow => out.extend([0x40, 0x00]),
        Instr::MemoryCopy => out.extend([0xfc, 0x0a, 0x00, 0x00]),
        Instr::I32Const(v) => {
            out.push(0x41);
            sleb(out, *v as i64);
        }
        Instr::I64Const(v) => {
            out.push(0x42);
            sleb(out, *v);
        }
        Instr::F64Const(v) => {
            out.push(0x44);
            out.extend_from_slice(&v.to_le_bytes());
        }
        Instr::Op(op) => out.push(opcode(*op)),
    }
}

fn opcode(op: Op) -> u8 {
    use Op::*;
    match op {
        I32Eqz => 0x45,
        I32Eq => 0x46,
        I32Ne => 0x47,
        I32LtS => 0x48,
        I32LtU => 0x49,
        I32GtS => 0x4a,
        I32GtU => 0x4b,
        I32LeS => 0x4c,
        I32LeU => 0x4d,
        I32GeS => 0x4e,
        I32GeU => 0x4f,
        I64Eqz => 0x50,
        I64Eq => 0x51,
        I64Ne => 0x52,
        I64LtS => 0x53,
        I64LtU => 0x54,
        I64GtS => 0x55,
        I64GtU => 0x56,
        I64LeS => 0x57,
        I64LeU => 0x58,
        I64GeS => 0x59,
        I64GeU => 0x5a,
        F64Eq => 0x61,
        F64Ne => 0x62,
        F64Lt => 0x63,
        F64Gt => 0x64,
        F64Le => 0x65,
        F64Ge => 0x66,
        I32Add => 0x6a,
        I32Sub => 0x6b,
        I32Mul => 0x6c,
        I32DivU => 0x6e,
        I32RemU => 0x70,
        I32And => 0x71,
        I32Or => 0x72,
        I32Xor => 0x73,
        I32Shl => 0x74,
        I32ShrS => 0x75,
        I32ShrU => 0x76,
        I64Add => 0x7c,
        I64Sub => 0x7d,
        I64Mul => 0x7e,
        I64DivS => 0x7f,
        I64DivU => 0x80,
        I64RemS => 0x81,
        I64RemU => 0x82,
        I64And => 0x83,
        I64Or => 0x84,
        I64Xor => 0x85,
        I64Shl => 0x86,
        I64ShrS => 0x87,
        I64ShrU => 0x88,
        F64Abs => 0x99,
        F64Neg => 0x9a,
        F64Ceil => 0x9b,
        F64Floor => 0x9c,
        F64Trunc => 0x9d,
        F64Nearest => 0x9e,
        F64Sqrt => 0x9f,
        F64Add => 0xa0,
        F64Sub => 0xa1,
        F64Mul => 0xa2,
        F64Div => 0xa3,
        I32WrapI64 => 0xa7,
        I64ExtendI32S => 0xac,
        I64ExtendI32U => 0xad,
        I64TruncF64S => 0xb0,
        F32DemoteF64 => 0xb6,
        F64ConvertI64S => 0xb9,
        F64ConvertI64U => 0xba,
        F64PromoteF32 => 0xbb,
        I64ReinterpretF64 => 0xbd,
        F64ReinterpretI64 => 0xbf,
        I64Extend8S => 0xc2,
        I64Extend16S => 0xc3,
        I64Extend32S => 0xc4,
    }
}

fn section(out: &mut Vec<u8>, id: u8, body: &[u8]) {
    out.push(id);
    uleb(out, body.len() as u64);
    out.extend_from_slice(body);
}

fn name(out: &mut Vec<u8>, s: &str) {
    uleb(out, s.len() as u64);
    out.extend_from_slice(s.as_bytes());
}

fn uleb(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let byte = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            return out.push(byte);
        }
        out.push(byte | 0x80);
    }
}

fn sleb(out: &mut Vec<u8>, mut v: i64) {
    loop {
        let byte = (v & 0x7f) as u8;
        v >>= 7;
        if (v == 0 && byte & 0x40 == 0) || (v == -1 && byte & 0x40 != 0) {
            return out.push(byte);
        }
        out.push(byte | 0x80);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leb128_matches_spec_examples() {
        let mut u = Vec::new();
        uleb(&mut u, 624485);
        assert_eq!(u, [0xe5, 0x8e, 0x26]);
        let mut s = Vec::new();
        sleb(&mut s, -123456);
        assert_eq!(s, [0xc0, 0xbb, 0x78]);
        let mut small = Vec::new();
        sleb(&mut small, 64);
        assert_eq!(small, [0xc0, 0x00]);
        let mut big = Vec::new();
        sleb(&mut big, i64::MIN);
        assert_eq!(big.len(), 10);
    }
}
