// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! A fake Tindr host for tests: implements the host contract on the
//! development machine and records what the app did.
//!
//! Programs, apps and services all run on `varde-wasm`, Varde's own engine.

pub mod host;

use varde_rt::{ENTRY, HOST_MODULE, LOG_HANDLE, LOG_WRITE};
use varde_wasm::{Host, Instance, LoadError, Memory, Trap, Value};

/// Instruction budget per run, so a looping app cannot hang a test.
pub const FUEL: u64 = 100_000_000;

/// What a service gets for each message (it may do blocking work).
pub const SERVICE_FUEL: u64 = 20_000_000_000;

/// Everything an app did that the host could observe.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Output {
    /// Lines written to the default log, each ending in `\n`.
    pub log: String,
    /// Heap blocks still alive after the entry function returned, if the
    /// module reports it (every compiled Varde program does).
    pub live: Option<i32>,
}

/// Instantiates `wasm`, calls its entry function and returns what it logged.
/// Any trap, contract violation or exhausted budget is an error.
pub fn run(wasm: &[u8]) -> Result<Output, String> {
    run_with_fuel(wasm, FUEL)
}

/// `run` with a smaller budget, for fuzzing, where many programs loop.
pub fn run_with_fuel(wasm: &[u8], fuel: u64) -> Result<Output, String> {
    run_logged(wasm, fuel).1
}

/// `run`, also giving what was logged before a trap (the first part).
pub fn run_logged(wasm: &[u8], fuel: u64) -> (String, Result<Output, String>) {
    let mut log = String::new();
    let result = run_inner(wasm, fuel, &mut log, None);
    (log, result)
}

/// `run_logged`, also counting calls and instructions per function
/// (`varde profile`, V12.7). The counts are given even after a trap.
pub fn run_profiled(
    wasm: &[u8],
    fuel: u64,
) -> (String, Result<Output, String>, Option<varde_wasm::Profile>) {
    let mut log = String::new();
    let mut profile = None;
    let result = run_inner(wasm, fuel, &mut log, Some(&mut profile));
    (log, result, profile)
}

fn run_inner(
    wasm: &[u8],
    fuel: u64,
    log: &mut String,
    profile: Option<&mut Option<varde_wasm::Profile>>,
) -> Result<Output, String> {
    let mut instance = Instance::load(wasm, fuel).map_err(|e| match e {
        LoadError::Decode(e) => format!("invalid module: {e:?}"),
        LoadError::Invalid(e) => format!("invalid module: {e}"),
        LoadError::Trap(t) => format!("trap: {t}"),
    })?;
    // Apps and services are run through `host::App`, not by `main`.
    if instance.export_func(ENTRY).is_none() {
        return Err(format!("no '{ENTRY}' export (this is an app or a service)"));
    }
    let mut host = MainHost::default();
    if profile.is_some() {
        instance.enable_profile();
    }
    let ran = instance.invoke(&mut host, ENTRY, &[]);
    if let Some(slot) = profile {
        *slot = instance.take_profile();
    }
    if let Err(t) = ran {
        log.push_str(&host.log);
        return Err(format!("trap: {t}"));
    }
    let live = if instance.export_func(varde_rt::LIVE_EXPORT).is_some() {
        match instance.invoke(&mut host, varde_rt::LIVE_EXPORT, &[]) {
            Ok(values) => values.first().and_then(|v| v.as_i32()),
            Err(t) => return Err(format!("trap: {t}")),
        }
    } else {
        None
    };
    Ok(Output {
        log: host.log,
        live,
    })
}

/// The host a `fn main` program sees: the log, and nothing else.
#[derive(Default)]
pub struct MainHost {
    /// What the program has printed.
    pub log: String,
}

impl Host for MainHost {
    fn call(
        &mut self,
        module: &str,
        name: &str,
        args: &[Value],
        memory: &mut Memory,
    ) -> Result<Vec<Value>, Trap> {
        if module != HOST_MODULE || name != LOG_WRITE {
            return Err(Trap::UnsupportedImport);
        }
        let handle = args
            .first()
            .and_then(|v| v.as_i32())
            .ok_or(Trap::TypeMismatch)?;
        if handle != LOG_HANDLE {
            return Err(Trap::Host(format!(
                "log_write: handle {handle} is not a log handle"
            )));
        }
        let ptr = args
            .get(1)
            .and_then(|v| v.as_i32())
            .ok_or(Trap::TypeMismatch)?;
        let len = args
            .get(2)
            .and_then(|v| v.as_i32())
            .ok_or(Trap::TypeMismatch)?;
        // `as u32` reinterprets the wasm i32 as the unsigned address it is.
        // Bounds are checked before copying, so a huge `len` cannot make the
        // host allocate.
        let bytes = memory
            .read(ptr as u32 as usize, len as u32 as usize)
            .map_err(|_| Trap::Host("log_write: text is outside memory".into()))?;
        let text = String::from_utf8(bytes.to_vec())
            .map_err(|_| Trap::Host("log_write: text is not UTF-8".into()))?;
        self.log.push_str(&text);
        self.log.push('\n');
        Ok(Vec::new())
    }
}
