// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! A whole compiled Varde program (a validated module with its data segments,
//! globals and the `tindr.log_write` import) running natively on x86-64, for
//! the timing tests. The log goes to a thread-local buffer.
#![allow(dead_code)]

use std::cell::{Cell, RefCell};

use varde_aot::runtime::{GROW, HOST_TABLE, MEMORY_BASE, MEMORY_SIZE, STACK_LIMIT, layout};
use varde_wasm::ExternKind;

use super::x86_native::{Exec, Native, stubs};

pub const PAGE: usize = 65_536;
/// Pages the memory may grow to beyond its minimum (reserved, not touched).
const RESERVE_PAGES: usize = 16_384;

thread_local! {
    static LOG: RefCell<String> = const { RefCell::new(String::new()) };
    static LIMIT: Cell<u64> = const { Cell::new(0) };
}

extern "C" fn log_write(instance: *mut u64, handle: u64, ptr: u64, len: u64) -> u64 {
    assert_eq!(handle as u32, 1, "log_write: not the log handle");
    let base = unsafe { *instance.add(MEMORY_BASE) } as *const u8;
    let bytes =
        unsafe { std::slice::from_raw_parts(base.add(ptr as u32 as usize), len as u32 as usize) };
    LOG.with(|l| {
        let mut l = l.borrow_mut();
        l.push_str(std::str::from_utf8(bytes).expect("UTF-8"));
        l.push('\n');
    });
    0
}

extern "C" fn grow(instance: *mut u64, delta: u64) -> u64 {
    let size = unsafe { *instance.add(MEMORY_SIZE) };
    let old = size / PAGE as u64;
    let want = old + (delta as u32 as u64);
    if want > LIMIT.with(|l| l.get()) {
        return u32::MAX as u64;
    }
    unsafe { *instance.add(MEMORY_SIZE) = want * PAGE as u64 };
    old
}

pub struct Program {
    pub native: Native,
    pub main: u32,
    pub start: Option<u32>,
}

impl Program {
    /// Compiles `wasm` for x86-64 and instantiates it; the module may import
    /// only `tindr.log_write`.
    pub fn new(wasm: &[u8]) -> Program {
        let wasm: &'static [u8] = Box::leak(wasm.to_vec().into_boxed_slice());
        let module = varde_wasm::decode(wasm).expect("decodes");
        varde_wasm::validate(&module).expect("validates");
        assert_eq!(module.imports.len(), 1, "one import: tindr.log_write");
        let program = varde_aot::lower_x86_64_typed(&module).expect("lowers");
        let code =
            varde_aot::x86_64::compile(&program, module.imports.len() as u32).expect("encodes");
        let exec = Exec::new(&code);
        let limits = module.memories.first().copied().expect("a memory");
        let pages = limits.min as usize;
        let mut memory = vec![0u8; (pages + RESERVE_PAGES) * PAGE];
        LIMIT.with(|l| l.set((pages + RESERVE_PAGES) as u64));
        let base = memory.as_mut_ptr() as u64;
        let mut laid = layout(
            &module,
            &code.entries,
            exec.code(0),
            1,
            base,
            &mut memory[..pages * PAGE],
        )
        .expect("layout");
        let mut instance = std::mem::take(&mut laid.instance);
        instance[MEMORY_BASE] = base;
        instance[MEMORY_SIZE] = (pages * PAGE) as u64;
        instance[STACK_LIMIT] = 0;
        let hosts = vec![log_write as *const () as usize as u64];
        instance[HOST_TABLE] = hosts.as_ptr() as u64;
        instance[GROW] = grow as *const () as usize as u64;
        let export = |name: &str| {
            module
                .exports
                .iter()
                .find(|e| e.name == name && matches!(e.kind, ExternKind::Func))
                .map(|e| e.index)
        };
        let main = export("main").expect("main");
        let _ = stubs::TRAMP;
        let start = module.start;
        let mut p = Program {
            native: Native {
                exec,
                code,
                instance,
                _memory: memory,
                _table: std::mem::take(&mut laid.table),
                _hosts: hosts,
            },
            main,
            start,
        };
        if let Some(f) = start {
            p.native.enter(f, &[], 0);
        }
        p
    }

    /// Runs the start function (once) and `main`, returning what it logged.
    pub fn run(&mut self) -> String {
        LOG.with(|l| l.borrow_mut().clear());
        let out = self.native.enter(self.main, &[], 0);
        assert_eq!(self.native.instance[varde_aot::runtime::TRAP], 0, "trapped");
        let _ = out;
        LOG.with(|l| std::mem::take(&mut *l.borrow_mut()))
    }
}

/// The IR of every function, one instruction per line, for reading by hand.
pub fn ir_text(wasm: &[u8]) -> String {
    use std::fmt::Write;
    let module = varde_wasm::decode(wasm).expect("decodes");
    let program = varde_aot::lower_x86_64_typed(&module).expect("lowers");
    let mut out = String::new();
    for f in &program.functions {
        let _ = writeln!(out, "fn {} {:?}", f.index, f.ty);
        for (i, b) in f.blocks.iter().enumerate() {
            let _ = writeln!(
                out,
                "  b{i}({:?}):",
                b.params.iter().map(|r| r.0).collect::<Vec<_>>()
            );
            for inst in &b.insts {
                let dst: Vec<u32> = inst.dst.iter().map(|r| r.0).collect();
                let src: Vec<u32> = inst.src.iter().map(|r| r.0).collect();
                let _ = writeln!(out, "    {dst:?} = {:?} {src:?}", inst.op);
            }
            let _ = writeln!(out, "    {:?}", b.term);
        }
    }
    out
}
