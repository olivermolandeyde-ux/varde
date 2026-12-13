// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! The stage0 → stage1 → stage2 → stage3 bootstrap (V10.1 scaffold, real
//! stages from V10.7).
//!
//! Stage0 is the Rust compiler in this repository. It builds the Varde
//! compiler, a `kompilator` unit, into `stage1.wasm`. Stage2 is what stage1
//! makes of the same source when it runs on `varde-wasm` through the V9
//! memory ABI ([`run_compiler`]), and stage3 is what stage2 makes of it.
//! Nothing after stage1 calls the Rust compiler. The criterion is byte
//! identity: stage1 = stage2 = stage3 ([`Report::judge`], D140, which is
//! stricter than stage2 = stage3 alone). A stage that was not run is an
//! error, never a file that looks like one.

use std::path::{Path, PathBuf};

use varde_wasm::{Host, Instance, Memory, Trap, Value};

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

    /// Whether [`Harness::run`] can produce this stage (all of them from
    /// V10.7; stage0 is the Rust compiler itself and is not produced).
    pub fn is_implemented(self) -> bool {
        true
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
/// `source` is a file (one unit) or a directory (a package of `.varde`
/// files, loaded as one source).
pub struct Harness {
    source: PathBuf,
    work: PathBuf,
    fuel: u64,
}

/// What a whole bootstrap gave.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub stages: Vec<Artifact>,
    /// Seconds each of stage1, stage2 and stage3 took to produce.
    pub seconds: Vec<f64>,
    /// Memory pages the compiler had when it made stage2 and stage3.
    pub pages: Vec<u32>,
    /// Stage1 (made by Rust) is the same module as stage2 (made by Varde).
    /// Always true in a report [`Report::judge`] returns; it is kept so a
    /// reader of the report sees the check was made.
    pub stage1_equals_stage2: bool,
}

impl Harness {
    pub fn new(source: impl Into<PathBuf>, work: impl Into<PathBuf>) -> Self {
        Self {
            source: source.into(),
            work: work.into(),
            fuel: u64::MAX,
        }
    }

    /// The compiler of this repository: `compiler/*.varde` and
    /// `selfhost/unit.varde` copied into `<work>/package`, which is the
    /// source of every stage.
    pub fn for_repo(repo: &Path, work: impl Into<PathBuf>) -> Result<Self, String> {
        let work = work.into();
        let package = work.join("package");
        if package.exists() {
            std::fs::remove_dir_all(&package).map_err(|e| format!("{}: {e}", package.display()))?;
        }
        std::fs::create_dir_all(&package).map_err(|e| format!("{}: {e}", package.display()))?;
        for from in [repo.join("compiler"), repo.join("selfhost")] {
            let entries =
                std::fs::read_dir(&from).map_err(|e| format!("{}: {e}", from.display()))?;
            for entry in entries {
                let path = entry.map_err(|e| e.to_string())?.path();
                if path.extension().is_some_and(|e| e == "varde") {
                    let to = package.join(path.file_name().expect("a file name"));
                    std::fs::copy(&path, &to).map_err(|e| format!("{}: {e}", path.display()))?;
                }
            }
        }
        Ok(Self::new(package, work))
    }

    /// An instruction budget for each run of stage1 and stage2.
    pub fn with_fuel(mut self, fuel: u64) -> Self {
        self.fuel = fuel;
        self
    }

    fn source_text(&self) -> Result<String, String> {
        if self.source.is_dir() {
            crate::package::load(&self.source).map(|p| p.source)
        } else {
            std::fs::read_to_string(&self.source)
                .map_err(|e| format!("{}: {e}", self.source.display()))
        }
    }

    /// Stage0 compiles the Varde `kompilator` unit. This is ordinary Rust
    /// compilation, not self-hosting: it makes the first compiler that does
    /// not need Rust.
    pub fn build_stage1(&self) -> Result<Artifact, String> {
        let src = self.source_text()?;
        let wasm = crate::compile_unit(&src, None).map_err(|errors| {
            errors
                .iter()
                .map(|d| format!("{}:{}: {}", self.source.display(), d.span.start, d.message))
                .collect::<Vec<_>>()
                .join("\n")
        })?;
        self.store(Stage::Stage1, &wasm)
    }

    /// Writes a stage, which must be a module, and describes it.
    fn store(&self, stage: Stage, wasm: &[u8]) -> Result<Artifact, String> {
        if !wasm.starts_with(b"\0asm") {
            return Err(format!(
                "{}: {} produced something that is not a WebAssembly module",
                self.source.display(),
                stage.name()
            ));
        }
        std::fs::create_dir_all(&self.work).map_err(|e| format!("{}: {e}", self.work.display()))?;
        let path = self.work.join(stage.artifact());
        write_atomically(&path, wasm)?;
        Ok(Artifact {
            stage,
            path,
            bytes: wasm.len(),
        })
    }

    /// The stage that builds `stage`, as a file in the work directory.
    fn builder(&self, stage: Stage) -> Result<Vec<u8>, String> {
        let from = match stage {
            Stage::Stage2 => Stage::Stage1,
            Stage::Stage3 => Stage::Stage2,
            _ => unreachable!("only stage2 and stage3 are built by a stage"),
        };
        let path = self.work.join(from.artifact());
        std::fs::read(&path).map_err(|e| {
            format!(
                "{} needs {}, which is not there ({}: {e}); run the earlier stage first",
                stage.name(),
                from.name(),
                path.display()
            )
        })
    }

    /// Runs a bootstrap stage. Stage0 is the Rust compiler and is not
    /// produced by this method. Stage1 is built by stage0; stage2 and
    /// stage3 are made by running the stage before them on the source.
    pub fn run(&self, stage: Stage) -> Result<Artifact, String> {
        Ok(self.run_stage(stage)?.0)
    }

    fn run_stage(&self, stage: Stage) -> Result<(Artifact, u32), String> {
        match stage {
            Stage::Stage0 => {
                Err("stage0 is the Rust compiler in this workspace; use build_stage1()".to_string())
            }
            Stage::Stage1 => Ok((self.build_stage1()?, 0)),
            Stage::Stage2 | Stage::Stage3 => {
                let unit = self.builder(stage)?;
                let source = self.source_text()?;
                let run = run_compiler(&unit, source.as_bytes(), self.fuel)
                    .map_err(|e| format!("{}: {e}", stage.name()))?;
                match run.status {
                    0 => Ok((self.store(stage, &run.result)?, run.pages)),
                    1 => Err(format!(
                        "{} rejected the compiler source:\n{}",
                        stage.name(),
                        String::from_utf8_lossy(&run.error)
                    )),
                    n => Err(format!(
                        "{} refused the input (status {n}): {}",
                        stage.name(),
                        String::from_utf8_lossy(&run.error)
                    )),
                }
            }
        }
    }

    /// The whole chain: stage1, stage2, stage3, and the check that all
    /// three are the same bytes ([`Report::judge`]).
    pub fn bootstrap(&self) -> Result<Report, String> {
        let mut stages = Vec::new();
        let mut seconds = Vec::new();
        let mut pages = Vec::new();
        for stage in [Stage::Stage1, Stage::Stage2, Stage::Stage3] {
            let started = std::time::Instant::now();
            let (artifact, p) = self.run_stage(stage)?;
            seconds.push(started.elapsed().as_secs_f64());
            if stage != Stage::Stage1 {
                pages.push(p);
            }
            stages.push(artifact);
        }
        Report::judge(stages, seconds, pages)
    }
}

impl Report {
    /// Turns three finished stages into a report, or says how they differ.
    /// Both comparisons are required (D140): stage2 = stage3 alone would
    /// miss a Varde compiler that is wrong in the same way each time it
    /// builds itself, and stage1 = stage2 shows that the module Varde makes
    /// is the one Rust makes.
    pub fn judge(
        stages: Vec<Artifact>,
        seconds: Vec<f64>,
        pages: Vec<u32>,
    ) -> Result<Report, String> {
        if stages.len() != 3 {
            return Err(format!(
                "a bootstrap has three stages, not {}",
                stages.len()
            ));
        }
        verify_identical(&stages[1].path, &stages[2].path)?;
        verify_identical(&stages[0].path, &stages[1].path)
            .map_err(|e| format!("{e}; the module Varde makes is not the one Rust makes"))?;
        Ok(Report {
            stages,
            seconds,
            pages,
            stage1_equals_stage2: true,
        })
    }
}

/// Byte identity of two stage files ([`Report::judge`] applies it to stage2
/// and stage3, and to stage1 and stage2). It is deliberately separate from
/// `run`: it cannot claim that the
/// stages were produced, only compare two artifacts that a later milestone
/// actually built.
pub fn verify_identical(stage2: &Path, stage3: &Path) -> Result<(), String> {
    let a = std::fs::read(stage2).map_err(|e| format!("{}: {e}", stage2.display()))?;
    let b = std::fs::read(stage3).map_err(|e| format!("{}: {e}", stage3.display()))?;
    if a == b {
        Ok(())
    } else {
        let at = a
            .iter()
            .zip(&b)
            .position(|(x, y)| x != y)
            .unwrap_or(a.len().min(b.len()));
        Err(format!(
            "bootstrap mismatch: {} and {} differ ({} vs {} bytes, first difference at byte {at})",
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

/// A loaded `kompilator` unit (stage1, stage2 or stage3) running on
/// `varde-wasm`. It can compile many sources one after another, as the V9
/// memory ABI allows: the source goes into the input buffer,
/// `varde_compile(len)` runs, and the module or the diagnostics are read
/// back. `fuel` is the instruction budget of the instance. Nothing here
/// calls the Rust compiler.
pub struct CompilerUnit {
    instance: Instance<'static>,
    host: NoHost,
}

impl CompilerUnit {
    pub fn load(unit: &[u8], fuel: u64) -> Result<Self, String> {
        let instance = Instance::from_owned(unit.to_vec(), fuel)
            .map_err(|e| format!("the unit does not load: {e:?}"))?;
        Ok(Self {
            instance,
            host: NoHost,
        })
    }

    fn call(&mut self, name: &str, args: &[Value]) -> Result<i32, String> {
        self.instance
            .invoke(&mut self.host, name, args)
            .map_err(|t| format!("{name}: {t}"))?
            .first()
            .and_then(|v| v.as_i32())
            .ok_or_else(|| format!("{name} gave no i32"))
    }

    /// The host functions the unit imports, as `module.name`. A compiler
    /// unit may ask the host for nothing but `tindr.log_write`.
    pub fn imports(&self) -> Vec<String> {
        self.instance
            .import_keys()
            .into_iter()
            .map(|(module, name, _, _)| format!("{module}.{name}"))
            .collect()
    }

    /// The size of the input buffer (`varde_input_capacity`).
    pub fn capacity(&mut self) -> Result<i32, String> {
        self.call("varde_input_capacity", &[])
    }

    /// `varde_live`: heap blocks alive now (the result of the last call is
    /// one of them).
    pub fn live(&mut self) -> Result<i32, String> {
        self.call("varde_live", &[])
    }

    /// Compiles `source`; an error here is the unit or the harness failing,
    /// not a diagnostic about the source (that is `status` 1).
    pub fn compile(&mut self, source: &[u8]) -> Result<CompilerRun, String> {
        let capacity = self.capacity()?;
        if i64::from(capacity) < source.len() as i64 {
            return Err(format!(
                "the source ({} bytes) is larger than the unit's input buffer ({capacity})",
                source.len()
            ));
        }
        let input = self.call("varde_input_ptr", &[])?;
        self.instance
            .memory_mut()
            .write(input as usize, source)
            .map_err(|t| format!("writing the source: {t}"))?;
        self.compile_len(source.len() as i32)
    }

    /// `varde_compile(len)` on whatever is in the input buffer; `len` may
    /// be more than the buffer holds, to see the unit refuse it.
    pub fn compile_len(&mut self, len: i32) -> Result<CompilerRun, String> {
        let status = self.call("varde_compile", &[Value::i32(len)])?;
        let result = self.read("result")?;
        let error = self.read("error")?;
        let live = self.live()?;
        Ok(CompilerRun {
            status,
            result,
            error,
            live,
            pages: self.instance.memory().pages(),
        })
    }

    fn read(&mut self, what: &str) -> Result<Vec<u8>, String> {
        let ptr = self.call(&format!("varde_{what}_ptr"), &[])?;
        let len = self.call(&format!("varde_{what}_len"), &[])?;
        if len == 0 {
            return Ok(Vec::new());
        }
        self.instance
            .memory()
            .read(ptr as usize, len as usize)
            .map(<[u8]>::to_vec)
            .map_err(|t| format!("reading the {what}: {t}"))
    }
}

/// Runs a `kompilator` unit once on one source (see [`CompilerUnit`]).
pub fn run_compiler(unit: &[u8], source: &[u8], fuel: u64) -> Result<CompilerRun, String> {
    CompilerUnit::load(unit, fuel)?.compile(source)
}
