// SPDX-License-Identifier: Apache-2.0
//! A fake Tindr host for tests: implements the host contract on the
//! development machine and records what the app did.
//!
//! Runs modules with `wasmi`, a third-party interpreter that is allowed as a
//! test tool only until V6 replaces it with `varde-wasm`.

pub mod host;

use varde_rt::{ENTRY, HOST_MODULE, LOG_HANDLE, LOG_WRITE, MEMORY};
use wasmi::{Caller, Config, Engine, Error, Linker, Module, Store};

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
    let result = run_inner(wasm, fuel, &mut log);
    (log, result)
}

fn run_inner(wasm: &[u8], fuel: u64, log: &mut String) -> Result<Output, String> {
    let mut config = Config::default();
    config.consume_fuel(true);
    let engine = Engine::new(&config);
    let module = Module::new(&engine, wasm).map_err(|e| format!("invalid module: {e}"))?;
    // Apps and services are run through `host::App`, not by `main`.
    if module.get_export(ENTRY).is_none() {
        return Err(format!("no '{ENTRY}' export (this is an app or a service)"));
    }
    let mut store = Store::new(&engine, Output::default());
    store.set_fuel(fuel).map_err(|e| e.to_string())?;

    let mut linker = Linker::new(&engine);
    linker
        .func_wrap(HOST_MODULE, LOG_WRITE, log_write)
        .map_err(|e| format!("link error: {e}"))?;
    let instance = linker
        .instantiate_and_start(&mut store, &module)
        .map_err(|e| format!("instantiation failed: {e}"))?;
    let entry = instance
        .get_typed_func::<(), ()>(&store, ENTRY)
        .map_err(|e| format!("no usable '{ENTRY}' export: {e}"))?;
    entry.call(&mut store, ()).map_err(|e| {
        log.push_str(&store.data().log);
        format!("trap: {e}")
    })?;
    let live = match instance.get_typed_func::<(), i32>(&store, varde_rt::LIVE_EXPORT) {
        Ok(f) => Some(f.call(&mut store, ()).map_err(|e| format!("trap: {e}"))?),
        Err(_) => None,
    };
    let mut output = store.into_data();
    output.live = live;
    Ok(output)
}

fn log_write(mut caller: Caller<'_, Output>, handle: i32, ptr: i32, len: i32) -> Result<(), Error> {
    if handle != LOG_HANDLE {
        return Err(Error::new(format!(
            "log_write: handle {handle} is not a log handle"
        )));
    }
    let memory = caller
        .get_export(MEMORY)
        .and_then(|e| e.into_memory())
        .ok_or_else(|| Error::new("log_write: module exports no memory"))?;
    // `as u32` reinterprets the wasm i32 as the unsigned address it is.
    // Bounds are checked before copying, so a huge `len` cannot make the
    // host allocate.
    let (start, len) = (ptr as u32 as usize, len as u32 as usize);
    let bytes = memory
        .data(&caller)
        .get(start..start.saturating_add(len))
        .ok_or_else(|| Error::new("log_write: text is outside memory"))?
        .to_vec();
    let text = String::from_utf8(bytes).map_err(|_| Error::new("log_write: text is not UTF-8"))?;
    let log = &mut caller.data_mut().log;
    log.push_str(&text);
    log.push('\n');
    Ok(())
}
