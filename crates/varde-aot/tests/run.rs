// SPDX-License-Identifier: Apache-2.0
//! V7 task 7: the run tests on AOT-compiled code.
//!
//! Each `tests/run/*.varde` is compiled to WASM, lowered, compiled to machine
//! code, mapped and called with a real instance: memory, host-call table and
//! grow hook, exactly as `docs/tindr-api.md` describes. The log it writes must
//! equal the one the interpreter writes for the same module.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::path::Path;

use varde_aot::runtime::{self, Layout};
use varde_wasm::ExternType;

unsafe extern "C" {
    fn mmap(
        addr: *mut c_void,
        len: usize,
        prot: i32,
        flags: i32,
        fd: i32,
        offset: i64,
    ) -> *mut c_void;
    fn mprotect(addr: *mut c_void, len: usize, prot: i32) -> i32;
    fn sys_icache_invalidate(start: *mut c_void, len: usize);
}

const PROT_READ: i32 = 1;
const PROT_WRITE: i32 = 2;
const PROT_EXEC: i32 = 4;
const MAP_PRIVATE: i32 = 2;
const MAP_ANON: i32 = 0x1000;
const PAGE: u64 = 65_536;

/// The trampoline from `tests/jit.rs`: stages up to four arguments on the
/// stack, passes the instance in `x28` and the target in `x4`. `x28` is
/// callee-saved in the platform ABI, so it is kept in the frame and restored.
const TRAMPOLINE: [u32; 13] = [
    0xD101_83FF, // sub sp, sp, #0x60
    0xF900_2BFE, // str x30, [sp, #0x50]
    0xF900_2FFC, // str x28, [sp, #0x58]
    0xF900_03E0,
    0xF900_0BE1,
    0xF900_13E2,
    0xF900_1BE3,
    0xAA05_03FC, // mov x28, x5
    0xD63F_0080, // blr x4
    0xF940_2FFC, // ldr x28, [sp, #0x58]
    0xF940_2BFE, // ldr x30, [sp, #0x50]
    0x9101_83FF, // add sp, sp, #0x60
    0xD65F_03C0, // ret
];

/// Executable memory for one compiled module.
struct Jit {
    ptr: *mut u8,
    len: usize,
}

impl Jit {
    fn new(bytes: &[u8]) -> Jit {
        let len = (bytes.len() + 16383) & !16383;
        let p = unsafe {
            mmap(
                std::ptr::null_mut(),
                len,
                PROT_READ | PROT_WRITE,
                MAP_PRIVATE | MAP_ANON,
                -1,
                0,
            )
        };
        assert!(p as isize != -1, "mmap failed");
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), p as *mut u8, bytes.len());
            assert_eq!(
                mprotect(p, len, PROT_READ | PROT_EXEC),
                0,
                "mprotect failed"
            );
            sys_icache_invalidate(p, len);
        }
        Jit {
            ptr: p as *mut u8,
            len,
        }
    }

    fn address_of(&self, word: u32) -> u64 {
        self.ptr as u64 + word as u64 * 4
    }

    /// Calls a zero-argument function at `word`.
    fn call_at(&self, word: u32, instance: *mut u64) -> u64 {
        let bytes: Vec<u8> = TRAMPOLINE.iter().flat_map(|w| w.to_le_bytes()).collect();
        let tramp = Jit::new(&bytes);
        let f: extern "C" fn(u64, u64, u64, u64, u64, u64) -> u64 =
            unsafe { std::mem::transmute(tramp.ptr) };
        f(0, 0, 0, 0, self.address_of(word), instance as u64)
    }
}

impl Drop for Jit {
    fn drop(&mut self) {
        unsafe {
            let _ = mprotect(self.ptr as *mut c_void, self.len, PROT_READ | PROT_WRITE);
        }
    }
}

thread_local! {
    /// What the program logged, one line per `log_write`.
    static LOG: RefCell<String> = const { RefCell::new(String::new()) };
    /// How many bytes the host gave the memory, so the grow hook can say no.
    static RESERVE: Cell<u64> = const { Cell::new(0) };
}

/// `tindr.log_write(handle, ptr, len)`, the only import a `fn main` program
/// uses. A violation writes the memory trap code, like the interpreter's host.
extern "C" fn log_write(instance: *mut u64, handle: u64, ptr: u64, len: u64) -> u64 {
    unsafe {
        let base = *instance as usize;
        let size = *instance.add(1) as usize;
        let trap = instance.add(3);
        if handle != 1 {
            *trap = 1;
            return 0;
        }
        let (at, len) = (ptr as u32 as usize, len as u32 as usize);
        if at.checked_add(len).is_none_or(|end| end > size) {
            *trap = 1;
            return 0;
        }
        let bytes = std::slice::from_raw_parts((base + at) as *const u8, len);
        match std::str::from_utf8(bytes) {
            Ok(text) => LOG.with(|log| {
                let mut log = log.borrow_mut();
                log.push_str(text);
                log.push('\n');
            }),
            Err(_) => *trap = 1,
        }
    }
    0
}

/// `memory.grow`: the host owns the memory, so it only reports the new size.
/// It returns `-1` when the reserved pages run out.
extern "C" fn grow(instance: *mut u64, delta: u64) -> u64 {
    unsafe {
        let old = *instance.add(1) / PAGE;
        let want = old.saturating_add(delta);
        if want.saturating_mul(PAGE) > RESERVE.with(|r| r.get()) {
            eprintln!(
                "  grow refused: old={old} delta={delta} reserve={}",
                RESERVE.with(|r| r.get()) / PAGE
            );
            return u64::MAX;
        }
        *instance.add(1) = want * PAGE;
        old
    }
}

/// Maps readable and writable pages, zeroed by the kernel.
fn map_memory(bytes: usize) -> *mut u8 {
    let len = (bytes + 16383) & !16383;
    let p = unsafe {
        mmap(
            std::ptr::null_mut(),
            len,
            PROT_READ | PROT_WRITE,
            MAP_PRIVATE | MAP_ANON,
            -1,
            0,
        )
    };
    assert!(p as isize != -1, "mmap failed");
    p as *mut u8
}

fn trap_name(code: u8) -> &'static str {
    match code {
        1 => "out of bounds memory access",
        2 => "unreachable",
        3 => "integer divide by zero",
        4 => "integer overflow",
        5 => "call stack exhausted",
        6 => "undefined element",
        7 => "indirect call type mismatch",
        _ => "unknown trap",
    }
}

/// Runs `wasm` on AOT-compiled code and returns what it logged.
fn run_aot(wasm: &[u8]) -> Result<String, String> {
    let module = varde_wasm::decode(wasm).map_err(|e| format!("decode: {e}"))?;
    varde_wasm::validate(&module).map_err(|e| format!("validate: {e}"))?;
    let program = varde_aot::lower(&module).map_err(|e| e.to_string())?;
    let imports = module
        .imports
        .iter()
        .filter(|i| matches!(i.ty, ExternType::Func(_)))
        .count() as u32;
    let code = varde_aot::aarch64::compile(&program, imports).map_err(|e| e.to_string())?;
    let jit = Jit::new(
        &code
            .words
            .iter()
            .flat_map(|w| w.to_le_bytes())
            .collect::<Vec<_>>(),
    );

    let limits = module
        .memories
        .first()
        .copied()
        .unwrap_or(varde_wasm::Limits { min: 1, max: None });
    // The kernel hands out zeroed pages on first touch, so a large mapping
    // costs nothing until the program grows into it, and the base never moves:
    // the generated code holds it in the instance.
    let reserve_pages = limits.max.unwrap_or(4096).max(limits.min).min(65_536);
    let base = map_memory(reserve_pages as usize * PAGE as usize);
    RESERVE.with(|r| r.set(reserve_pages as u64 * PAGE));
    let memory =
        unsafe { std::slice::from_raw_parts_mut(base, limits.min as usize * PAGE as usize) };

    let mut layout: Layout = runtime::layout(
        &module,
        &code.entries,
        jit.ptr as u64,
        4,
        base as u64,
        memory,
    )
    .map_err(|e| e.to_string())?;

    let mut table: Vec<u64> = Vec::new();
    for import in &module.imports {
        if let ExternType::Func(_) = import.ty {
            let address = if import.module == "tindr" && import.name == "log_write" {
                log_write as *const () as u64
            } else {
                return Err(format!(
                    "import {}.{} is not in the mock",
                    import.module, import.name
                ));
            };
            table.push(address);
        }
    }
    if !table.is_empty() {
        layout.instance[runtime::HOST_TABLE] = table.as_ptr() as u64;
    }
    layout.instance[runtime::GROW] = grow as *const () as u64;

    let entry = module
        .exports
        .iter()
        .find(|e| e.name == "main" && matches!(e.kind, varde_wasm::ExternKind::Func))
        .ok_or("no 'main' export")?
        .index;
    let word = code.entries[entry as usize].ok_or("main is an import")?;

    LOG.with(|log| log.borrow_mut().clear());
    jit.call_at(word, layout.instance.as_mut_ptr());
    let trap = layout.trap();
    if trap != 0 {
        return Err(format!("trap: {}", trap_name(trap)));
    }

    if let Some(live) = module
        .exports
        .iter()
        .find(|e| e.name == "varde_live" && matches!(e.kind, varde_wasm::ExternKind::Func))
    {
        let word = code.entries[live.index as usize].ok_or("varde_live is an import")?;
        let room = jit.call_at(word, layout.instance.as_mut_ptr());
        if room as i32 != 0 {
            return Err(format!("objects still alive after main: {}", room as i32));
        }
    }
    Ok(LOG.with(|log| log.borrow().clone()))
}

#[test]
fn every_run_test_matches_the_interpreter() {
    if !cfg!(target_arch = "aarch64") {
        eprintln!("skipping: the driver calls native ARM64 code");
        return;
    }
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/run");
    let mut ran = 0;
    let mut failures = Vec::new();
    for entry in std::fs::read_dir(&dir).expect("tests/run exists") {
        let path = entry.expect("readable entry").path();
        if path.extension().is_none_or(|e| e != "varde") {
            continue;
        }
        ran += 1;
        let name = path
            .file_name()
            .expect("name")
            .to_string_lossy()
            .into_owned();
        let src = match std::fs::read_to_string(&path) {
            Ok(src) => src,
            Err(e) => {
                failures.push(format!("{name}: {e}"));
                continue;
            }
        };
        let wasm = match varde_cli::compile(&src) {
            Ok(wasm) => wasm,
            Err(errors) => {
                failures.push(format!(
                    "{name}: {}",
                    errors
                        .iter()
                        .map(|d| d.render(&name, &src))
                        .collect::<Vec<_>>()
                        .join("\n")
                ));
                continue;
            }
        };
        let interpreted = varde_host_mock::run(&wasm)
            .map(|o| o.log)
            .map_err(|e| format!("interpreter: {e}"));
        let aot = run_aot(&wasm).map_err(|e| format!("aot: {e}"));
        match (&interpreted, &aot) {
            (Ok(a), Ok(b)) if a == b => println!("ok   {name}"),
            (Ok(a), Ok(b)) => failures.push(format!(
                "{name}: interpreter logged {a:?}, AOT logged {b:?}"
            )),
            (Err(a), Err(b)) => failures.push(format!("{name}: {a}; {b}")),
            (Err(a), Ok(_)) => failures.push(format!("{name}: {a}")),
            (Ok(_), Err(b)) => failures.push(format!("{name}: {b}")),
        }
    }
    assert!(ran >= 40, "found only {ran} run tests in {}", dir.display());
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
