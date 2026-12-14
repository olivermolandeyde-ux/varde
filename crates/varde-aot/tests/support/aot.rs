// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! One module compiled for x86-64 and run in the emulator (D41), with the
//! instance layout of D48. Shared by the corpus driver and the fuzzer, so
//! both prove the same code on the same runner.

#[path = "emu.rs"]
#[allow(dead_code)] // the callers use a subset of the emulator.
pub mod emu_engine;

use emu_engine::{HOST_BASE, HostFn};
use varde_wasm::{ExternKind, ValType, Value};

pub const PAGE: usize = 65_536;
/// The most pages the runner's buffer may grow to in the corpus driver. A
/// module that asks for more than this, or for more than its own maximum,
/// gets `-1`.
pub const MAX_PAGES: usize = 1024;

thread_local! {
    /// The growing module's maximum, in pages.
    static GROW_LIMIT: std::cell::Cell<usize> = const { std::cell::Cell::new(MAX_PAGES) };
}

/// The bits of a value, which is how both the arguments and the results of
/// generated code are passed.
pub fn bits(v: Value) -> u64 {
    match v {
        Value::I32(x) => x as u32 as u64,
        Value::I64(x) => x as u64,
        Value::F32(x) => x as u64,
        Value::F64(x) => x,
    }
}

/// `memory.grow`: the buffer holds the reserve, so only the logical size grows.
#[allow(clippy::ptr_arg)] // `HostFn` hands every host a `&mut Vec<u8>`.
fn grow(instance: &mut [u64], memory: &mut Vec<u8>, args: &[u64]) -> u64 {
    let old = instance[1] / PAGE as u64;
    let want = old.saturating_add(args[0]);
    let limit = GROW_LIMIT.with(|l| l.get()) as u64;
    if want > limit || want * PAGE as u64 > (memory.len() - PAGE) as u64 {
        return u64::MAX;
    }
    instance[1] = want * PAGE as u64;
    old
}

/// One module running on the x86-64 backend inside the emulator.
pub struct X86 {
    pub module: varde_wasm::Module<'static>,
    pub code: varde_aot::x86_64::Code,
    pub instance: Vec<u64>,
    pub memory: Vec<u8>,
}

impl X86 {
    /// `reserve` is how many pages past the module's minimum the buffer holds;
    /// `MAX_PAGES` lets `memory.grow` reach the corpus's limits, zero gives a
    /// runner that can never grow.
    pub fn new(wasm: &[u8], reserve: usize) -> Result<X86, String> {
        X86::new_with(wasm, reserve, false)
    }

    /// As `new`; `typed` compiles with the typed-memory assumption
    /// (`lower_x86_64_typed`).
    pub fn new_with(wasm: &[u8], reserve: usize, typed: bool) -> Result<X86, String> {
        // The module borrows its bytes, and it outlives this call.
        let wasm: &'static [u8] = Box::leak(wasm.to_vec().into_boxed_slice());
        let module = varde_wasm::decode(wasm).map_err(|e| format!("decode: {e}"))?;
        varde_wasm::validate(&module).map_err(|e| format!("validate: {e}"))?;
        // The corpus links imported memories and globals across modules; the
        // drivers instantiate one module at a time, so those are refused.
        if let Some(import) = module.imports.first() {
            return Err(format!(
                "the module imports {}.{}",
                import.module, import.name
            ));
        }
        let program = if typed {
            varde_aot::lower_x86_64_typed(&module)
        } else {
            varde_aot::lower_x86_64(&module)
        }
        .map_err(|e| e.to_string())?;
        let code = varde_aot::x86_64::compile(&program, 0).map_err(|e| e.to_string())?;
        let limits = module
            .memories
            .first()
            .copied()
            .unwrap_or(varde_wasm::Limits { min: 1, max: None });
        let pages = limits.min as usize;
        let room = limits.max.unwrap_or(reserve as u32).min(reserve as u32) as usize;
        GROW_LIMIT.with(|l| l.set(room));
        // The last page holds the indirect-call table; the reserve in between
        // is what `memory.grow` may hand out.
        let mut memory = vec![0u8; (pages + room + 1) * PAGE];
        let table_at = memory.len() - PAGE;
        let mut layout = {
            let mut view = memory[..pages * PAGE].to_vec();
            let layout = varde_aot::runtime::layout(&module, &code.entries, 0, 1, 0, &mut view)
                .map_err(|e| e.to_string())?;
            memory[..pages * PAGE].copy_from_slice(&view);
            layout
        };
        let mut instance = std::mem::take(&mut layout.instance);
        let table = std::mem::take(&mut layout.table);
        for (i, word) in table.iter().enumerate() {
            let at = table_at + i * 8;
            memory[at..at + 8].copy_from_slice(&word.to_le_bytes());
        }
        if instance[varde_aot::runtime::TABLE_LEN] > 0 {
            instance[varde_aot::runtime::TABLE_BASE] = table_at as u64;
        }
        instance[varde_aot::runtime::HOST_TABLE] = 0;
        instance[varde_aot::runtime::GROW] = HOST_BASE;
        Ok(X86 {
            module,
            code,
            instance,
            memory,
        })
    }

    pub fn invoke(&mut self, name: &str, args: &[u64]) -> Result<Vec<Value>, String> {
        let index = self
            .module
            .exports
            .iter()
            .find(|e| e.name == name && matches!(e.kind, ExternKind::Func))
            .ok_or_else(|| format!("no export named {name}"))?
            .index;
        let hosts: Vec<HostFn> = vec![grow];
        // A trap from an earlier call must not end this one.
        self.instance[3] = 0;
        // `memory.grow` moves the size, so the guest's own word is the truth.
        let size = self.instance[varde_aot::runtime::MEMORY_SIZE];
        let (x0, d0) = emu_engine::run_sized(
            &self.code,
            index,
            args,
            &mut self.instance,
            &mut self.memory,
            &hosts,
            size,
        )?;
        let fun = self.module.funcs[index as usize] as usize;
        let mut out = Vec::new();
        for ty in &self.module.types[fun].results {
            out.push(match ty {
                ValType::I32 => Value::I32(x0 as i32),
                ValType::I64 => Value::I64(x0 as i64),
                ValType::F32 => Value::F32(d0 as u32),
                ValType::F64 => Value::F64(d0),
            });
        }
        Ok(out)
    }
}
