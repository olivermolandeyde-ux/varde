// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V10.1: scaffold for the stage0 → stage1 → stage2 → stage3 bootstrap.
//!
//! Stage0 is the Rust compiler in this repository. It can compile a Varde
//! `kompilator` unit into `stage1.wasm`. The later stages are intentionally
//! not claimed: there is no Varde lexer, parser, type checker or backend
//! yet, so [`Harness::run`] refuses them with an explicit error. The final
//! byte-identical check lives here as a small, testable primitive, but no
//! test pretends that a complete chain has produced the bytes.

use std::path::{Path, PathBuf};

use varde_wasm::{Host, Instance, Memory, Trap, Value};

/// The compiler source is added in V10.2; keeping the path here makes the
/// expected layout explicit without creating a fake compiler file.
pub const COMPILER_SOURCE: &str = "compiler/main.varde";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Stage0,
    Stage1,
    Stage2,
    Stage3,
}

impl Stage {
    pub fn artifact(self) -> &'static str {
        match self {
            Stage::Stage0 => "stage0.wasm",
            Stage::Stage1 => "stage1.wasm",
            Stage::Stage2 => "stage2.wasm",
            Stage::Stage3 => "stage3.wasm",
        }
    }

    pub fn is_implemented(self) -> bool {
        self == Stage::Stage0
    }

    pub fn name(self) -> &'static str {
        match self {
            Stage::Stage0 => "stage0 (Rust compiler)",
            Stage::Stage1 => "stage1 (Varde compiler)",
            Stage::Stage2 => "stage2 (Varde compiler built by stage1)",
            Stage::Stage3 => "stage3 (Varde compiler built by stage2)",
        }
    }
}

/// A deterministic artifact produced by one stage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Artifact {
    pub stage: Stage,
    pub path: PathBuf,
    pub bytes: usize,
}

/// Drives the bootstrap from a compiler source and an output directory.
pub struct Harness {
    source: PathBuf,
    work: PathBuf,
}

impl Harness {
    pub fn new(source: impl Into<PathBuf>, work: impl Into<PathBuf>) -> Self {
        Self {
            source: source.into(),
            work: work.into(),
        }
    }

    pub fn with_default_paths(work: impl Into<PathBuf>) -> Self {
        Self::new(COMPILER_SOURCE, work)
    }

    /// Stage0 compiles the Varde `kompilator` unit. This is ordinary Rust
    /// compilation, not self-hosting; it only proves that the first artifact
    /// can be produced and stored deterministically.
    pub fn build_stage1(&self) -> Result<Artifact, String> {
        let src = std::fs::read_to_string(&self.source)
            .map_err(|e| format!("{}: {e}", self.source.display()))?;
        let wasm = crate::compile_unit(&src, None).map_err(|errors| {
            errors
                .iter()
                .map(|d| format!("{}:{}: {}", self.source.display(), d.span.start, d.message))
                .collect::<Vec<_>>()
                .join("\n")
        })?;
        if !wasm.starts_with(b"\0asm") {
            return Err(format!(
                "{}: stage0 produced a module without the WebAssembly magic",
                self.source.display()
            ));
        }
        std::fs::create_dir_all(&self.work).map_err(|e| format!("{}: {e}", self.work.display()))?;
        let path = self.work.join(Stage::Stage1.artifact());
        write_atomically(&path, &wasm)?;
        Ok(Artifact {
            stage: Stage::Stage1,
            path,
            bytes: wasm.len(),
        })
    }

    /// Runs a bootstrap stage. Stage0 is the Rust compiler and is not
    /// executed through this method; stage1–stage3 need compiler logic that
    /// V10.1 deliberately does not contain yet.
    pub fn run(&self, stage: Stage) -> Result<Artifact, String> {
        match stage {
            Stage::Stage0 => {
                Err("stage0 is the Rust compiler in this workspace; use build_stage1()".to_string())
            }
            _ => Err(format!(
                "{} is not implemented in V10.1; no bootstrap stage was executed",
                stage.name()
            )),
        }
    }
}

/// The final bootstrap criterion is byte identity between stage2 and stage3.
/// This helper is deliberately separate from `run`: it cannot claim that the
/// stages were produced, only compare two artifacts that a later milestone
/// actually built.
pub fn verify_identical(stage2: &Path, stage3: &Path) -> Result<(), String> {
    let a = std::fs::read(stage2).map_err(|e| format!("{}: {e}", stage2.display()))?;
    let b = std::fs::read(stage3).map_err(|e| format!("{}: {e}", stage3.display()))?;
    if a == b {
        Ok(())
    } else {
        Err(format!(
            "bootstrap mismatch: {} and {} differ ({} vs {} bytes)",
            stage2.display(),
            stage3.display(),
            a.len(),
            b.len()
        ))
    }
}

fn write_atomically(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))
}

/// What one run of a compiler unit gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompilerRun {
    /// 0: `result` is the module; 1: `error` holds the diagnostics; 2: the
    /// unit refused the input (`error` says why).
    pub status: i32,
    pub result: Vec<u8>,
    pub error: Vec<u8>,
    /// `varde_live` after the call: heap blocks still alive.
    pub live: i32,
    /// Memory pages (64 KiB) the unit had at the end.
    pub pages: u32,
}

/// A host with no imports: a compiler unit asks for nothing.
struct NoHost;

impl Host for NoHost {
    fn call(
        &mut self,
        module: &str,
        name: &str,
        _args: &[Value],
        _memory: &mut Memory,
    ) -> Result<Vec<Value>, Trap> {
        Err(Trap::Host(format!("unexpected import {module}.{name}")))
    }
}

/// Runs a `kompilator` unit (stage1, stage2 or stage3) on `varde-wasm`
/// through the V9 memory ABI: the source goes into the input buffer,
/// `varde_compile(len)` runs, and the module or the diagnostics are read
/// back. `fuel` is the instruction budget. Nothing in this function calls
/// the Rust compiler.
pub fn run_compiler(unit: &[u8], source: &[u8], fuel: u64) -> Result<CompilerRun, String> {
    let mut instance = Instance::from_owned(unit.to_vec(), fuel)
        .map_err(|e| format!("the unit does not load: {e:?}"))?;
    let mut host = NoHost;
    let mut call =
        |instance: &mut Instance<'_>, name: &str, args: &[Value]| -> Result<i32, String> {
            instance
                .invoke(&mut host, name, args)
                .map_err(|t| format!("{name}: {t}"))?
                .first()
                .and_then(|v| v.as_i32())
                .ok_or_else(|| format!("{name} gave no i32"))
        };
    let capacity = call(&mut instance, "varde_input_capacity", &[])?;
    if i64::from(capacity) < source.len() as i64 {
        return Err(format!(
            "the source ({} bytes) is larger than the unit's input buffer ({capacity})",
            source.len()
        ));
    }
    let input = call(&mut instance, "varde_input_ptr", &[])?;
    instance
        .memory_mut()
        .write(input as usize, source)
        .map_err(|t| format!("writing the source: {t}"))?;
    let status = call(
        &mut instance,
        "varde_compile",
        &[Value::i32(source.len() as i32)],
    )?;
    let mut read = |instance: &mut Instance<'_>, what: &str| -> Result<Vec<u8>, String> {
        let ptr = call(instance, &format!("varde_{what}_ptr"), &[])?;
        let len = call(instance, &format!("varde_{what}_len"), &[])?;
        if len == 0 {
            return Ok(Vec::new());
        }
        instance
            .memory()
            .read(ptr as usize, len as usize)
            .map(<[u8]>::to_vec)
            .map_err(|t| format!("reading the {what}: {t}"))
    };
    let result = read(&mut instance, "result")?;
    let error = read(&mut instance, "error")?;
    let live = call(&mut instance, "varde_live", &[])?;
    Ok(CompilerRun {
        status,
        result,
        error,
        live,
        pages: instance.memory().pages(),
    })
}
