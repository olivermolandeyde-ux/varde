// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V7 task 9: the code generator under fuzz, checked against the interpreter.
//!
//! Two independent feeds, both of which must answer exactly like
//! `varde_wasm`'s interpreter -- the same values, or a trap on both sides:
//!
//! - `fuzz_mutants_answer_like_the_interpreter` mutates the modules of the
//!   specification corpus. A mutation may be rejected at any step, but
//!   whatever gets through has to agree.
//! - `generated_programs_answer_like_the_interpreter` builds valid programs
//!   from a typed stack model, so every one of them reaches the encoder and
//!   covers the numeric opcodes densely.
//!
//! Nothing here may crash or hang. The crash side is `emu`'s
//! `fuzz_mutants_never_crash_the_generated_code`.

#[path = "../../varde-wasm/tests/support/wast.rs"]
mod wast;
#[path = "../../varde-wasm/tests/support/wat.rs"]
mod wat;

#[path = "support/aot.rs"]
#[allow(dead_code)] // the fuzzer uses a subset of the emulator.
mod aot_engine;

use std::path::{Path, PathBuf};

use aot_engine::{X86, bits};
use varde_wasm::{Body, ExternKind, Instance, Instr, NoHost, Trap, ValType, Value};
use wast::S;

/// Fuel per call. Low on purpose: a mutated module may loop forever, and the
/// interpreter has to stop long before the emulator's budget is spent.
const FUEL: u64 = 200_000;
/// Mutations per seed, and the most exports called on one mutant. Most single
/// edits still validate, while four at once almost never do, so the fuzzer
/// edits little and often.
const PER_SEED: usize = 24;
const EXPORTS: usize = 2;
/// The fuzz runner never grows memory, so modules that ask to are skipped:
/// the interpreter would grow and the two engines would disagree about the
/// answer, which says nothing about code generation.
const RESERVE: usize = 0;

/// A deterministic generator, so a failure can be replayed.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

fn corpus() -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/spec");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .expect("tests/spec exists")
        .map(|e| e.expect("entry").path())
        .filter(|p| p.extension().is_some_and(|e| e == "wast"))
        .collect();
    files.sort();
    files
}

fn module_of(form: &S) -> Result<Vec<u8>, String> {
    let items = wast::list(form).ok_or("a module that is not a list")?;
    if wast::head(items) != Some("module") {
        return Err("not a module".into());
    }
    let mut i = 1;
    if let Some(a) = items.get(i).and_then(wast::atom)
        && a.starts_with('$')
    {
        i += 1;
    }
    match items.get(i).and_then(wast::atom) {
        Some("binary") => {
            let mut bytes = Vec::new();
            for item in &items[i + 1..] {
                match item {
                    S::Str(s) => bytes.extend_from_slice(s),
                    _ => return Err("a binary module with a part that is not a string".into()),
                }
            }
            Ok(bytes)
        }
        Some("quote") => Err("`module quote` is text the engine cannot read".into()),
        _ => wat::assemble(&items[i..]),
    }
}

/// Every module the corpus happens to spell out, once each.
fn seeds() -> Vec<(String, Vec<u8>)> {
    let mut out: Vec<(String, Vec<u8>)> = Vec::new();
    for path in corpus() {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let Ok(src) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(forms) = wast::lex(&src).and_then(|t| wast::parse(&t)) else {
            continue;
        };
        for (i, form) in forms.iter().enumerate() {
            let S::List(items) = form else { continue };
            if items.first().and_then(wast::atom) != Some("module") {
                continue;
            }
            if let Ok(bytes) = module_of(form) {
                out.push((format!("{name}#{i}"), bytes));
            }
        }
    }
    out
}

/// A sample argument of each type: small numbers, so a mutated loop still ends
/// inside the fuel budget more often than not.
fn sample(t: ValType) -> Value {
    match t {
        ValType::I32 => Value::i32(1),
        ValType::I64 => Value::i64(-2),
        ValType::F32 => Value::f32(1.5),
        ValType::F64 => Value::f64(2.5),
    }
}

/// NaNs compare equal: the two engines may pick different payloads for a
/// computed NaN, and that is not a disagreement about the answer.
fn same(a: Value, b: Value) -> bool {
    match (a, b) {
        (Value::I32(x), Value::I32(y)) => x == y,
        (Value::I64(x), Value::I64(y)) => x == y,
        (Value::F32(x), Value::F32(y)) => {
            x == y || (f32::from_bits(x).is_nan() && f32::from_bits(y).is_nan())
        }
        (Value::F64(x), Value::F64(y)) => {
            x == y || (f64::from_bits(x).is_nan() && f64::from_bits(y).is_nan())
        }
        _ => false,
    }
}

/// The byte range of the code section. A mutation inside it keeps the types,
/// the exports and the rest of the framing intact, so it reaches lowering and
/// encoding far more often than an edit anywhere in the file does.
fn code_range(bytes: &[u8]) -> Option<(usize, usize)> {
    let mut i = 8;
    while i < bytes.len() {
        let id = bytes[i];
        i += 1;
        let mut size = 0usize;
        let mut shift = 0;
        loop {
            let b = *bytes.get(i)?;
            i += 1;
            size |= ((b & 0x7f) as usize) << shift;
            if b & 0x80 == 0 {
                break;
            }
            shift += 7;
            if shift > 32 {
                return None;
            }
        }
        let start = i;
        let end = start.checked_add(size)?;
        if end > bytes.len() {
            return None;
        }
        if id == 10 {
            return Some((start, end));
        }
        i = end;
    }
    None
}

// The stack shapes the generator feeds to opcodes. `select` puts the
// condition last, so its shape ends in `I32`.
const I: &[ValType] = &[ValType::I32];
const II: &[ValType] = &[ValType::I32, ValType::I32];
const L: &[ValType] = &[ValType::I64];
const LL: &[ValType] = &[ValType::I64, ValType::I64];
const F: &[ValType] = &[ValType::F32];
const FF: &[ValType] = &[ValType::F32, ValType::F32];
const D: &[ValType] = &[ValType::F64];
const DD: &[ValType] = &[ValType::F64, ValType::F64];
const III: &[ValType] = &[ValType::I32, ValType::I32, ValType::I32];
const LLI: &[ValType] = &[ValType::I64, ValType::I64, ValType::I32];
const FFI: &[ValType] = &[ValType::F32, ValType::F32, ValType::I32];
const DDI: &[ValType] = &[ValType::F64, ValType::F64, ValType::I32];

/// Every single-byte numeric opcode with the stack it expects and the value it
/// leaves, which is what the generator needs to stay well typed.
fn numeric_ops() -> Vec<(u8, &'static [ValType], Option<ValType>)> {
    let mut out: Vec<(u8, &'static [ValType], Option<ValType>)> = Vec::new();
    out.push((0x45, I, Some(ValType::I32))); // i32.eqz
    for op in 0x46..=0x4F {
        out.push((op, II, Some(ValType::I32)));
    }
    for op in 0x67..=0x69 {
        out.push((op, I, Some(ValType::I32))); // clz, ctz, popcnt
    }
    for op in 0x6A..=0x78 {
        out.push((op, II, Some(ValType::I32)));
    }
    out.push((0x50, L, Some(ValType::I32))); // i64.eqz
    for op in 0x51..=0x5A {
        out.push((op, LL, Some(ValType::I32)));
    }
    for op in 0x79..=0x7B {
        out.push((op, L, Some(ValType::I64)));
    }
    for op in 0x7C..=0x8A {
        out.push((op, LL, Some(ValType::I64)));
    }
    for op in 0x5B..=0x60 {
        out.push((op, FF, Some(ValType::I32)));
    }
    for op in 0x8B..=0x91 {
        out.push((op, F, Some(ValType::F32)));
    }
    for op in 0x92..=0x98 {
        out.push((op, FF, Some(ValType::F32)));
    }
    for op in 0x61..=0x66 {
        out.push((op, DD, Some(ValType::I32)));
    }
    for op in 0x99..=0x9F {
        out.push((op, D, Some(ValType::F64)));
    }
    for op in 0xA0..=0xA6 {
        out.push((op, DD, Some(ValType::F64)));
    }
    for (op, from) in [
        (0xA7, L),
        (0xA8, F),
        (0xA9, F),
        (0xAA, D),
        (0xAB, D),
        (0xBC, F), // i32.reinterpret_f32
    ] {
        out.push((op, from, Some(ValType::I32)));
    }
    for (op, from) in [
        (0xAC, I),
        (0xAD, I),
        (0xAE, F),
        (0xAF, F),
        (0xB0, D),
        (0xB1, D),
        (0xBD, D), // i64.reinterpret_f64
    ] {
        out.push((op, from, Some(ValType::I64)));
    }
    for (op, from) in [
        (0xB2, I),
        (0xB3, I),
        (0xB4, L),
        (0xB5, L),
        (0xB6, D),
        (0xBE, I), // f32.reinterpret_i32
    ] {
        out.push((op, from, Some(ValType::F32)));
    }
    for (op, from) in [
        (0xB7, I),
        (0xB8, I),
        (0xB9, L),
        (0xBA, L),
        (0xBB, F),
        (0xBF, L), // f64.reinterpret_i64
    ] {
        out.push((op, from, Some(ValType::F64)));
    }
    for op in 0xC0..=0xC1 {
        out.push((op, I, Some(ValType::I32)));
    }
    for op in 0xC2..=0xC3 {
        out.push((op, L, Some(ValType::I64)));
    }
    for (shape, ty) in [
        (III, ValType::I32),
        (LLI, ValType::I64),
        (FFI, ValType::F32),
        (DDI, ValType::F64),
    ] {
        out.push((0x1B, shape, Some(ty))); // select
    }
    out
}

fn pick_type(rng: &mut Rng) -> ValType {
    [ValType::I32, ValType::I64, ValType::F32, ValType::F64][rng.below(4)]
}

fn uleb(mut v: usize, out: &mut Vec<u8>) {
    loop {
        let byte = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

fn sleb(mut v: i64, out: &mut Vec<u8>) {
    loop {
        let byte = (v & 0x7f) as u8;
        v >>= 7;
        let negative = byte & 0x40 != 0;
        if (v == 0 && !negative) || (v == -1 && negative) {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

fn push_const(body: &mut Vec<u8>, stack: &mut Vec<ValType>, t: ValType, rng: &mut Rng) {
    match t {
        ValType::I32 => {
            const VALUES: [i32; 10] = [0, 1, -1, 2, 7, 31, 32, 63, i32::MIN, i32::MAX];
            body.push(0x41);
            sleb(VALUES[rng.below(VALUES.len())] as i64, body);
        }
        ValType::I64 => {
            const VALUES: [i64; 8] = [0, 1, -1, 2, 33, 64, i64::MIN, i64::MAX];
            body.push(0x42);
            sleb(VALUES[rng.below(VALUES.len())], body);
        }
        ValType::F32 => {
            const BITS: [u32; 7] = [
                0x0000_0000,
                0x8000_0000,
                0x3FC0_0000,
                0x4049_0FDB,
                0x7F80_0000,
                0x7FC0_0000,
                0x0080_0000,
            ];
            body.push(0x43);
            body.extend_from_slice(&BITS[rng.below(BITS.len())].to_le_bytes());
        }
        ValType::F64 => {
            const BITS: [u64; 7] = [
                0,
                0x8000_0000_0000_0000,
                0x3FF8_0000_0000_0000,
                0x4009_21FB_5444_2D18,
                0x7FF0_0000_0000_0000,
                0x7FF8_0000_0000_0000,
                0x0010_0000_0000_0000,
            ];
            body.push(0x44);
            body.extend_from_slice(&BITS[rng.below(BITS.len())].to_le_bytes());
        }
    }
    stack.push(t);
}

fn section(out: &mut Vec<u8>, id: u8, payload: &[u8]) {
    out.push(id);
    uleb(payload.len(), out);
    out.extend_from_slice(payload);
}

fn valtype(t: ValType) -> u8 {
    match t {
        ValType::I32 => 0x7f,
        ValType::I64 => 0x7e,
        ValType::F32 => 0x7d,
        ValType::F64 => 0x7c,
    }
}

/// Wraps a function body in a module that exports it as `f`, so both engines
/// can call it by name.
fn module_with_body(body: &[u8], result: ValType) -> Vec<u8> {
    let mut module = vec![0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00];
    section(&mut module, 1, &[0x01, 0x60, 0x00, 0x01, valtype(result)]);
    section(&mut module, 3, &[0x01, 0x00]);
    section(&mut module, 7, &[0x01, 0x01, b'f', 0x00, 0x00]);
    let mut code = vec![0x01];
    uleb(body.len(), &mut code);
    code.extend_from_slice(body);
    section(&mut module, 10, &code);
    module
}

/// A well-typed stack program: a value of the result type, then six to
/// twenty-three opcodes, then enough drops to leave exactly one value.
fn generate(
    rng: &mut Rng,
    ops: &[(u8, &'static [ValType], Option<ValType>)],
) -> (Vec<u8>, ValType) {
    let result = pick_type(rng);
    let mut body = vec![0x00]; // no local groups
    let mut stack: Vec<ValType> = Vec::new();
    push_const(&mut body, &mut stack, result, rng);
    for _ in 0..6 + rng.below(18) {
        let mut fits: Vec<usize> = Vec::new();
        for (i, (_, params, _)) in ops.iter().enumerate() {
            if params.len() <= stack.len() && &stack[stack.len() - params.len()..] == *params {
                fits.push(i);
            }
        }
        if fits.is_empty() || rng.below(4) == 0 {
            let t = pick_type(rng);
            push_const(&mut body, &mut stack, t, rng);
            continue;
        }
        let (op, params, out) = ops[fits[rng.below(fits.len())]];
        stack.truncate(stack.len() - params.len());
        body.push(op);
        if let Some(t) = out {
            stack.push(t);
        }
    }
    // `drop` everything left, so the body ends with exactly its result.
    body.extend(std::iter::repeat_n(0x1A, stack.len()));
    push_const(&mut body, &mut stack, result, rng);
    body.push(0x0B);
    (body, result)
}

fn grows(module: &varde_wasm::Module<'_>) -> bool {
    module
        .codes
        .iter()
        .any(|b: &Body| b.instrs.contains(&Instr::MemoryGrow))
}

#[test]
fn generated_programs_answer_like_the_interpreter() {
    let mut rng = Rng(0x0123_4567_89ab_cdef);
    let ops = numeric_ops();
    let (mut made, mut agreed, mut trapped, mut rejected) = (0, 0, 0, 0);
    let mut failures: Vec<String> = Vec::new();
    for i in 0..400 {
        let (body, result) = generate(&mut rng, &ops);
        let bytes = module_with_body(&body, result);
        let Ok(mut aot) = X86::new(&bytes, RESERVE) else {
            rejected += 1;
            continue;
        };
        let Ok(mut interp) = Instance::load(&bytes, FUEL) else {
            rejected += 1;
            continue;
        };
        made += 1;
        interp.set_fuel(FUEL);
        let want = interp.invoke(&mut NoHost, "f", &[]);
        let got = aot.invoke("f", &[]);
        let replay = format!("program {i} ({body:02x?})");
        match (want, got) {
            (Ok(w), Ok(g)) if w.len() == g.len() && w.iter().zip(&g).all(|(a, b)| same(*a, *b)) => {
                agreed += 1;
            }
            (Err(_), Err(e)) if e.starts_with("trap ") => trapped += 1,
            (Ok(w), Ok(g)) => {
                failures.push(format!("{replay}: answered {g:?}, the interpreter {w:?}"))
            }
            (Ok(want), Err(e)) => failures.push(format!(
                "{replay}: failed with `{e}`, the interpreter gave {want:?}"
            )),
            (Err(t), Ok(g)) => failures.push(format!(
                "{replay}: answered {g:?}, the interpreter trapped with {t:?}"
            )),
            (Err(t), Err(e)) => failures.push(format!(
                "{replay}: failed with `{e}`, the interpreter trapped with {t:?}"
            )),
        }
    }
    println!(
        "generated: {made} programs, {agreed} agreed, {trapped} trapped on both, {rejected} rejected"
    );
    assert_eq!(
        rejected, 0,
        "the generator made a module the engines refused"
    );
    assert!(
        agreed + trapped >= 350,
        "too few generated programs reached a verdict: {agreed} values, {trapped} traps"
    );
    assert!(
        failures.is_empty(),
        "{} disagreements:\n{}",
        failures.len(),
        failures
            .iter()
            .take(20)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn fuzz_mutants_answer_like_the_interpreter() {
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    let (mut mutants, mut compiled, mut compared, mut trapped, mut gave_up, mut skipped) =
        (0, 0, 0, 0, 0, 0);
    let mut failures: Vec<String> = Vec::new();
    let seeds = seeds();
    assert!(!seeds.is_empty(), "the corpus offered no seed modules");
    for (name, wasm) in &seeds {
        for _ in 0..PER_SEED {
            mutants += 1;
            let mut bytes = wasm.clone();
            // Three edits in four stay inside the code, where the encoder is;
            // the rest of the file gets hit now and then for breadth.
            let (lo, hi) = match code_range(&bytes) {
                Some(range) if rng.below(4) != 0 => range,
                _ => (0, bytes.len()),
            };
            for _ in 0..1 + rng.below(2) {
                let hi = hi.min(bytes.len());
                if hi <= lo {
                    break;
                }
                let at = lo + rng.below(hi - lo);
                match rng.below(if lo == 0 { 3 } else { 2 }) {
                    0 => bytes[at] ^= 1 << rng.below(8),
                    1 => bytes[at] = rng.below(256) as u8,
                    _ => bytes.truncate(at.max(1)),
                }
            }
            let Ok(module) = varde_wasm::decode(&bytes) else {
                skipped += 1;
                continue;
            };
            if varde_wasm::validate(&module).is_err() {
                skipped += 1;
                continue;
            }
            if !module.imports.is_empty() || module.start.is_some() || grows(&module) {
                skipped += 1;
                continue;
            }
            let Ok(mut aot) = X86::new(&bytes, RESERVE) else {
                skipped += 1;
                continue;
            };
            let Ok(mut interp) = Instance::load(&bytes, FUEL) else {
                skipped += 1;
                continue;
            };
            compiled += 1;
            let exports: Vec<(String, u32)> = aot
                .module
                .exports
                .iter()
                .filter(|e| matches!(e.kind, ExternKind::Func))
                .take(EXPORTS)
                .map(|e| (e.name.to_string(), e.index))
                .collect();
            for (export, index) in exports {
                let ty = &aot.module.types[aot.module.funcs[index as usize] as usize];
                if ty.results.len() > 1 || ty.params.len() > 4 {
                    continue;
                }
                let args: Vec<Value> = ty.params.iter().map(|t| sample(*t)).collect();
                let raw: Vec<u64> = args.iter().map(|v| bits(*v)).collect();
                interp.set_fuel(FUEL);
                let want = interp.invoke(&mut NoHost, &export, &args);
                // A runaway is skipped before the emulator spends its much
                // larger budget on it.
                if matches!(want, Err(Trap::OutOfFuel)) {
                    gave_up += 1;
                    continue;
                }
                let got = aot.invoke(&export, &raw);
                match (want, got) {
                    (Ok(w), Ok(g))
                        if w.len() == g.len() && w.iter().zip(&g).all(|(a, b)| same(*a, *b)) =>
                    {
                        compared += 1;
                    }
                    (Ok(w), Ok(g)) => failures.push(format!(
                        "{name}: {export} answered {g:?}, the interpreter {w:?}"
                    )),
                    (Err(_), Err(e)) if e.starts_with("trap ") => trapped += 1,
                    (Ok(want), Err(e)) => failures.push(format!(
                        "{name}: {export} failed with `{e}`, the interpreter gave {want:?}"
                    )),
                    (Err(t), Ok(got)) => failures.push(format!(
                        "{name}: {export} answered {got:?}, the interpreter trapped with {t:?}"
                    )),
                    (Err(t), Err(e)) => failures.push(format!(
                        "{name}: {export} failed with `{e}`, the interpreter trapped with {t:?}"
                    )),
                }
            }
        }
    }
    println!(
        "fuzz: {mutants} mutants of {} seeds, {compiled} compiled, {compared} agreed, \
         {trapped} trapped on both, {gave_up} gave up on fuel, {skipped} skipped",
        seeds.len()
    );
    assert!(compiled > 0, "no mutant got through lowering and encoding");
    assert!(
        compared + trapped >= 100,
        "too few calls reached a verdict: {compared} values, {trapped} traps"
    );
    assert!(
        failures.is_empty(),
        "{} disagreements:\n{}",
        failures.len(),
        failures
            .iter()
            .take(20)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
