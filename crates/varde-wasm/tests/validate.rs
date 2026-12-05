// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V6: the validator accepts every module the compiler makes and rejects
//! the classic mistakes, each with the instruction where it happened.

use std::path::Path;

use varde_wasm::{Invalid, InvalidKind, ValType, decode, validate};

const I32: u8 = 0x7f;
const I64: u8 = 0x7e;

fn leb(mut v: u32, out: &mut Vec<u8>) {
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            return;
        }
        out.push(b | 0x80);
    }
}

fn section(out: &mut Vec<u8>, id: u8, body: &[u8]) {
    out.push(id);
    leb(body.len() as u32, out);
    out.extend_from_slice(body);
}

/// A tiny module builder: types, functions with bodies, globals and a
/// memory. Enough to write the invalid cases by hand.
#[derive(Default)]
struct Mod {
    types: Vec<(Vec<u8>, Vec<u8>)>,
    funcs: Vec<u32>,
    globals: Vec<(u8, bool)>,
    memory: bool,
    bodies: Vec<Vec<u8>>,
}

impl Mod {
    fn new() -> Self {
        Self::default()
    }

    fn ty(&mut self, params: &[u8], results: &[u8]) -> u32 {
        self.types.push((params.to_vec(), results.to_vec()));
        (self.types.len() - 1) as u32
    }

    fn global(&mut self, ty: u8, mutable: bool) {
        self.globals.push((ty, mutable));
    }

    /// Adds a function; instructions are raw opcodes, `end` is appended.
    fn func(&mut self, ty: u32, instrs: &[u8]) {
        self.funcs.push(ty);
        let mut body = Vec::new();
        leb(0, &mut body);
        body.extend_from_slice(instrs);
        body.push(0x0b);
        self.bodies.push(body);
    }

    fn build(&self) -> Vec<u8> {
        let mut out = b"\0asm\x01\0\0\0".to_vec();
        let mut s = Vec::new();
        leb(self.types.len() as u32, &mut s);
        for (p, r) in &self.types {
            s.push(0x60);
            leb(p.len() as u32, &mut s);
            s.extend_from_slice(p);
            leb(r.len() as u32, &mut s);
            s.extend_from_slice(r);
        }
        section(&mut out, 1, &s);

        let mut s = Vec::new();
        leb(self.funcs.len() as u32, &mut s);
        for t in &self.funcs {
            leb(*t, &mut s);
        }
        section(&mut out, 3, &s);

        if self.memory {
            let mut s = Vec::new();
            leb(1, &mut s);
            s.push(0);
            leb(1, &mut s);
            section(&mut out, 5, &s);
        }
        if !self.globals.is_empty() {
            let mut s = Vec::new();
            leb(self.globals.len() as u32, &mut s);
            for (ty, mutable) in &self.globals {
                s.push(*ty);
                s.push(u8::from(*mutable));
                s.extend_from_slice(&[0x41, 0, 0x0b]);
            }
            section(&mut out, 6, &s);
        }

        let mut s = Vec::new();
        leb(self.bodies.len() as u32, &mut s);
        for b in &self.bodies {
            leb(b.len() as u32, &mut s);
            s.extend_from_slice(b);
        }
        section(&mut out, 10, &s);
        out
    }

    fn check(&self) -> Result<(), Invalid> {
        validate(&decode(&self.build()).expect("the builder makes valid bytes"))
    }

    fn kind(&self) -> InvalidKind {
        self.check().expect_err("expected an error").kind
    }
}

fn mismatch(expected: ValType, found: ValType) -> InvalidKind {
    InvalidKind::TypeMismatch { expected, found }
}

#[test]
fn wrong_result_and_operand_types() {
    // (i32) -> i32 that returns an i64.
    let mut m = Mod::new();
    let t = m.ty(&[I32], &[I32]);
    m.func(t, &[0x42, 0x00]);
    assert_eq!(m.kind(), mismatch(ValType::I32, ValType::I64));

    // i32.add on an i64 local.
    let mut m = Mod::new();
    let t = m.ty(&[I64], &[I64]);
    m.func(t, &[0x20, 0x00, 0x41, 0x01, 0x6a]);
    // Operands are popped from the top: the i32 operand of `add` meets i64.
    assert_eq!(m.kind(), mismatch(ValType::I32, ValType::I64));

    // A block that promises i32 but branches with an i64.
    let mut m = Mod::new();
    let t = m.ty(&[], &[]);
    m.func(t, &[0x02, I32, 0x42, 0x00, 0x0c, 0x00, 0x0b, 0x1a]);
    assert_eq!(m.kind(), mismatch(ValType::I32, ValType::I64));
}

#[test]
fn stack_and_index_errors() {
    // i32.add with nothing on the stack.
    let mut m = Mod::new();
    let t = m.ty(&[], &[]);
    m.func(t, &[0x6a]);
    assert_eq!(m.kind(), InvalidKind::StackUnderflow);

    // A local that does not exist.
    let mut m = Mod::new();
    let t = m.ty(&[], &[]);
    m.func(t, &[0x20, 0x07]);
    assert_eq!(m.kind(), InvalidKind::UnknownLocal(7));

    // A branch depth that does not exist.
    let mut m = Mod::new();
    let t = m.ty(&[], &[]);
    m.func(t, &[0x0c, 0x03]);
    assert_eq!(m.kind(), InvalidKind::UnknownLabel(3));

    // A function index that does not exist.
    let mut m = Mod::new();
    let t = m.ty(&[], &[]);
    m.func(t, &[0x10, 0x05]);
    assert_eq!(m.kind(), InvalidKind::UnknownFunc(5));

    // A value left on the stack at the end.
    let mut m = Mod::new();
    let t = m.ty(&[], &[]);
    m.func(t, &[0x41, 0x01]);
    assert!(matches!(
        m.kind(),
        InvalidKind::StackHeight {
            expected: 0,
            found: 1
        }
    ));

    // A type index no type has.
    let mut m = Mod::new();
    m.funcs.push(5);
    m.bodies.push(vec![0, 0x0b]);
    assert_eq!(m.kind(), InvalidKind::UnknownType(5));
}

#[test]
fn control_flow_rules() {
    // `if` that produces a value must have an `else`.
    let mut m = Mod::new();
    let t = m.ty(&[], &[]);
    m.func(t, &[0x41, 0x01, 0x04, I32, 0x41, 0x02, 0x0b, 0x1a]);
    assert_eq!(m.kind(), InvalidKind::IfWithoutElse);

    // `br_table` labels must produce the same types.
    let mut m = Mod::new();
    let t = m.ty(&[], &[]);
    m.func(
        t,
        &[
            0x02, I32, 0x03, 0x40, 0x41, 0x00, 0x0e, 0x01, 0x00, 0x01, 0x0b, 0x0b, 0x1a,
        ],
    );
    assert_eq!(m.kind(), InvalidKind::BadBrTable);

    // `else` without an `if`.
    let mut m = Mod::new();
    let t = m.ty(&[], &[]);
    m.func(t, &[0x05]);
    assert_eq!(m.kind(), InvalidKind::ElseWithoutIf);
}

#[test]
fn globals_and_memory() {
    // Writing an immutable global.
    let mut m = Mod::new();
    m.global(I32, false);
    let t = m.ty(&[], &[]);
    m.func(t, &[0x41, 0x01, 0x24, 0x00]);
    assert_eq!(m.kind(), InvalidKind::ImmutableGlobal(0));

    // `memory.size` without a memory.
    let mut m = Mod::new();
    let t = m.ty(&[], &[]);
    m.func(t, &[0x3f, 0x00, 0x1a]);
    assert_eq!(m.kind(), InvalidKind::NoMemory);

    // The same program is fine once the memory exists.
    let mut m = Mod::new();
    m.memory = true;
    let t = m.ty(&[], &[]);
    m.func(t, &[0x3f, 0x00, 0x1a]);
    assert!(m.check().is_ok());
}

#[test]
fn unreachable_code_is_polymorphic() {
    // (i32) -> i64 whose body is only `unreachable`: valid.
    let mut m = Mod::new();
    let t = m.ty(&[I32], &[I64]);
    m.func(t, &[0x00]);
    assert!(m.check().is_ok(), "{:?}", m.check());

    // `if`/`else` that both produce the result: valid.
    let mut m = Mod::new();
    let t = m.ty(&[], &[I32]);
    m.func(
        t,
        &[0x41, 0x00, 0x04, I32, 0x41, 0x01, 0x05, 0x41, 0x02, 0x0b],
    );
    assert!(m.check().is_ok(), "{:?}", m.check());

    // A call between two functions: valid.
    let mut m = Mod::new();
    let t = m.ty(&[I32], &[I32]);
    m.func(t, &[0x20, 0x00]);
    m.func(t, &[0x41, 0x03, 0x10, 0x00]);
    assert!(m.check().is_ok(), "{:?}", m.check());

    // Code after `return` is unreachable, so a branch that needs an i32
    // there must not be asked for one (found on optimized output).
    let mut m = Mod::new();
    let t = m.ty(&[], &[I32]);
    m.func(t, &[0x41, 0x01, 0x0f, 0x0c, 0x00]);
    assert!(m.check().is_ok(), "{:?}", m.check());
}

/// Every module the compiler makes must validate: the run tests, the main
/// examples, and the app, service and async units.
#[test]
fn the_compilers_modules_validate() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut seen = 0;
    let run = root.join("tests/run");
    for entry in std::fs::read_dir(&run).expect("tests/run") {
        let path = entry.expect("entry").path();
        if path.extension().is_none_or(|e| e != "varde") {
            continue;
        }
        let src = std::fs::read_to_string(&path).expect("readable");
        let wasm = varde_cli::compile(&src).unwrap_or_else(|e| panic!("{}: {e:?}", path.display()));
        let m = decode(&wasm).expect("decodes");
        validate(&m).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        seen += 1;
    }
    let examples = root.join("examples");
    for entry in std::fs::read_dir(&examples).expect("examples") {
        let path = entry.expect("entry").path();
        if path.extension().is_none_or(|e| e != "varde") {
            continue;
        }
        if path.with_extension("expected").exists() {
            let src = std::fs::read_to_string(&path).expect("readable");
            let wasm =
                varde_cli::compile(&src).unwrap_or_else(|e| panic!("{}: {e:?}", path.display()));
            let m = decode(&wasm).expect("decodes");
            validate(&m).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            seen += 1;
        }
    }
    for (file, unit) in [
        ("01_teller.varde", "Teller"),
        ("13_capabilities.varde", "Notater"),
        ("15_blokkering.varde", "Regner"),
        ("15_blokkering.varde", "Primtall"),
        ("16_tjeneste.varde", "Lager"),
        ("17_komponenter.varde", "Gjøremål"),
    ] {
        let src = std::fs::read_to_string(examples.join(file)).expect("readable");
        let wasm = varde_cli::compile_unit(&src, Some(unit))
            .unwrap_or_else(|e| panic!("{file} {unit}: {e:?}"));
        let m = decode(&wasm).expect("decodes");
        validate(&m).unwrap_or_else(|e| panic!("{file} {unit}: {e}"));
        seen += 1;
    }
    assert!(seen >= 55, "only {seen} modules validated");
}
