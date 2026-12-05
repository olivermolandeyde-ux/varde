// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! The official WebAssembly specification tests, read and assembled by our
//! own code (no third-party parser). The corpus in `tests/spec/` comes from
//! `WebAssembly/spec/test/core` (Apache-2.0, see `tests/spec/LICENSE.spec`).
//!
//! Binary modules are decoded as they are; text modules go through the small
//! WAT assembler in `support/wat.rs`. `assert_malformed` must make the decoder
//! fail, `assert_invalid` the validator, `assert_return` must produce the
//! written values and `assert_trap` the written trap. Constructs from after
//! the MVP (imports, tables, reference types, SIMD, `module quote`) are counted
//! as skipped, never as failures.

#[path = "support/wast.rs"]
mod wast;
#[path = "support/wat.rs"]
mod wat;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use varde_wasm::{Instance, LoadError, NoHost, Trap, Value, decode, validate};
use wast::S;

const FUEL: u64 = 100_000_000;

#[derive(Default)]
struct Results {
    malformed: usize,
    invalid: usize,
    modules: usize,
    returned: usize,
    trapped: usize,
    skipped: usize,
    /// Modules the MVP engine refuses because they use a feature from after
    /// the MVP (reference types, SIMD); counted, not run.
    unsupported: usize,
    failures: Vec<String>,
    skips: BTreeMap<String, usize>,
}

impl Results {
    fn skip(&mut self, why: impl Into<String>) {
        self.skipped += 1;
        *self.skips.entry(why.into()).or_default() += 1;
    }

    fn merge(&mut self, other: Results) {
        self.malformed += other.malformed;
        self.invalid += other.invalid;
        self.modules += other.modules;
        self.returned += other.returned;
        self.trapped += other.trapped;
        self.skipped += other.skipped;
        self.unsupported += other.unsupported;
        self.failures.extend(other.failures);
        for (why, n) in other.skips {
            *self.skips.entry(why).or_default() += n;
        }
    }
}

fn unsupported(e: &varde_wasm::Error) -> bool {
    use varde_wasm::ErrorKind as K;
    match e.kind {
        K::UnsupportedElement(_)
        | K::UnsupportedData(_)
        | K::UnsupportedTable(_)
        | K::UnsupportedSection(_)
        | K::UnsupportedOpcode(_)
        | K::UnsupportedBlockType(_) => true,
        // v128, funcref/externref and the reference-types abbreviations.
        K::BadValType(0x7b | 0x70 | 0x6f | 0x6e | 0x64 | 0x63) => true,
        _ => false,
    }
}

/// The bytes of a `(module …)` form: binary as written, or assembled from text.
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
        Some("quote") => Err("`module quote` is text the MVP engine cannot read".into()),
        _ => wat::assemble(&items[i..]),
    }
}

#[derive(Debug)]
enum Expect {
    Val(Value),
    NanCanonical(wat::Ty),
    NanArithmetic(wat::Ty),
}

impl Expect {
    fn matches(&self, v: Value) -> bool {
        match (self, v) {
            (Expect::Val(Value::I32(a)), Value::I32(b)) => *a == b,
            (Expect::Val(Value::I64(a)), Value::I64(b)) => *a == b,
            (Expect::Val(Value::F32(a)), Value::F32(b)) => *a == b,
            (Expect::Val(Value::F64(a)), Value::F64(b)) => *a == b,
            (Expect::NanCanonical(wat::Ty::F32), Value::F32(b)) => b & 0x7fff_ffff == 0x7fc0_0000,
            (Expect::NanCanonical(wat::Ty::F64), Value::F64(b)) => {
                b & 0x7fff_ffff_ffff_ffff == 0x7ff8_0000_0000_0000
            }
            (Expect::NanArithmetic(wat::Ty::F32), Value::F32(b)) => f32::from_bits(b).is_nan(),
            (Expect::NanArithmetic(wat::Ty::F64), Value::F64(b)) => f64::from_bits(b).is_nan(),
            _ => false,
        }
    }
}

fn expect(s: &S) -> Result<Expect, String> {
    let l = wast::list(s).ok_or("an expected value that is not a constant")?;
    let op = wast::head(l).ok_or("an empty expected value")?.to_string();
    let arg = l
        .get(1)
        .and_then(wast::atom)
        .ok_or("a constant without a value")?;
    Ok(match op.as_str() {
        "i32.const" => Expect::Val(Value::I32(wat::parse_i32(arg)?)),
        "i64.const" => Expect::Val(Value::I64(wat::parse_i64(arg)?)),
        "f32.const" => match arg {
            "nan:canonical" => Expect::NanCanonical(wat::Ty::F32),
            "nan:arithmetic" => Expect::NanArithmetic(wat::Ty::F32),
            _ => Expect::Val(Value::F32(wat::const_f32(arg)?)),
        },
        "f64.const" => match arg {
            "nan:canonical" => Expect::NanCanonical(wat::Ty::F64),
            "nan:arithmetic" => Expect::NanArithmetic(wat::Ty::F64),
            _ => Expect::Val(Value::F64(wat::const_f64(arg)?)),
        },
        other => return Err(format!("expected value `{other}` is not supported")),
    })
}

struct Action {
    module: Option<String>,
    func: String,
    args: Vec<Value>,
}

fn action(s: &S) -> Result<Action, String> {
    let l = wast::list(s).ok_or("an action that is not a list")?;
    match wast::head(l) {
        Some("invoke") => {}
        Some("get") => return Err("`get` actions are not supported".into()),
        _ => return Err("an unknown action".into()),
    }
    let mut i = 1;
    let mut module = None;
    if let Some(a) = l.get(i).and_then(wast::atom)
        && a.starts_with('$')
    {
        module = Some(a.to_string());
        i += 1;
    }
    let name = String::from_utf8(wast::string(l.get(i).ok_or("invoke without a name")?)?.to_vec())
        .map_err(|_| "the function name is not UTF-8")?;
    let mut args = Vec::new();
    for a in &l[i + 1..] {
        match expect(a)? {
            Expect::Val(v) => args.push(v),
            _ => return Err("a NaN as an argument".into()),
        }
    }
    Ok(Action {
        module,
        func: name,
        args,
    })
}

fn trap_matches(msg: &str, t: &Trap) -> bool {
    match t {
        Trap::DivideByZero => msg.contains("divide by zero"),
        Trap::IntegerOverflow => msg.contains("integer overflow"),
        Trap::InvalidConversion => msg.contains("invalid conversion"),
        Trap::OutOfBounds => msg.contains("out of bounds"),
        Trap::Unreachable => msg.contains("unreachable"),
        Trap::InvalidTableIndex => msg.contains("undefined element"),
        Trap::UninitializedElement => msg.contains("uninitialized element"),
        Trap::IndirectTypeMismatch => msg.contains("indirect call"),
        Trap::CallStackExhausted => msg.contains("call stack"),
        _ => false,
    }
}

fn run_file(path: &Path) -> Results {
    let mut r = Results::default();
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let src = std::fs::read_to_string(path).expect("readable .wast");
    let forms = match wast::lex(&src).and_then(|t| wast::parse(&t)) {
        Ok(f) => f,
        Err(e) => {
            r.failures
                .push(format!("{name}: cannot read the file: {e}"));
            return r;
        }
    };
    let mut current: Option<Instance<'static>> = None;
    let mut current_name: Option<String> = None;
    for (i, form) in forms.iter().enumerate() {
        let S::List(items) = form else {
            r.skipped += 1;
            continue;
        };
        let Some(head) = items.first().and_then(wast::atom) else {
            r.skipped += 1;
            continue;
        };
        match head {
            "module" => {
                current = None;
                current_name = None;
                let mname = items
                    .get(1)
                    .and_then(wast::atom)
                    .filter(|a| a.starts_with('$'))
                    .map(|a| a.to_string());
                match module_of(form) {
                    Ok(bytes) => {
                        let bytes: &'static [u8] = Box::leak(bytes.into_boxed_slice());
                        match Instance::load(bytes, FUEL) {
                            Ok(inst) => {
                                current = Some(inst);
                                current_name = mname;
                                r.modules += 1;
                            }
                            Err(LoadError::Decode(e)) if unsupported(&e) => {
                                r.unsupported += 1;
                                r.skip(format!("a module from after the MVP: {e}"));
                            }
                            Err(e) => r.failures.push(format!("{name}#{i}: module rejected: {e}")),
                        }
                    }
                    Err(why) => r.skip(why),
                }
            }
            "assert_malformed" => match items.get(1).and_then(|m| module_of(m).ok()) {
                Some(bytes) => {
                    r.malformed += 1;
                    if decode(&bytes).is_ok() {
                        r.failures
                            .push(format!("{name}#{i}: malformed module was accepted"));
                    }
                }
                None => r.skip("a malformed text module (not assembled)"),
            },
            "assert_invalid" => match items.get(1) {
                Some(m) => match module_of(m) {
                    Ok(bytes) => match decode(&bytes) {
                        Err(e) if unsupported(&e) => {
                            r.unsupported += 1;
                            r.skip(format!("an invalid module from after the MVP: {e}"));
                        }
                        Err(e) => r.failures.push(format!(
                            "{name}#{i}: invalid module failed to decode: {e:?}"
                        )),
                        Ok(m) => {
                            r.invalid += 1;
                            if validate(&m).is_ok() {
                                r.failures
                                    .push(format!("{name}#{i}: invalid module was accepted"));
                            }
                        }
                    },
                    Err(why) => r.skip(why),
                },
                None => r.skipped += 1,
            },
            "assert_return" | "assert_trap" => {
                let trap = head == "assert_trap";
                let Some(act_form) = items.get(1) else {
                    r.skipped += 1;
                    continue;
                };
                if wast::list(act_form).and_then(wast::head) == Some("module") {
                    r.skip("assert_trap on a module (the start function)");
                    continue;
                }
                let Some(inst) = current.as_mut() else {
                    r.skip("a return/trap assertion without a module");
                    continue;
                };
                let act = match action(act_form) {
                    Ok(a) => a,
                    Err(why) => {
                        r.skip(why);
                        continue;
                    }
                };
                if act.module.is_some() && act.module != current_name {
                    r.skip("an action on another module");
                    continue;
                }
                inst.set_fuel(FUEL);
                let got = inst.invoke(&mut NoHost, &act.func, &act.args);
                if trap {
                    let msg = items
                        .get(2)
                        .and_then(|s| wast::string(s).ok())
                        .and_then(|s| std::str::from_utf8(s).ok())
                        .unwrap_or("a trap");
                    r.trapped += 1;
                    match got {
                        Err(t) if trap_matches(msg, &t) => {}
                        Err(t) => r.failures.push(format!(
                            "{name}#{i}: {} trapped with `{t}`, expected `{msg}`",
                            act.func
                        )),
                        Ok(v) => r.failures.push(format!(
                            "{name}#{i}: {} returned {v:?}, expected a trap `{msg}`",
                            act.func
                        )),
                    }
                } else {
                    let mut wants = Vec::new();
                    let mut why = None;
                    for e in &items[2..] {
                        match expect(e) {
                            Ok(x) => wants.push(x),
                            Err(e) => {
                                why = Some(e);
                                break;
                            }
                        }
                    }
                    let Some(why) = why else {
                        r.returned += 1;
                        match got {
                            Ok(v)
                                if v.len() == wants.len()
                                    && wants.iter().zip(&v).all(|(w, got)| w.matches(*got)) => {}
                            Ok(v) => r.failures.push(format!(
                                "{name}#{i}: {} returned {v:?}, expected {wants:?}",
                                act.func
                            )),
                            Err(t) => r.failures.push(format!(
                                "{name}#{i}: {} trapped with `{t}`, expected a value",
                                act.func
                            )),
                        }
                        continue;
                    };
                    r.skip(why);
                    continue;
                }
            }
            _ => r.skipped += 1,
        }
    }
    r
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

#[test]
fn spec_corpus() {
    let mut all = Results::default();
    let mut lines = Vec::new();
    for path in corpus() {
        let r = run_file(&path);
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        lines.push(format!(
            "{name:<28} {:>4} malformed {:>4} invalid {:>3} modules {:>5} returned {:>4} trapped {:>3} skipped {:>2} post-MVP {:>2} failures",
            r.malformed,
            r.invalid,
            r.modules,
            r.returned,
            r.trapped,
            r.skipped,
            r.unsupported,
            r.failures.len()
        ));
        all.merge(r);
    }
    for l in &lines {
        println!("{l}");
    }
    println!(
        "spec total: {} malformed, {} invalid, {} modules, {} returned, {} trapped, {} skipped ({} post-MVP)",
        all.malformed,
        all.invalid,
        all.modules,
        all.returned,
        all.trapped,
        all.skipped,
        all.unsupported
    );
    for (why, n) in &all.skips {
        println!("  skipped {n:>4}x {why}");
    }
    assert!(
        all.failures.is_empty(),
        "{} failures:\n{}",
        all.failures.len(),
        all.failures
            .iter()
            .take(60)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
    assert!(
        all.malformed >= 600,
        "the corpus ran too few malformed assertions: {}",
        all.malformed
    );
    assert!(
        all.returned >= 1000,
        "the corpus ran too few return assertions: {}",
        all.returned
    );
    assert!(
        all.trapped >= 20,
        "the corpus ran too few trap assertions: {}",
        all.trapped
    );
}
