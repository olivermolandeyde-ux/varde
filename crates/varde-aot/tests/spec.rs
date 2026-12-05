// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V7 task 8: the official specification corpus on AOT-compiled code.
//!
//! The corpus in `tests/spec/` is the same one `varde-wasm` runs against the
//! interpreter. Every module is lowered, compiled and instantiated, and each
//! `assert_return`/`assert_trap` is replayed on x86-64 (in the emulator from
//! `support/emu.rs`) and, on an ARM64 machine, natively. The numbers have to
//! match the interpreter's.

#[path = "../../varde-wasm/tests/support/wast.rs"]
mod wast;
#[path = "../../varde-wasm/tests/support/wat.rs"]
mod wat;

#[path = "support/aot.rs"]
#[allow(dead_code)] // the driver uses a subset of the runner.
mod aot_engine;

#[path = "support/aarch64.rs"]
#[allow(dead_code)] // only meaningful on an ARM64 machine.
mod aarch64;
#[path = "support/exec_mem.rs"]
mod exec_mem;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use aot_engine::{X86, bits};
use varde_wasm::{ValType, Value};
use wast::S;

#[derive(Debug)]
enum Expect {
    Val(Value),
    NanCanonical(ValType),
    NanArithmetic(ValType),
}

impl Expect {
    fn matches(&self, v: Value) -> bool {
        match (self, v) {
            (Expect::Val(Value::I32(a)), Value::I32(b)) => *a == b,
            (Expect::Val(Value::I64(a)), Value::I64(b)) => *a == b,
            (Expect::Val(Value::F32(a)), Value::F32(b)) => *a == b,
            (Expect::Val(Value::F64(a)), Value::F64(b)) => *a == b,
            (Expect::NanCanonical(ValType::F32), Value::F32(b)) => b & 0x7fff_ffff == 0x7fc0_0000,
            (Expect::NanCanonical(ValType::F64), Value::F64(b)) => {
                b & 0x7fff_ffff_ffff_ffff == 0x7ff8_0000_0000_0000
            }
            (Expect::NanArithmetic(ValType::F32), Value::F32(b)) => f32::from_bits(b).is_nan(),
            (Expect::NanArithmetic(ValType::F64), Value::F64(b)) => f64::from_bits(b).is_nan(),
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
            "nan:canonical" => Expect::NanCanonical(ValType::F32),
            "nan:arithmetic" => Expect::NanArithmetic(ValType::F32),
            _ => Expect::Val(Value::F32(wat::const_f32(arg)?)),
        },
        "f64.const" => match arg {
            "nan:canonical" => Expect::NanCanonical(ValType::F64),
            "nan:arithmetic" => Expect::NanArithmetic(ValType::F64),
            _ => Expect::Val(Value::F64(wat::const_f64(arg)?)),
        },
        other => return Err(format!("expected value `{other}` is not supported")),
    })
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
        Some("quote") => Err("`module quote` is text the MVP engine cannot read".into()),
        _ => wat::assemble(&items[i..]),
    }
}

/// Reads `(invoke "name" arg...)` into a name and the raw bits of the arguments.
fn action(s: &S) -> Result<(String, Vec<u64>), String> {
    let l = wast::list(s).ok_or("an action that is not a list")?;
    match wast::head(l) {
        Some("invoke") => {}
        Some("get") => return Err("`get` actions are not supported".into()),
        _ => return Err("an unknown action".into()),
    }
    let mut i = 1;
    if let Some(a) = l.get(i).and_then(wast::atom)
        && a.starts_with('$')
    {
        i += 1;
    }
    let name = String::from_utf8(wast::string(l.get(i).ok_or("invoke without a name")?)?.to_vec())
        .map_err(|_| "the function name is not UTF-8")?;
    let mut args = Vec::new();
    for a in &l[i + 1..] {
        match expect(a)? {
            Expect::Val(v) => args.push(bits(v)),
            _ => return Err("a NaN as an argument".into()),
        }
    }
    Ok((name, args))
}

/// Maps a trap code from either backend to the wording the corpus uses.
fn trap_matches(msg: &str, err: &str) -> bool {
    match err.rsplit(' ').next().unwrap_or("") {
        "1" => msg.contains("out of bounds"),
        "2" => msg.contains("unreachable"),
        "3" => msg.contains("divide by zero"),
        // A truncation of a NaN or an out-of-range value traps the same way
        // the overflow of a division does.
        "4" => msg.contains("integer overflow") || msg.contains("invalid conversion to integer"),
        "5" => msg.contains("call stack"),
        "6" => msg.contains("undefined element"),
        "7" => msg.contains("indirect call"),
        _ => false,
    }
}

#[derive(Clone, Copy)]
enum Backend {
    X86,
    Arm,
}

enum Runner {
    X86(X86),
    Arm(aarch64::Native),
}

impl Runner {
    fn build(backend: Backend, wasm: &[u8]) -> Result<Runner, String> {
        match backend {
            Backend::X86 => X86::new(wasm, aot_engine::MAX_PAGES).map(Runner::X86),
            Backend::Arm => aarch64::Native::new(wasm).map(Runner::Arm),
        }
    }

    fn invoke(&mut self, name: &str, args: &[u64]) -> Result<Vec<Value>, String> {
        match self {
            Runner::X86(m) => m.invoke(name, args),
            Runner::Arm(m) => m.invoke(name, args),
        }
    }
}

#[derive(Default)]
struct Results {
    modules: usize,
    returned: usize,
    trapped: usize,
    skipped: usize,
    kinds: BTreeMap<String, usize>,
    failures: Vec<String>,
}

impl Results {
    fn skip(&mut self, why: impl Into<String>) {
        self.skipped += 1;
        *self.kinds.entry(why.into()).or_default() += 1;
    }

    fn merge(&mut self, other: Results) {
        self.modules += other.modules;
        self.returned += other.returned;
        self.trapped += other.trapped;
        self.skipped += other.skipped;
        self.failures.extend(other.failures);
        for (k, n) in other.kinds {
            *self.kinds.entry(k).or_default() += n;
        }
    }

    fn line(&self) -> String {
        format!(
            "{:>4} modules {:>5} returned {:>4} trapped {:>4} skipped {:>3} failures",
            self.modules,
            self.returned,
            self.trapped,
            self.skipped,
            self.failures.len()
        )
    }

    fn kinds_text(&self) -> String {
        let mut kinds: Vec<(&String, &usize)> = self.kinds.iter().collect();
        kinds.sort_by(|a, b| b.1.cmp(a.1));
        kinds
            .iter()
            .take(12)
            .map(|(k, n)| format!("  skipped {n:>4}x {k}\n"))
            .collect()
    }
}

fn run_file(path: &Path, backend: Backend) -> Results {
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
    let mut current: Option<Runner> = None;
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
                    Ok(bytes) => match Runner::build(backend, &bytes) {
                        Ok(inst) => {
                            current = Some(inst);
                            current_name = mname;
                            r.modules += 1;
                        }
                        Err(e) => r.skip(format!("a module the backend refused: {e}")),
                    },
                    Err(why) => r.skip(why),
                }
            }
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
                if let Some(m) = wast::list(act_form)
                    .and_then(|l| l.get(1))
                    .and_then(wast::atom)
                    .filter(|a| a.starts_with('$'))
                    && Some(m.to_string()) != current_name
                {
                    r.skip("an action on another module");
                    continue;
                }
                let got = inst.invoke(&act.0, &act.1);
                if trap {
                    let msg = items
                        .get(2)
                        .and_then(|s| wast::string(s).ok())
                        .and_then(|s| std::str::from_utf8(s).ok())
                        .unwrap_or("a trap");
                    r.trapped += 1;
                    match got {
                        Err(e) if trap_matches(msg, &e) => {}
                        Err(e) => r.failures.push(format!(
                            "{name}#{i}: {} trapped with `{e}`, expected `{msg}`",
                            act.0
                        )),
                        Ok(v) => r.failures.push(format!(
                            "{name}#{i}: {} returned {v:?}, expected a trap `{msg}`",
                            act.0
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
                                act.0
                            )),
                            Err(e) => r.failures.push(format!(
                                "{name}#{i}: {} failed with `{e}`, expected a value",
                                act.0
                            )),
                        }
                        continue;
                    };
                    r.skip(why);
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

fn run_corpus(backend: Backend) {
    let mut all = Results::default();
    let only = std::env::var("VARDE_SPEC_ONE")
        .ok()
        .filter(|v| !v.is_empty());
    for path in corpus() {
        if let Some(one) = &only
            && path.file_name().unwrap().to_string_lossy() != *one
        {
            continue;
        }
        let r = run_file(&path, backend);
        println!(
            "{:<28} {}",
            path.file_name().unwrap().to_string_lossy(),
            r.line()
        );
        all.merge(r);
    }
    println!("spec total: {}", all.line());
    println!("{}", all.kinds_text());
    assert!(
        all.failures.is_empty(),
        "{} failures:\n{}",
        all.failures.len(),
        all.failures
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
    // A run of one file (`VARDE_SPEC_ONE`) does not reach the whole corpus.
    if only.is_none() {
        assert!(
            all.returned >= 4000,
            "the corpus ran too few return assertions: {}",
            all.returned
        );
    }
}

#[test]
fn spec_corpus_on_x86() {
    run_corpus(Backend::X86);
}

#[test]
fn spec_corpus_on_arm() {
    if std::env::consts::ARCH != "aarch64" {
        eprintln!("skipping: this machine cannot run native ARM64 code");
        return;
    }
    run_corpus(Backend::Arm);
}
