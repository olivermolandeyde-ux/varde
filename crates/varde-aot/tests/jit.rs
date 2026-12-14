// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Native execution of generated ARM64 code (D41).
//!
//! The generated function follows our own calling convention: arguments on the
//! stack, results in `x0`..`x5`. `call` therefore goes through a small
//! hand-written trampoline that stages up to four arguments the same way the
//! generated callers do, and passes the target in `x4`.

#[path = "support/exec_mem.rs"]
mod exec_mem;

use std::ffi::c_void;

use crate::exec_mem::{
    MAP_ANON, MAP_PRIVATE, PROT_EXEC, PROT_READ, PROT_WRITE, flush_icache, mmap, mprotect,
};

/// The trampoline, one word per instruction. The platform hands it the four
/// arguments in `x0`..`x3`, the target in `x4` and the instance in `x5`, which
/// are already the registers the convention passes arguments in (D61), so it
/// only has to keep the link register and `x28`, which the platform ABI makes
/// callee-saved: compiled Rust code (release builds keep live values there)
/// would otherwise see the instance pointer in its place.
///
/// ```text
/// sub sp, sp, #16
/// str x30, [sp]        ; `blr` overwrites x30
/// str x28, [sp, #8]
/// mov x28, x5          ; the instance pointer
/// blr x4
/// ldr x28, [sp, #8]
/// ldr x30, [sp]
/// add sp, sp, #16
/// ret
/// ```
pub const TRAMPOLINE: [u32; 9] = [
    0xD100_43FF,
    0xF900_03FE,
    0xF900_07FC,
    0xAA05_03FC,
    0xD63F_0080,
    0xF940_07FC,
    0xF940_03FE,
    0x9100_43FF,
    0xD65F_03C0,
];

/// The trampoline for a call whose argument is an `f64`: the platform hands the
/// bits over in `x0`, and `fmov d0, x0` puts them where the convention passes
/// the first float argument (D61).
pub const TRAMPOLINE_FLOAT: [u32; 10] = [
    0xD100_43FF, // sub sp, sp, #16
    0xF900_03FE, // str x30, [sp]
    0xF900_07FC, // str x28, [sp, #8]
    0x9E67_0000, // fmov d0, x0
    0xAA05_03FC, // mov x28, x5
    0xD63F_0080, // blr x4
    0xF940_07FC, // ldr x28, [sp, #8]
    0xF940_03FE, // ldr x30, [sp]
    0x9100_43FF, // add sp, sp, #16
    0xD65F_03C0, // ret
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
            flush_icache(p, len);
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

    /// Calls a function with up to four integer arguments through the
    /// trampoline. `instance` is the word array the code reads through `x28`.
    pub fn call(&self, args: &[u64], instance: *mut u64) -> u64 {
        self.call_from(self.ptr as u64, args, instance)
    }

    /// Calls the function that starts at `word`, so a test can enter the code
    /// anywhere instead of at address 0.
    pub fn call_at(&self, word: u32, args: &[u64], instance: *mut u64) -> u64 {
        self.call_from(self.address_of(word), args, instance)
    }

    /// Calls a function whose first argument is an `f64`, given its bits.
    pub fn call_f64(&self, word: u32, bits: u64, instance: *mut u64) -> u64 {
        let tramp = Jit::new(&TRAMPOLINE_FLOAT);
        let f: extern "C" fn(u64, u64, u64, u64, u64, u64) -> u64 =
            unsafe { std::mem::transmute(tramp.ptr) };
        f(bits, 0, 0, 0, self.address_of(word), instance as u64)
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

// Both tests execute ARM64 code, so the module only exists on ARM64; on other
// hosts it would be empty and its `use super::*` unused.
#[cfg(all(test, target_arch = "aarch64"))]
mod tests {
    use super::*;

    #[test]
    fn executes_a_hand_written_function() {
        // mov x0, #42; ret
        let jit = Jit::new(&[0xD280_0540, 0xD65F_03C0]);
        assert_eq!(jit.call0(), 42);
    }

    #[test]
    fn passes_arguments_through_the_trampoline() {
        // add x0, x0, x1; ret -- the trampoline hands the arguments over in the
        // registers the convention passes them in (D61), not on the stack.
        let code = [
            0x8B01_0000, // add x0, x0, x1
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

    /// A function that keeps more values alive than there are registers, so
    /// the operands of `memory.fill` and `memory.copy` (defined first, used
    /// once) live in the frame. Reading a value from the frame computes its
    /// address in `x9`; the operand sequences must not hold anything there
    /// while they read the next operand (they used to, and trapped).
    fn spilled_memory_operands() -> Program {
        let mut insts = vec![
            konst(0, 0),    // fill: destination
            konst(0x41, 1), // fill: value
            konst(16, 2),   // fill: length
            konst(32, 3),   // copy: destination
            konst(0, 4),    // copy: source
            konst(16, 5),   // copy: length
            konst(47, 6),   // the byte read back
        ];
        let fillers: Vec<u32> = (10..50).collect();
        for (i, f) in fillers.iter().enumerate() {
            insts.push(konst(i as i32 + 1, *f));
        }
        insts.push(Inst {
            op: Op::MemoryFill,
            src: vec![Reg(0), Reg(1), Reg(2)],
            dst: Vec::new(),
            dst_ty: Vec::new(),
        });
        insts.push(Inst {
            op: Op::MemoryCopy,
            src: vec![Reg(3), Reg(4), Reg(5)],
            dst: Vec::new(),
            dst_ty: Vec::new(),
        });
        insts.push(Inst {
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
        });
        // Use every filler three times after the memory operations, so each
        // is worth a register more than the operands above.
        let mut acc = 7;
        let mut next = 100;
        for f in &fillers {
            for _ in 0..3 {
                insts.push(num(0x6A, acc, *f, next));
                acc = next;
                next += 1;
            }
        }
        // acc - acc is zero whatever the sum is; add it to the byte.
        insts.push(num(0x6B, acc, acc, next));
        insts.push(num(0x6A, 7, next, next + 1));
        one(insts, next + 1)
    }

    #[test]
    fn memory_fill_and_copy_read_operands_that_live_in_the_frame() {
        let mut memory = vec![0u8; 4096];
        assert_eq!(
            call_with(&spilled_memory_operands(), &[], &mut memory),
            0x41
        );
        assert!(memory[..16].iter().all(|b| *b == 0x41), "fill");
        assert!(memory[32..48].iter().all(|b| *b == 0x41), "copy");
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
    /// A host that reserved four pages before the call, so growing only has to
    /// report the new size.
    extern "C" fn grow_host(instance: *mut u64, delta: u64) -> u64 {
        unsafe {
            let old = *instance.add(1) >> 16;
            *instance.add(1) += delta * 65536;
            old
        }
    }

    #[test]
    fn memory_grow_calls_the_grow_hook() {
        let (delta, old, back, addr, sum) = (100u32, 101, 102, 103, 104);
        let insts = vec![
            konst(2, delta),
            Inst {
                op: Op::MemoryGrow,
                src: vec![Reg(delta)],
                dst: vec![Reg(old)],
                dst_ty: vec![ValType::I32],
            },
            konst(70000, addr),
            konst(42, back),
            Inst {
                op: Op::Store(
                    StoreOp::I32,
                    MemArg {
                        align: 0,
                        offset: 0,
                    },
                ),
                src: vec![Reg(addr), Reg(back)],
                dst: Vec::new(),
                dst_ty: Vec::new(),
            },
            Inst {
                op: Op::Load(
                    LoadOp::I32,
                    MemArg {
                        align: 0,
                        offset: 0,
                    },
                ),
                src: vec![Reg(addr)],
                dst: vec![Reg(back)],
                dst_ty: vec![ValType::I32],
            },
            num(0x6A, old, back, sum),
        ];
        let program = Program {
            functions: vec![Function {
                index: 0,
                ty: FuncType {
                    params: vec![],
                    results: vec![ValType::I32],
                },
                entry: 0,
                blocks: vec![Block {
                    params: Vec::new(),
                    param_types: Vec::new(),
                    insts,
                    term: Terminator::Return(vec![Reg(sum)]),
                }],
            }],
        };
        let code = compile(&program, 0).expect("encodes");
        let jit = Jit::new(&code.words);
        let mut memory = vec![0u8; 4 * 65536];
        let mut instance = vec![0u64; varde_aot::runtime::HEADER];
        instance[varde_aot::runtime::MEMORY_BASE] = memory.as_mut_ptr() as u64;
        instance[varde_aot::runtime::MEMORY_SIZE] = 65536;
        instance[varde_aot::runtime::GROW] = grow_host as *const () as u64;
        // One page before the grow, and the new pages are addressable: 1 + 42.
        assert_eq!(jit.call(&[], instance.as_mut_ptr()), 43);
        assert_eq!(instance[varde_aot::runtime::MEMORY_SIZE], 3 * 65536);
    }

    /// A host that adds its two arguments and counts the calls in instance
    /// word 7.
    extern "C" fn add_host(instance: *mut u64, a: u64, b: u64) -> u64 {
        unsafe { *instance.add(7) += 1 };
        a + b
    }

    #[test]
    fn a_host_function_is_called_through_the_table() {
        let (three, four, got) = (100u32, 101, 102);
        let insts = vec![
            konst(3, three),
            konst(4, four),
            Inst {
                op: Op::Call(0),
                src: vec![Reg(three), Reg(four)],
                dst: vec![Reg(got)],
                dst_ty: vec![ValType::I32],
            },
        ];
        // Function 0 is the import, so the body is function 1.
        let program = Program {
            functions: vec![Function {
                index: 1,
                ty: FuncType {
                    params: vec![],
                    results: vec![ValType::I32],
                },
                entry: 0,
                blocks: vec![Block {
                    params: Vec::new(),
                    param_types: Vec::new(),
                    insts,
                    term: Terminator::Return(vec![Reg(got)]),
                }],
            }],
        };
        let code = compile(&program, 1).expect("encodes");
        let jit = Jit::new(&code.words);
        let host: extern "C" fn(*mut u64, u64, u64) -> u64 = add_host;
        let table = [host as *const () as u64];
        let mut instance = vec![0u64; varde_aot::runtime::HEADER + 1];
        instance[varde_aot::runtime::HOST_TABLE] = table.as_ptr() as u64;
        assert_eq!(jit.call(&[], instance.as_mut_ptr()), 7);
        assert_eq!(instance[7], 1);
    }

    fn i64c(v: i64, dst: u32) -> Inst {
        Inst {
            op: Op::Const(Const::I64(v)),
            src: Vec::new(),
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::I64],
        }
    }

    /// A conversion of register 100 into a float, compared with 102.
    fn float_case(op: u8, src: Inst, want: Inst) -> Vec<Inst> {
        vec![
            src,
            Inst {
                op: Op::Num(op),
                src: vec![Reg(100)],
                dst: vec![Reg(101)],
                dst_ty: vec![ValType::F64],
            },
            want,
            fcmp(0x61, 101, 102, 103),
        ]
    }

    /// A truncation of register 100 into an integer, compared with 102.
    fn int_case(op: u8, src: Inst, want: Inst, wide: bool) -> Vec<Inst> {
        vec![
            src,
            Inst {
                op: Op::Num(op),
                src: vec![Reg(100)],
                dst: vec![Reg(101)],
                dst_ty: vec![if wide { ValType::I64 } else { ValType::I32 }],
            },
            want,
            Inst {
                op: Op::Num(if wide { 0x51 } else { 0x46 }),
                src: vec![Reg(101), Reg(102)],
                dst: vec![Reg(103)],
                dst_ty: vec![ValType::I32],
            },
        ]
    }

    /// One conversion, whose check has to come out true.
    fn check(name: &str, insts: Vec<Inst>) {
        let program = Program {
            functions: vec![Function {
                index: 0,
                ty: FuncType {
                    params: vec![],
                    results: vec![ValType::I32],
                },
                entry: 0,
                blocks: vec![Block {
                    params: Vec::new(),
                    param_types: Vec::new(),
                    insts,
                    term: Terminator::Return(vec![Reg(103)]),
                }],
            }],
        };
        assert_eq!(call(&program, &[]), 1, "{name}");
    }

    #[test]
    fn integers_and_doubles_convert() {
        let cases = [
            (
                "convert_i32_s",
                float_case(0xB7, konst(-7, 100), f64c(-7.0, 102)),
            ),
            (
                "convert_i32_u",
                float_case(0xB8, konst(-1, 100), f64c(4294967295.0, 102)),
            ),
            (
                "convert_i64_s",
                float_case(0xB9, i64c(-9, 100), f64c(-9.0, 102)),
            ),
            (
                "convert_i64_u",
                float_case(0xBA, i64c(-1, 100), f64c(18446744073709551616.0, 102)),
            ),
            (
                "trunc_i32_s",
                int_case(0xAA, f64c(-3.9, 100), konst(-3, 102), false),
            ),
            // The open interval below the minimum still truncates to it.
            (
                "trunc_i32_s_below_the_minimum",
                int_case(0xAA, f64c(-2147483648.9, 100), konst(i32::MIN, 102), false),
            ),
            (
                "trunc_i32_u",
                int_case(0xAB, f64c(4.9, 100), konst(4, 102), false),
            ),
            (
                "trunc_i32_u_of_a_negative_fraction",
                int_case(0xAB, f64c(-0.5, 100), konst(0, 102), false),
            ),
            (
                "trunc_i64_s",
                int_case(
                    0xB0,
                    f64c(1099511627776.0, 100),
                    i64c(1099511627776, 102),
                    true,
                ),
            ),
            (
                "trunc_i64_u",
                int_case(0xB1, f64c(12345678901.0, 100), i64c(12345678901, 102), true),
            ),
            // At 2^63 the unsigned conversion has to flip the sign bit.
            (
                "trunc_i64_u_above_2_63",
                int_case(
                    0xB1,
                    f64c(9223372036854775808.0, 100),
                    i64c(i64::MIN, 102),
                    true,
                ),
            ),
            (
                "reinterpret_round_trip",
                vec![
                    i64c(0x4009_21FB_5444_2D18, 100),
                    Inst {
                        op: Op::Num(0xBF),
                        src: vec![Reg(100)],
                        dst: vec![Reg(101)],
                        dst_ty: vec![ValType::F64],
                    },
                    Inst {
                        op: Op::Num(0xBD),
                        src: vec![Reg(101)],
                        dst: vec![Reg(102)],
                        dst_ty: vec![ValType::I64],
                    },
                    i64c(0x4009_21FB_5444_2D18, 103),
                    Inst {
                        op: Op::Num(0x51),
                        src: vec![Reg(102), Reg(103)],
                        dst: vec![Reg(104)],
                        dst_ty: vec![ValType::I32],
                    },
                ],
            ),
        ];
        for (name, insts) in cases {
            if name == "reinterpret_round_trip" {
                let program = Program {
                    functions: vec![Function {
                        index: 0,
                        ty: FuncType {
                            params: vec![],
                            results: vec![ValType::I32],
                        },
                        entry: 0,
                        blocks: vec![Block {
                            params: Vec::new(),
                            param_types: Vec::new(),
                            insts,
                            term: Terminator::Return(vec![Reg(104)]),
                        }],
                    }],
                };
                assert_eq!(call(&program, &[]), 1, "{name}");
            } else {
                check(name, insts);
            }
        }
    }

    /// Builds `i64 -> f32` out of `src` and reads the bits of the result.
    fn convert_single_bits(op: u8, src: i64) -> u64 {
        let insts = vec![
            Inst {
                op: Op::Const(Const::I64(src)),
                src: Vec::new(),
                dst: vec![Reg(100)],
                dst_ty: vec![ValType::I64],
            },
            Inst {
                op: Op::Num(op),
                src: vec![Reg(100)],
                dst: vec![Reg(101)],
                dst_ty: vec![ValType::F32],
            },
            Inst {
                op: Op::Num(0xBC),
                src: vec![Reg(101)],
                dst: vec![Reg(102)],
                dst_ty: vec![ValType::I32],
            },
        ];
        let program = Program {
            functions: vec![Function {
                index: 0,
                ty: FuncType {
                    params: vec![],
                    results: vec![ValType::I32],
                },
                entry: 0,
                blocks: vec![Block {
                    params: Vec::new(),
                    param_types: Vec::new(),
                    insts,
                    term: Terminator::Return(vec![Reg(102)]),
                }],
            }],
        };
        call(&program, &[]) & 0xFFFF_FFFF
    }

    #[test]
    fn single_precision_converts_round_once() {
        // These sit on an f32 tie once halved (or just beside it), so a trip
        // through a double would round twice and land an ulp off.
        let unsigned = [
            0x0020_0000_2000_0001i64,
            0x7FFF_FFBF_FFFF_FFFFu64 as i64,
            0x8000_0080_0000_0001u64 as i64,
            0xFFFF_FE80_0000_0001u64 as i64,
            -1,
            i64::MIN,
        ];
        for src in unsigned {
            assert_eq!(
                convert_single_bits(0xB5, src),
                (src as u64 as f32).to_bits() as u64,
                "f32.convert_i64_u({src:#x})"
            );
        }
        assert_eq!(
            convert_single_bits(0xB5, 0x8000_0080_0000_0001u64 as i64),
            0x5F00_0001
        );
        let signed = [
            i64::MIN,
            i64::MAX,
            -9007199254740993,
            9007199254740993,
            -1,
            16777217,
        ];
        for src in signed {
            assert_eq!(
                convert_single_bits(0xB4, src),
                (src as f32).to_bits() as u64,
                "f32.convert_i64_s({src})"
            );
        }
    }

    #[test]
    fn an_out_of_range_truncation_traps() {
        let cases: [(u8, f64, ValType); 7] = [
            (0xAA, f64::NAN, ValType::I32),
            (0xAA, 2147483648.0, ValType::I32),
            (0xAA, -2147483649.0, ValType::I32),
            (0xAB, -1.0, ValType::I32),
            (0xAB, 4294967296.0, ValType::I32),
            (0xB0, 9223372036854775808.0, ValType::I64),
            (0xB1, 18446744073709551616.0, ValType::I64),
        ];
        for (op, value, ty) in cases {
            let insts = vec![
                f64c(value, 100),
                Inst {
                    op: Op::Num(op),
                    src: vec![Reg(100)],
                    dst: vec![Reg(101)],
                    dst_ty: vec![ty],
                },
            ];
            let program = Program {
                functions: vec![Function {
                    index: 0,
                    ty: FuncType {
                        params: vec![],
                        results: vec![ty],
                    },
                    entry: 0,
                    blocks: vec![Block {
                        params: Vec::new(),
                        param_types: Vec::new(),
                        insts,
                        term: Terminator::Return(vec![Reg(101)]),
                    }],
                }],
            };
            let code = compile(&program, 0).expect("encodes");
            let jit = Jit::new(&code.words);
            let mut instance = vec![0u64; varde_aot::runtime::HEADER];
            jit.call(&[], instance.as_mut_ptr());
            assert_eq!(
                instance[varde_aot::runtime::TRAP],
                4,
                "op {op:#x} of {value}"
            );
        }
    }

    fn f32c(v: f32, dst: u32) -> Inst {
        Inst {
            op: Op::Const(Const::F32(v.to_bits())),
            src: Vec::new(),
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::F32],
        }
    }

    fn f32op(op: u8, a: u32, b: u32, dst: u32) -> Inst {
        Inst {
            op: Op::Num(op),
            src: vec![Reg(a), Reg(b)],
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::F32],
        }
    }

    fn f32one(op: u8, a: u32, dst: u32) -> Inst {
        Inst {
            op: Op::Num(op),
            src: vec![Reg(a)],
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::F32],
        }
    }

    #[test]
    fn single_precision_floats_run() {
        // (3.5 + 1.0) * 2.0 - 4.0 = 5.0, and 5.0 / 5.0 = 1.0. The division of
        // 7 by 3 is compared with what Rust rounds the same operation to.
        let mut insts = vec![
            f32c(3.5, 10),
            f32c(1.0, 11),
            f32op(0x92, 10, 11, 12), // add
            f32c(2.0, 13),
            f32op(0x94, 12, 13, 14), // mul
            f32c(4.0, 15),
            f32op(0x93, 14, 15, 16), // sub
            f32c(5.0, 17),
            f32op(0x95, 16, 17, 18), // div
            f32c(1.0, 19),
            fcmp(0x5B, 18, 19, 20),
            f32c(7.0, 21),
            f32c(3.0, 22),
            f32op(0x95, 21, 22, 23),
            f32c(7.0f32 / 3.0f32, 24),
            fcmp(0x5B, 23, 24, 25),
        ];
        insts.push(num(0x6A, 20, 25, 26));
        assert_eq!(call(&one(insts, 26), &[]), 2);
    }

    #[test]
    fn single_precision_unary_min_max_and_copysign() {
        // 2.5 + (-2.5) + 2 + 3 + 2 = 7, then copysign(7, -2) = -7.
        let mut insts = vec![
            f32c(-2.5, 10),
            f32one(0x8B, 10, 11), // abs
            f32c(2.5, 12),
            f32one(0x8C, 12, 13), // neg
            f32op(0x92, 11, 13, 14),
            f32c(3.0, 15),
            f32c(2.0, 16),
            f32op(0x96, 15, 16, 17), // min
            f32op(0x97, 15, 16, 18), // max
            f32op(0x92, 17, 18, 19),
            f32c(4.0, 20),
            f32one(0x91, 20, 21), // sqrt
            f32op(0x92, 14, 19, 22),
            f32op(0x92, 22, 21, 23),
            f32c(-2.0, 24),
            f32op(0x98, 23, 24, 25), // copysign
            f32c(-7.0, 26),
            fcmp(0x5B, 25, 26, 27),
        ];
        // The double form of copysign takes its sign from the second operand.
        insts.push(f64c(-3.5, 30));
        insts.push(f64c(2.0, 31));
        insts.push(fop(0xA6, 30, 31, 32));
        insts.push(f64c(3.5, 33));
        insts.push(fcmp(0x61, 32, 33, 34));
        insts.push(num(0x6A, 27, 34, 35));
        assert_eq!(call(&one(insts, 35), &[]), 2);
    }

    #[test]
    fn single_precision_floats_travel_through_memory() {
        let mut insts = vec![
            konst(0, 10),
            f32c(2.5, 11),
            Inst {
                op: Op::Store(
                    StoreOp::F32,
                    MemArg {
                        align: 0,
                        offset: 4,
                    },
                ),
                src: vec![Reg(10), Reg(11)],
                dst: Vec::new(),
                dst_ty: Vec::new(),
            },
            Inst {
                op: Op::Load(
                    LoadOp::F32,
                    MemArg {
                        align: 0,
                        offset: 4,
                    },
                ),
                src: vec![Reg(10)],
                dst: vec![Reg(12)],
                dst_ty: vec![ValType::F32],
            },
            f32c(2.5, 13),
            fcmp(0x5B, 12, 13, 14),
            f32op(0x92, 12, 12, 15),
            f32c(5.0, 16),
            fcmp(0x5B, 15, 16, 17),
        ];
        insts.push(num(0x6A, 14, 17, 18));
        assert_eq!(call(&one(insts, 18), &[]), 2);
    }

    fn f64c(v: f64, dst: u32) -> Inst {
        Inst {
            op: Op::Const(Const::F64(v.to_bits())),
            src: Vec::new(),
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::F64],
        }
    }

    fn fop(op: u8, a: u32, b: u32, dst: u32) -> Inst {
        Inst {
            op: Op::Num(op),
            src: vec![Reg(a), Reg(b)],
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::F64],
        }
    }

    fn fun(op: u8, a: u32, dst: u32) -> Inst {
        Inst {
            op: Op::Num(op),
            src: vec![Reg(a)],
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::F64],
        }
    }

    /// An f64 comparison leaves an i32.
    fn fcmp(op: u8, a: u32, b: u32, dst: u32) -> Inst {
        Inst {
            op: Op::Num(op),
            src: vec![Reg(a), Reg(b)],
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::I32],
        }
    }

    /// `op(a, b) == want`, as an i32 the caller can add up.
    fn pair(insts: &mut Vec<Inst>, next: &mut u32, op: u8, a: f64, b: f64, want: f64) -> u32 {
        let ra = *next;
        let rb = *next + 1;
        let rd = *next + 2;
        let re = *next + 3;
        let rq = *next + 4;
        *next += 5;
        insts.push(f64c(a, ra));
        insts.push(f64c(b, rb));
        insts.push(fop(op, ra, rb, rd));
        insts.push(f64c(want, re));
        insts.push(fcmp(0x61, rd, re, rq));
        rq
    }

    /// `op(a) == want`, as an i32.
    fn single(insts: &mut Vec<Inst>, next: &mut u32, op: u8, a: f64, want: f64) -> u32 {
        let ra = *next;
        let rd = *next + 1;
        let re = *next + 2;
        let rq = *next + 3;
        *next += 4;
        insts.push(f64c(a, ra));
        insts.push(fun(op, ra, rd));
        insts.push(f64c(want, re));
        insts.push(fcmp(0x61, rd, re, rq));
        rq
    }

    #[test]
    fn floating_point_arithmetic_and_comparisons() {
        let mut insts = Vec::new();
        let mut next = 0u32;
        let mut checks = vec![
            pair(&mut insts, &mut next, 0xA0, 1.5, 2.25, 3.75), // add
            pair(&mut insts, &mut next, 0xA1, 1.0, 0.25, 0.75), // sub
            pair(&mut insts, &mut next, 0xA2, 2.0, 3.5, 7.0),   // mul
            pair(&mut insts, &mut next, 0xA3, 1.0, 4.0, 0.25),  // div
            pair(&mut insts, &mut next, 0xA4, 3.0, 2.0, 2.0),   // min
            pair(&mut insts, &mut next, 0xA5, 3.0, 2.0, 3.0),   // max
            single(&mut insts, &mut next, 0x99, -3.5, 3.5),     // abs
            single(&mut insts, &mut next, 0x9A, 2.5, -2.5),     // neg
            single(&mut insts, &mut next, 0x9F, 9.0, 3.0),      // sqrt
        ];
        let mut acc = checks.remove(0);
        for c in checks {
            let d = next;
            next += 1;
            insts.push(num(0x6A, acc, c, d));
            acc = d;
        }
        assert_eq!(call(&one(insts, acc), &[]), 9);
    }

    #[test]
    fn an_unordered_comparison_is_false() {
        // lt, le and gt are false for NaN, and ne is true.
        let mut insts = Vec::new();
        let mut next = 0u32;
        let nan = f64::NAN;
        let nanr = next;
        let oner = next + 1;
        next += 2;
        insts.push(f64c(nan, nanr));
        insts.push(f64c(1.0, oner));
        let mut checks = Vec::new();
        for op in [0x63u8, 0x65, 0x64] {
            let c = next;
            next += 1;
            insts.push(fcmp(op, nanr, oner, c));
            checks.push(c);
        }
        // Those three are false, so each subtraction leaves the count intact.
        let mut acc = next;
        next += 1;
        insts.push(konst(3, acc));
        for c in checks {
            let d = next;
            next += 1;
            insts.push(num(0x6B, acc, c, d));
            acc = d;
        }
        // ne is true, so add it directly.
        let ne = next;
        next += 1;
        insts.push(fcmp(0x62, nanr, nanr, ne));
        let sum = next;
        insts.push(num(0x6A, acc, ne, sum));
        assert_eq!(call(&one(insts, sum), &[]), 4);
    }

    #[test]
    fn floats_travel_through_memory_and_calls() {
        let mut insts = Vec::new();
        let mut next = 0u32;
        let addr = next;
        let v = next + 1;
        let back = next + 2;
        let want = next + 3;
        let q1 = next + 4;
        next += 5;
        insts.push(konst(0, addr));
        insts.push(f64c(2.5, v));
        insts.push(Inst {
            op: Op::Store(
                StoreOp::F64,
                MemArg {
                    align: 0,
                    offset: 0,
                },
            ),
            src: vec![Reg(addr), Reg(v)],
            dst: Vec::new(),
            dst_ty: Vec::new(),
        });
        insts.push(Inst {
            op: Op::Load(
                LoadOp::F64,
                MemArg {
                    align: 0,
                    offset: 0,
                },
            ),
            src: vec![Reg(addr)],
            dst: vec![Reg(back)],
            dst_ty: vec![ValType::F64],
        });
        insts.push(f64c(2.5, want));
        insts.push(fcmp(0x61, back, want, q1));

        // A call that returns an f64 puts it in a float result register.
        let got = next;
        let two = next + 1;
        let q2 = next + 2;
        next += 3;
        insts.push(Inst {
            op: Op::Call(1),
            src: Vec::new(),
            dst: vec![Reg(got)],
            dst_ty: vec![ValType::F64],
        });
        insts.push(f64c(6.25, two));
        insts.push(fcmp(0x61, got, two, q2));

        let both = next;
        insts.push(num(0x6A, q1, q2, both));

        let caller = Function {
            index: 0,
            ty: FuncType {
                params: vec![],
                results: vec![ValType::I32],
            },
            entry: 0,
            blocks: vec![Block {
                params: Vec::new(),
                param_types: Vec::new(),
                insts,
                term: Terminator::Return(vec![Reg(both)]),
            }],
        };
        let callee = Function {
            index: 1,
            ty: FuncType {
                params: vec![],
                results: vec![ValType::F64],
            },
            entry: 0,
            blocks: vec![Block {
                params: Vec::new(),
                param_types: Vec::new(),
                insts: vec![f64c(6.25, 0)],
                term: Terminator::Return(vec![Reg(0)]),
            }],
        };
        let program = Program {
            functions: vec![caller, callee],
        };
        let mut memory = vec![0u8; 4096];
        assert_eq!(call_with(&program, &[], &mut memory), 2);
    }

    #[test]
    fn a_float_argument_arrives() {
        // f(x) = x == 1.5
        let f = Function {
            index: 0,
            ty: FuncType {
                params: vec![ValType::F64],
                results: vec![ValType::I32],
            },
            entry: 0,
            blocks: vec![Block {
                params: vec![Reg(0)],
                param_types: vec![ValType::F64],
                insts: vec![f64c(1.5, 1), fcmp(0x61, 0, 1, 2)],
                term: Terminator::Return(vec![Reg(2)]),
            }],
        };
        let program = Program { functions: vec![f] };
        assert_eq!(call_flat(&program, 1.5f64.to_bits()), 1);
        assert_eq!(call_flat(&program, 2.5f64.to_bits()), 0);
    }

    /// The entry takes one `f64`, which arrives in `d0` (D61).
    fn call_flat(program: &Program, bits: u64) -> u64 {
        let code = compile(program, 0).expect("encodes");
        let jit = Jit::new(&code.words);
        let mut memory = vec![0u8; 4096];
        let mut instance = [0u64; 64];
        instance[0] = memory.as_mut_ptr() as u64;
        instance[1] = memory.len() as u64;
        jit.call_f64(0, bits, instance.as_mut_ptr())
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
