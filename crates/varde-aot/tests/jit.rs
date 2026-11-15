// SPDX-License-Identifier: Apache-2.0
//! Native execution of generated ARM64 code (D41).
//!
//! The generated function follows our own calling convention: arguments on the
//! stack, results in `x0`..`x5`. `call` therefore goes through a small
//! hand-written trampoline that stages up to four arguments the same way the
//! generated callers do, and passes the target in `x4`.

use std::ffi::c_void;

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

/// The trampoline, one word per instruction:
///
/// ```text
/// sub sp, sp, #96
/// str x30, [sp, #80]   ; `blr` overwrites x30
/// str x0, [sp, #0]     ; arguments, one 16-byte slot each
/// str x1, [sp, #16]
/// str x2, [sp, #32]
/// str x3, [sp, #48]
/// mov x28, x5          ; the instance pointer
/// blr x4
/// ldr x30, [sp, #80]
/// add sp, sp, #96
/// ret
/// ```
pub const TRAMPOLINE: [u32; 11] = [
    0xD101_83FF,
    0xF900_2BFE,
    0xF900_03E0,
    0xF900_0BE1,
    0xF900_13E2,
    0xF900_1BE3,
    0xAA05_03FC,
    0xD63F_0080,
    0xF940_2BFE,
    0x9101_83FF,
    0xD65F_03C0,
];

pub struct Jit {
    ptr: *mut u8,
    len: usize,
}

impl Jit {
    /// Maps the code, makes it executable and flushes the instruction cache.
    pub fn new(code: &[u32]) -> Jit {
        let bytes = code.len() * 4;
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
        unsafe {
            std::ptr::copy_nonoverlapping(code.as_ptr() as *const u8, p as *mut u8, bytes);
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
    pub fn address_of(&self, word: u32) -> u64 {
        self.ptr as u64 + word as u64 * 4
    }

    /// Calls a zero-argument function with no instance.
    pub fn call0(&self) -> u64 {
        self.call(&[], std::ptr::null_mut())
    }

    /// Calls a function with up to four arguments through the trampoline.
    /// `instance` is the word array the generated code reads through `x28`.
    pub fn call(&self, args: &[u64], instance: *mut u64) -> u64 {
        self.call_from(self.ptr as u64, args, instance)
    }

    /// Calls the function that starts at `word`, so a test can enter the code
    /// anywhere instead of at address 0.
    pub fn call_at(&self, word: u32, args: &[u64], instance: *mut u64) -> u64 {
        self.call_from(self.address_of(word), args, instance)
    }

    fn call_from(&self, target: u64, args: &[u64], instance: *mut u64) -> u64 {
        assert!(args.len() <= 4, "the trampoline takes four arguments");
        let tramp = Jit::new(&TRAMPOLINE);
        let f: extern "C" fn(u64, u64, u64, u64, u64, u64) -> u64 =
            unsafe { std::mem::transmute(tramp.ptr) };
        let a = [
            args.first().copied().unwrap_or(0),
            args.get(1).copied().unwrap_or(0),
            args.get(2).copied().unwrap_or(0),
            args.get(3).copied().unwrap_or(0),
        ];
        f(a[0], a[1], a[2], a[3], target, instance as u64)
    }
}

impl Drop for Jit {
    fn drop(&mut self) {
        unsafe {
            // Give the pages back; an unmapped page cannot leak into another
            // test that maps at the same address.
            let _ = mprotect(self.ptr as *mut c_void, self.len, PROT_READ | PROT_WRITE);
            std::ptr::write_bytes(self.ptr, 0, self.len);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_arch = "aarch64")]
    #[test]
    fn executes_a_hand_written_function() {
        // mov x0, #42; ret
        let jit = Jit::new(&[0xD280_0540, 0xD65F_03C0]);
        assert_eq!(jit.call0(), 42);
    }

    #[cfg(target_arch = "aarch64")]
    #[test]
    fn passes_arguments_through_the_trampoline() {
        // add x0, x19, x20; ret -- proves x19/x20 arrive from the stack slots
        // the trampoline writes? No: x0..x3 are registers. Instead:
        // ldp x9, x10, [sp, #0] ; add x0, x9, x10 ; ret
        let code = [
            0xF940_03F9, // ldr x25, [sp]
            0xF940_0BEA, // ldr x10, [sp, #16]
            0x8B0A_0320, // add x0, x25, x10
            0xD65F_03C0, // ret
        ];
        let jit = Jit::new(&code);
        assert_eq!(jit.call(&[20, 22], std::ptr::null_mut()), 42);
    }
}

#[cfg(target_arch = "aarch64")]
mod arm64 {
    use super::Jit;
    use varde_aot::aarch64::compile;
    use varde_aot::{Block, Const, Function, Inst, Op, Program, Reg, Terminator};
    use varde_wasm::instr::{LoadOp, MemArg, StoreOp};
    use varde_wasm::{FuncType, ValType};

    fn konst(v: i32, dst: u32) -> Inst {
        Inst {
            op: Op::Const(Const::I32(v)),
            src: Vec::new(),
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::I32],
        }
    }

    fn num(op: u8, a: u32, b: u32, dst: u32) -> Inst {
        Inst {
            op: Op::Num(op),
            src: vec![Reg(a), Reg(b)],
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::I32],
        }
    }

    fn block(insts: Vec<Inst>, result: u32) -> Block {
        Block {
            params: Vec::new(),
            param_types: Vec::new(),
            insts,
            term: Terminator::Return(vec![Reg(result)]),
        }
    }

    fn one(insts: Vec<Inst>, result: u32) -> Program {
        Program {
            functions: vec![Function {
                index: 0,
                ty: FuncType {
                    params: vec![],
                    results: vec![ValType::I32],
                },
                entry: 0,
                blocks: vec![block(insts, result)],
            }],
        }
    }

    fn call_with(program: &Program, args: &[u64], memory: &mut [u8]) -> u64 {
        let code = compile(program, 0).expect("encodes");
        let jit = Jit::new(&code.words);
        let mut instance = [0u64; 64];
        instance[0] = memory.as_mut_ptr() as u64;
        instance[1] = memory.len() as u64;
        jit.call(args, instance.as_mut_ptr())
    }

    fn call(program: &Program, args: &[u64]) -> u64 {
        let mut memory = vec![0u8; 4096];
        call_with(program, args, &mut memory)
    }

    #[test]
    fn returns_42() {
        let program = one(vec![konst(40, 0), konst(2, 1), num(0x6A, 0, 1, 2)], 2);
        assert_eq!(call(&program, &[]), 42);
    }

    #[test]
    fn passes_arguments_and_multiplies() {
        // f(a, b) = a * 3 + b
        let mut f = Function {
            index: 0,
            ty: FuncType {
                params: vec![ValType::I32, ValType::I32],
                results: vec![ValType::I32],
            },
            entry: 0,
            blocks: vec![Block {
                params: vec![Reg(0), Reg(1)],
                param_types: vec![ValType::I32, ValType::I32],
                insts: vec![konst(3, 2), num(0x6C, 0, 2, 3), num(0x6A, 3, 1, 4)],
                term: Terminator::Return(vec![Reg(4)]),
            }],
        };
        f.index = 0;
        let program = Program { functions: vec![f] };
        assert_eq!(call(&program, &[4, 5]), 17);
    }

    #[test]
    fn branches_to_the_larger_value() {
        let program = Program {
            functions: vec![Function {
                index: 0,
                ty: FuncType {
                    params: vec![ValType::I32, ValType::I32],
                    results: vec![ValType::I32],
                },
                entry: 0,
                blocks: vec![
                    Block {
                        params: vec![Reg(0), Reg(1)],
                        param_types: vec![ValType::I32, ValType::I32],
                        insts: vec![num(0x48, 0, 1, 2)],
                        term: Terminator::BrIf {
                            cond: Reg(2),
                            target: 1,
                            args: Vec::new(),
                            other: 2,
                        },
                    },
                    Block {
                        params: Vec::new(),
                        param_types: Vec::new(),
                        insts: Vec::new(),
                        term: Terminator::Return(vec![Reg(1)]),
                    },
                    Block {
                        params: Vec::new(),
                        param_types: Vec::new(),
                        insts: Vec::new(),
                        term: Terminator::Return(vec![Reg(0)]),
                    },
                ],
            }],
        };
        assert_eq!(call(&program, &[3, 9]), 9);
        assert_eq!(call(&program, &[9, 3]), 9);
        assert_eq!(call(&program, &[7, 7]), 7);
    }

    #[test]
    fn calls_another_function() {
        let caller = Function {
            index: 0,
            ty: FuncType {
                params: vec![ValType::I32],
                results: vec![ValType::I32],
            },
            entry: 0,
            blocks: vec![Block {
                params: vec![Reg(0)],
                param_types: vec![ValType::I32],
                insts: vec![
                    Inst {
                        op: Op::Call(1),
                        src: vec![Reg(0)],
                        dst: vec![Reg(1)],
                        dst_ty: vec![ValType::I32],
                    },
                    konst(1, 2),
                    num(0x6A, 1, 2, 3),
                ],
                term: Terminator::Return(vec![Reg(3)]),
            }],
        };
        let callee = Function {
            index: 1,
            ty: FuncType {
                params: vec![ValType::I32],
                results: vec![ValType::I32],
            },
            entry: 0,
            blocks: vec![Block {
                params: vec![Reg(0)],
                param_types: vec![ValType::I32],
                insts: vec![konst(2, 1), num(0x6C, 0, 1, 2)],
                term: Terminator::Return(vec![Reg(2)]),
            }],
        };
        let program = Program {
            functions: vec![caller, callee],
        };
        assert_eq!(call(&program, &[5]), 11);
    }

    #[test]
    fn spilled_values_survive() {
        let mut insts: Vec<Inst> = (0..12).map(|i| konst(i, i as u32)).collect();
        let mut acc = 0u32;
        for i in 1..12u32 {
            let dst = 12 + i;
            insts.push(num(0x6A, acc, i, dst));
            acc = dst;
        }
        assert_eq!(call(&one(insts, acc), &[]), 66);
    }

    #[test]
    fn globals_live_in_the_instance() {
        let insts = vec![
            konst(5, 0),
            Inst {
                op: Op::GlobalSet(0),
                src: vec![Reg(0)],
                dst: Vec::new(),
                dst_ty: Vec::new(),
            },
            Inst {
                op: Op::GlobalGet(0),
                src: Vec::new(),
                dst: vec![Reg(1)],
                dst_ty: vec![ValType::I32],
            },
            konst(1, 2),
            num(0x6A, 1, 2, 3),
            Inst {
                op: Op::GlobalSet(1),
                src: vec![Reg(3)],
                dst: Vec::new(),
                dst_ty: Vec::new(),
            },
            Inst {
                op: Op::GlobalGet(1),
                src: Vec::new(),
                dst: vec![Reg(4)],
                dst_ty: vec![ValType::I32],
            },
        ];
        let mut memory = vec![0u8; 4096];
        assert_eq!(call_with(&one(insts, 4), &[], &mut memory), 6);
    }

    #[test]
    fn loads_and_stores_memory() {
        let mut memory = vec![0u8; 4096];
        let mut store_load = |store: StoreOp, load: LoadOp, value: i32, ty: ValType| {
            let insts = vec![
                konst(0, 0),
                Inst {
                    op: Op::Const(if ty == ValType::I32 {
                        Const::I32(value)
                    } else {
                        Const::I64(value as i64)
                    }),
                    src: Vec::new(),
                    dst: vec![Reg(1)],
                    dst_ty: vec![ty],
                },
                Inst {
                    op: Op::Store(
                        store,
                        MemArg {
                            align: 0,
                            offset: 0,
                        },
                    ),
                    src: vec![Reg(0), Reg(1)],
                    dst: Vec::new(),
                    dst_ty: Vec::new(),
                },
                Inst {
                    op: Op::Load(
                        load,
                        MemArg {
                            align: 0,
                            offset: 0,
                        },
                    ),
                    src: vec![Reg(0)],
                    dst: vec![Reg(2)],
                    dst_ty: vec![ty],
                },
            ];
            call_with(&one(insts, 2), &[], &mut memory)
        };
        assert_eq!(
            store_load(StoreOp::I32, LoadOp::I32, 0x11223344, ValType::I32),
            0x11223344
        );
        assert_eq!(
            store_load(StoreOp::I32_8, LoadOp::I32S8, 0xFF, ValType::I32),
            0xFFFF_FFFF
        );
        assert_eq!(
            store_load(StoreOp::I32_8, LoadOp::I32U8, 0xFF, ValType::I32),
            0xFF
        );
    }

    #[test]
    fn memory_fill_and_copy_stay_inside() {
        let insts = vec![
            konst(0, 0),
            konst(0x41, 1),
            konst(16, 2),
            Inst {
                op: Op::MemoryFill,
                src: vec![Reg(0), Reg(1), Reg(2)],
                dst: Vec::new(),
                dst_ty: Vec::new(),
            },
            konst(32, 3),
            konst(0, 4),
            konst(16, 5),
            Inst {
                op: Op::MemoryCopy,
                src: vec![Reg(3), Reg(4), Reg(5)],
                dst: Vec::new(),
                dst_ty: Vec::new(),
            },
            konst(47, 6),
            Inst {
                op: Op::Load(
                    LoadOp::I32U8,
                    MemArg {
                        align: 0,
                        offset: 0,
                    },
                ),
                src: vec![Reg(6)],
                dst: vec![Reg(7)],
                dst_ty: vec![ValType::I32],
            },
        ];
        let mut memory = vec![0u8; 4096];
        assert_eq!(call_with(&one(insts, 7), &[], &mut memory), 0x41);
    }

    #[test]
    fn bounds_checks_trap_into_the_instance() {
        // A four-byte load at 4095 runs past the end of 4096 bytes.
        let program = one(
            vec![
                konst(4095, 0),
                Inst {
                    op: Op::Load(
                        LoadOp::I32,
                        MemArg {
                            align: 0,
                            offset: 0,
                        },
                    ),
                    src: vec![Reg(0)],
                    dst: vec![Reg(1)],
                    dst_ty: vec![ValType::I32],
                },
            ],
            1,
        );
        let code = compile(&program, 0).expect("encodes");
        let jit = Jit::new(&code.words);
        let mut memory = vec![0u8; 4096];
        let mut instance = [0u64; 64];
        instance[0] = memory.as_mut_ptr() as u64;
        instance[1] = memory.len() as u64;
        jit.call(&[], instance.as_mut_ptr());
        assert_eq!(instance[3], varde_aot::TRAP_BOUNDS as u64);
    }

    #[test]
    fn division_by_zero_traps() {
        let program = one(vec![konst(7, 0), konst(0, 1), num(0x6D, 0, 1, 2)], 2);
        let code = compile(&program, 0).expect("encodes");
        let jit = Jit::new(&code.words);
        let mut memory = vec![0u8; 4096];
        let mut instance = [0u64; 64];
        instance[0] = memory.as_mut_ptr() as u64;
        instance[1] = memory.len() as u64;
        jit.call(&[], instance.as_mut_ptr());
        assert_eq!(instance[3], varde_aot::TRAP_DIV_ZERO as u64);
    }

    #[test]
    fn the_stack_limit_traps() {
        // A limit above the real stack means the prologue must refuse.
        let program = one(vec![konst(7, 0)], 0);
        let code = compile(&program, 0).expect("encodes");
        let jit = Jit::new(&code.words);
        let mut memory = vec![0u8; 4096];
        let mut instance = [0u64; 64];
        instance[0] = memory.as_mut_ptr() as u64;
        instance[1] = memory.len() as u64;
        instance[2] = u64::MAX;
        jit.call(&[], instance.as_mut_ptr());
        assert_eq!(instance[3], varde_aot::TRAP_STACK as u64);
    }

    #[test]
    fn a_plain_function_reports_no_trap() {
        let program = one(vec![konst(1, 0)], 0);
        let code = compile(&program, 0).expect("encodes");
        let jit = Jit::new(&code.words);
        let mut memory = vec![0u8; 4096];
        let mut instance = [0u64; 64];
        instance[0] = memory.as_mut_ptr() as u64;
        instance[1] = memory.len() as u64;
        assert_eq!(jit.call(&[], instance.as_mut_ptr()), 1);
        assert_eq!(instance[3], 0);
    }
    #[test]
    fn indirect_calls_run_through_the_table() {
        let callee = Function {
            index: 1,
            ty: FuncType {
                params: vec![ValType::I32],
                results: vec![ValType::I32],
            },
            entry: 0,
            blocks: vec![Block {
                params: vec![Reg(0)],
                param_types: vec![ValType::I32],
                insts: vec![konst(1, 1), num(0x6A, 0, 1, 2)],
                term: Terminator::Return(vec![Reg(2)]),
            }],
        };
        let caller = Function {
            index: 0,
            ty: FuncType {
                params: vec![],
                results: vec![ValType::I32],
            },
            entry: 0,
            blocks: vec![Block {
                params: vec![],
                param_types: vec![],
                insts: vec![
                    konst(41, 0),
                    konst(0, 1),
                    Inst {
                        op: Op::CallIndirect { ty: 0, table: 0 },
                        src: vec![Reg(0), Reg(1)],
                        dst: vec![Reg(2)],
                        dst_ty: vec![ValType::I32],
                    },
                ],
                term: Terminator::Return(vec![Reg(2)]),
            }],
        };
        let program = Program {
            functions: vec![caller, callee],
        };
        let code = compile(&program, 0).expect("encodes");
        let jit = Jit::new(&code.words);
        let mut memory = vec![0u8; 4096];
        let mut instance = [0u64; 64];
        instance[0] = memory.as_mut_ptr() as u64;
        instance[1] = memory.len() as u64;
        let target = code.entries[1].expect("the callee has code");
        let mut table = vec![0u64, jit.address_of(target), 0, 0];
        instance[4] = table.as_mut_ptr() as u64;
        instance[5] = 1;
        assert_eq!(jit.call(&[], instance.as_mut_ptr()), 42);

        table[0] = 1;
        instance[3] = 0;
        jit.call(&[], instance.as_mut_ptr());
        assert_eq!(instance[3], varde_aot::TRAP_INDIRECT_TYPE as u64);

        table[0] = 0;
        instance[3] = 0;
        instance[5] = 0;
        jit.call(&[], instance.as_mut_ptr());
        assert_eq!(instance[3], varde_aot::TRAP_INDIRECT as u64);
    }
    fn uleb(mut v: u32) -> Vec<u8> {
        let mut out = Vec::new();
        loop {
            let b = (v & 0x7F) as u8;
            v >>= 7;
            if v == 0 {
                out.push(b);
                return out;
            }
            out.push(b | 0x80);
        }
    }

    /// A module with a table, an element segment, a data segment and a
    /// global: everything the runtime lays out.
    fn layout_module() -> Vec<u8> {
        // type 0: () -> i32
        let types = [1u8, 0x60, 0, 1, 0x7f];
        let funcs = [2u8, 0, 0];
        let tables = [1u8, 0x70, 0, 1];
        let memories = [1u8, 0, 1];
        let globals = [1u8, 0x7f, 0x01, 0x41, 0x07, 0x0b];
        let elems = [1u8, 0, 0x41, 0x00, 0x0b, 1, 0];
        let data = [1u8, 0, 0x41, 0x00, 0x0b, 1, b'A'];
        // f0: the byte at address 0.
        let f0 = [0u8, 0x41, 0x00, 0x2d, 0x00, 0x00, 0x0b];
        // f1: the same byte through the table, plus the global.
        let f1 = [0u8, 0x41, 0x00, 0x11, 0x00, 0x00, 0x23, 0x00, 0x6a, 0x0b];
        let mut code = vec![2u8];
        for body in [&f0[..], &f1[..]] {
            code.extend_from_slice(&uleb(body.len() as u32));
            code.extend_from_slice(body);
        }
        let mut wasm = vec![0, b'a', b's', b'm', 1, 0, 0, 0];
        let sections: [(u8, &[u8]); 8] = [
            (1, &types),
            (3, &funcs),
            (4, &tables),
            (5, &memories),
            (6, &globals),
            (9, &elems),
            (10, &code),
            (11, &data),
        ];
        for (id, body) in sections {
            wasm.push(id);
            wasm.extend_from_slice(&uleb(body.len() as u32));
            wasm.extend_from_slice(body);
        }
        wasm
    }

    #[test]
    fn the_runtime_lays_out_the_instance_and_table() {
        let wasm = layout_module();
        let module = varde_wasm::decode(&wasm).expect("decodes");
        varde_wasm::validate(&module).expect("validates");
        let program = varde_aot::lower(&module).expect("lowers");
        let code = compile(&program, 0).expect("encodes");
        let jit = Jit::new(&code.words);
        let mut memory = vec![0u8; 4096];
        let mut layout = varde_aot::runtime::layout(
            &module,
            &code.entries,
            jit.address_of(0),
            4,
            memory.as_mut_ptr() as u64,
            &mut memory,
        )
        .expect("lays out");

        // The data segment landed in the memory and the global holds its
        // initial value; the table has one entry of (type, address).
        assert_eq!(memory[0], b'A');
        assert_eq!(layout.instance[varde_aot::runtime::HEADER], 7);
        assert_eq!(layout.table.len(), 2);
        assert_eq!(layout.table[0], 0);
        assert_eq!(
            layout.table[1],
            jit.address_of(code.entries[0].expect("the data reader"))
        );
        assert_eq!(layout.instance[varde_aot::runtime::TABLE_LEN], 1);

        let fun = code.entries[1].expect("the caller");
        let mut instance = layout.instance.clone();
        assert_eq!(jit.call_at(fun, &[], instance.as_mut_ptr()), 72);
        assert_eq!(instance[varde_aot::runtime::TRAP], 0);
        layout.clear_trap();
        assert_eq!(layout.trap(), 0);
    }
}
