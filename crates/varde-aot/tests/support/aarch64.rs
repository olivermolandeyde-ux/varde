// SPDX-License-Identifier: Apache-2.0
//! Native (ARM64) driver for the specification corpus.
//!
//! One module is compiled once, mapped once and then called for every
//! assertion in the `.wast` file, so a corpus run does not pay for the
//! compilation per action.

use std::ffi::c_void;

use varde_wasm::Value;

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

thread_local! {
    /// The growing module's maximum, in pages.
    static GROW_LIMIT: std::cell::Cell<u64> = const { std::cell::Cell::new(4096) };
}

/// The most arguments one call can carry. The platform ABI passes eight values
/// in registers, and one of them is the context pointer.
const MAX_ARGS: usize = 7;

/// Stages up to seven arguments in the caller's frame, takes the out buffer,
/// the target and the instance from the context in `x0`, and stores `x0` and
/// `d0` into the out buffer so both an integer and a float result can be read.
const TRAMPOLINE: [u32; 23] = [
    0xA9BE_7BFD, // stp x29, x30, [sp, #-32]!
    0x9100_03FD, // mov x29, sp
    0xF900_0BF3, // str x19, [sp, #16]
    0xAA00_03F3, // mov x19, x0        (context)
    0xD101_C3FF, // sub sp, sp, #0x70
    0xF900_03E1, // str x1, [sp]
    0xF900_0BE2, // str x2, [sp, #16]
    0xF900_13E3, // str x3, [sp, #32]
    0xF900_1BE4, // str x4, [sp, #48]
    0xF900_23E5, // str x5, [sp, #64]
    0xF900_2BE6, // str x6, [sp, #80]
    0xF900_33E7, // str x7, [sp, #96]
    0xF940_0664, // ldr x4, [x19, #8]   (target)
    0xF940_0A69, // ldr x9, [x19, #16]  (instance)
    0xAA09_03FC, // mov x28, x9
    0xF940_0273, // ldr x19, [x19]      (out buffer)
    0xD63F_0080, // blr x4
    0xF900_0260, // str x0, [x19]
    0xFD00_0660, // str d0, [x19, #8]
    0x9100_03BF, // mov sp, x29
    0xF940_0BF3, // ldr x19, [sp, #16]
    0xA8C2_7BFD, // ldp x29, x30, [sp], #32
    0xD65F_03C0, // ret
];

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
        assert!(p as isize != -1, "mmap failed for {len} code bytes");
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

    /// Calls the function at `word` and returns `x0` and the bits of `d0`.
    fn call_at(&self, tramp: &Jit, word: u32, args: &[u64], instance: *mut u64) -> (u64, u64) {
        type F = extern "C" fn(u64, u64, u64, u64, u64, u64, u64, u64) -> u64;
        let f: F = unsafe { std::mem::transmute(tramp.ptr) };
        let mut a = [0u64; MAX_ARGS];
        for (i, v) in args.iter().take(MAX_ARGS).enumerate() {
            a[i] = *v;
        }
        let mut out = [0u64; 2];
        let context = [
            out.as_mut_ptr() as u64,
            self.address_of(word),
            instance as u64,
        ];
        f(
            context.as_ptr() as u64,
            a[0],
            a[1],
            a[2],
            a[3],
            a[4],
            a[5],
            a[6],
        );
        (out[0], out[1])
    }
}

impl Drop for Jit {
    fn drop(&mut self) {
        unsafe {
            let _ = mprotect(self.ptr as *mut c_void, self.len, PROT_READ | PROT_WRITE);
        }
    }
}

/// One module, compiled and instantiated, ready for calls.
pub struct Native {
    module: varde_wasm::Module<'static>,
    code: varde_aot::aarch64::Code,
    jit: Jit,
    tramp: Jit,
    layout: varde_aot::runtime::Layout,
}

impl Native {
    pub fn new(wasm: &[u8]) -> Result<Native, String> {
        // The module borrows its bytes; the driver keeps the module for the
        // whole corpus file, so the bytes have to outlive this call.
        let bytes: &'static [u8] = Box::leak(wasm.to_vec().into_boxed_slice());
        let module = varde_wasm::decode(bytes).map_err(|e| format!("decode: {e}"))?;
        varde_wasm::validate(&module).map_err(|e| format!("validate: {e}"))?;
        if let Some(import) = module.imports.first() {
            return Err(format!(
                "the module imports {}.{}",
                import.module, import.name
            ));
        }
        let program = varde_aot::lower(&module).map_err(|e| e.to_string())?;
        let code = varde_aot::aarch64::compile(&program, 0).map_err(|e| e.to_string())?;
        // A module without functions emits no code at all, and mapping zero
        // bytes fails; one `ret` is enough for it.
        let mut text: Vec<u8> = code.words.iter().flat_map(|w| w.to_le_bytes()).collect();
        if text.is_empty() {
            text.extend_from_slice(&0xD65F_03C0u32.to_le_bytes());
        }
        let jit = Jit::new(&text);
        let tramp = Jit::new(
            &TRAMPOLINE
                .iter()
                .flat_map(|w| w.to_le_bytes())
                .collect::<Vec<_>>(),
        );
        let limits = module
            .memories
            .first()
            .copied()
            .unwrap_or(varde_wasm::Limits { min: 1, max: None });
        // `(memory 0 0)` asks for no pages at all, and mapping zero bytes
        // fails, so the driver always keeps one page of address space.
        let reserve = limits.max.unwrap_or(4096).max(limits.min).clamp(1, 65_536);
        let base = unsafe {
            mmap(
                std::ptr::null_mut(),
                reserve as usize * PAGE as usize,
                PROT_READ | PROT_WRITE,
                MAP_PRIVATE | MAP_ANON,
                -1,
                0,
            )
        };
        assert!(base as isize != -1, "mmap failed for {reserve} pages");
        let base = base as *mut u8;
        let memory =
            unsafe { std::slice::from_raw_parts_mut(base, limits.min as usize * PAGE as usize) };
        let mut layout = varde_aot::runtime::layout(
            &module,
            &code.entries,
            jit.ptr as u64,
            4,
            base as u64,
            memory,
        )
        .map_err(|e| e.to_string())?;
        layout.instance[varde_aot::runtime::GROW] = grow as *const () as u64;
        GROW_LIMIT.with(|l| l.set(reserve as u64));
        Ok(Native {
            module,
            code,
            jit,
            tramp,
            layout,
        })
    }

    /// Calls an exported function; `args` are the raw bits of the values.
    pub fn invoke(&mut self, name: &str, args: &[u64]) -> Result<Vec<Value>, String> {
        let index = self
            .module
            .exports
            .iter()
            .find(|e| e.name == name && matches!(e.kind, varde_wasm::ExternKind::Func))
            .ok_or_else(|| format!("no export named {name}"))?
            .index;
        let word = self.code.entries[index as usize].ok_or("the export is an import")?;
        if args.len() > MAX_ARGS {
            return Err(format!(
                "{} arguments is more than one call carries",
                args.len()
            ));
        }
        self.layout.instance[3] = 0;
        let (x0, d0) = self
            .jit
            .call_at(&self.tramp, word, args, self.layout.instance.as_mut_ptr());
        let trap = self.layout.trap();
        if trap != 0 {
            return Err(format!("trap {trap}"));
        }
        let fun = self.module.funcs[index as usize] as usize;
        let mut out = Vec::new();
        for ty in &self.module.types[fun].results {
            out.push(match ty {
                varde_wasm::ValType::I32 => Value::I32(x0 as i32),
                varde_wasm::ValType::I64 => Value::I64(x0 as i64),
                varde_wasm::ValType::F32 => Value::F32(d0 as u32),
                varde_wasm::ValType::F64 => Value::F64(d0),
            });
        }
        Ok(out)
    }
}

/// The corpus needs `memory.grow` to say no instead of moving the mapping.
extern "C" fn grow(instance: *mut u64, delta: u64) -> u64 {
    unsafe {
        let old = *instance.add(1) / PAGE;
        if old.saturating_add(delta) > GROW_LIMIT.with(|l| l.get()) {
            return u64::MAX;
        }
        *instance.add(1) = (old + delta) * PAGE;
        old
    }
}
