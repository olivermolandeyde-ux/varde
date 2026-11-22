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

/// The most arguments one call can carry: six of each class in registers and
/// eight more on the stack (D61). The driver lays them out in that order, so
/// the trampoline can find each class where the convention puts it.
const REG_ARGS: usize = 6;
const FLOAT_ARGS: usize = 6;
const STACK_ARGS: usize = 8;
const MAX_ARGS: usize = 2 * REG_ARGS + STACK_ARGS;
/// The call context: the out pair, the target, the instance, then the argument
/// array. It is one heap allocation passed as a real pointer, because the
/// generated code is opaque to the optimiser and anything smuggled through an
/// integer can be treated as dead before the call has read it.
const OUT_INT: usize = 0;
const OUT_FLOAT: usize = 1;
const TARGET: usize = 2;
const INSTANCE_WORD: usize = 3;
const ARGS_AT: usize = 4;
const CALL_WORDS: usize = ARGS_AT + MAX_ARGS;

/// Calls the target named in the context: the out buffer, the target, the
/// instance and the argument array, in that order. The array is laid out the way
/// the convention passes arguments (D61): six integers, six floats and then the
/// stack arguments, which are copied into the outgoing slots the callee reads.
/// `x0` and `d0` go into the out buffer so both result classes can be read.
const TRAMPOLINE: &[u32] = &[
    0xA9BE_7BFD, // stp x29, x30, [sp, #-32]!
    0x9100_03FD, // mov x29, sp
    0xF900_0BF3, // str x19, [sp, #16]
    0xF900_0FFC, // str x28, [sp, #24]   (callee-saved in the platform ABI)
    0xAA00_03F3, // mov x19, x0          (context)
    0xF940_0A6A, // ldr x10, [x19, #16]   (target)
    0xF940_0E69, // ldr x9, [x19, #24]    (instance)
    0xAA09_03FC, // mov x28, x9
    0x9100_826B, // add x11, x19, #32     (argument array)
    0xD102_03FF, // sub sp, sp, #0x80     (eight stack slots)
    0xF940_316C, // ldr x12, [x11, #96]
    0xF900_03EC, // str x12, [sp]
    0xF940_356C, // ldr x12, [x11, #104]
    0xF900_0BEC, // str x12, [sp, #16]
    0xF940_396C, // ldr x12, [x11, #112]
    0xF900_13EC, // str x12, [sp, #32]
    0xF940_3D6C, // ldr x12, [x11, #120]
    0xF900_1BEC, // str x12, [sp, #48]
    0xF940_416C, // ldr x12, [x11, #128]
    0xF900_23EC, // str x12, [sp, #64]
    0xF940_456C, // ldr x12, [x11, #136]
    0xF900_2BEC, // str x12, [sp, #80]
    0xF940_496C, // ldr x12, [x11, #144]
    0xF900_33EC, // str x12, [sp, #96]
    0xF940_4D6C, // ldr x12, [x11, #152]
    0xF900_3BEC, // str x12, [sp, #112]
    0xF940_0160, // ldr x0, [x11]
    0xF940_0561, // ldr x1, [x11, #8]
    0xF940_0962, // ldr x2, [x11, #16]
    0xF940_0D63, // ldr x3, [x11, #24]
    0xF940_1164, // ldr x4, [x11, #32]
    0xF940_1565, // ldr x5, [x11, #40]
    0xFD40_1960, // ldr d0, [x11, #48]
    0xFD40_1D61, // ldr d1, [x11, #56]
    0xFD40_2162, // ldr d2, [x11, #64]
    0xFD40_2563, // ldr d3, [x11, #72]
    0xFD40_2964, // ldr d4, [x11, #80]
    0xFD40_2D65, // ldr d5, [x11, #88]
    0xD63F_0140, // blr x10
    0xF900_0260, // str x0, [x19]         (the integer result)
    0xFD00_0660, // str d0, [x19, #8]     (the float result)
    0x9100_03BF, // mov sp, x29
    0xF940_0BF3, // ldr x19, [sp, #16]
    0xF940_0FFC, // ldr x28, [sp, #24]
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

    /// The run-time address of a word offset in the generated code.
    fn address_of(&self, word: u32) -> u64 {
        self.ptr as u64 + word as u64 * 4
    }

    /// Calls the function the context names and returns `x0` and the bits of
    /// `d0`, which the trampoline leaves in the first two words.
    fn call_at(&self, tramp: &Jit, ctx: &mut [u64]) -> (u64, u64) {
        type F = extern "C" fn(*mut u64) -> u64;
        let f: F = unsafe { std::mem::transmute(tramp.ptr) };
        f(ctx.as_mut_ptr());
        (ctx[OUT_INT], ctx[OUT_FLOAT])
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
    /// The call context the trampoline reads and writes (see `ARGS_AT`).
    call: Box<[u64; CALL_WORDS]>,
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
            call: Box::new([0u64; CALL_WORDS]),
        })
    }

    /// Installs the lowest stack address the code may use (instance word 2).
    /// The driver leaves it at 0, which disables the check.
    pub fn set_stack_limit(&mut self, limit: u64) {
        self.layout.instance[varde_aot::runtime::STACK_LIMIT] = limit;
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
        // The argument array holds the first six integers, the first six floats
        // and then the stack arguments, in the order the convention uses (D61).
        self.call.fill(0);
        let (mut ints, mut floats, mut stack) = (0usize, 0usize, 0usize);
        let fun = self.module.funcs[index as usize] as usize;
        for (bits, ty) in args.iter().zip(&self.module.types[fun].params) {
            match ty {
                varde_wasm::ValType::F32 | varde_wasm::ValType::F64 if floats < FLOAT_ARGS => {
                    self.call[ARGS_AT + REG_ARGS + floats] = *bits;
                    floats += 1;
                }
                varde_wasm::ValType::F32 | varde_wasm::ValType::F64 if stack < STACK_ARGS => {
                    self.call[ARGS_AT + 2 * REG_ARGS + stack] = *bits;
                    stack += 1;
                }
                _ if ints < REG_ARGS => {
                    self.call[ARGS_AT + ints] = *bits;
                    ints += 1;
                }
                _ => {
                    if stack < STACK_ARGS {
                        self.call[ARGS_AT + 2 * REG_ARGS + stack] = *bits;
                        stack += 1;
                    }
                }
            }
        }
        self.layout.instance[3] = 0;
        self.call[TARGET] = self.jit.address_of(word);
        self.call[INSTANCE_WORD] = self.layout.instance.as_mut_ptr() as u64;
        let (x0, d0) = self.jit.call_at(&self.tramp, &mut self.call[..]);
        let trap = self.layout.trap();
        if trap != 0 {
            return Err(format!("trap {trap}"));
        }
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
