// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! D85: generated x86-64 machine code executed natively.
//!
//! Every test here compiles IR with the x86-64 encoder, maps the code
//! executable and *runs it on the CPU*, entering it the way a host does (the
//! external, stack-based convention) and calling out to host functions written
//! as separate machine code (`native/x86_stubs.s`, assembled by LLVM). The
//! hosts check their own stack alignment, count their calls and overwrite every
//! System V caller-saved register and every SSE register.
//!
//! The tests only run on an x86-64 Unix host (Linux or macOS; the trampoline uses
//! the System V convention). Anywhere else (this repository's
//! development machine is an Apple Silicon Mac) they are reported as ignored,
//! not as passed: nothing here has been executed unless the test output says
//! so. Under Rosetta 2 the code runs, but translated; the tests print which it
//! is (`environment()`), and a translated run is not a native-hardware result.

#![allow(dead_code)]

#[path = "support/programs.rs"]
mod programs;
#[path = "native/x86_stubs.rs"]
mod stubs;

use std::ffi::c_void;

use programs::*;
use varde_aot::runtime::{
    GROW, HEADER, HOST_TABLE, MEMORY_BASE, MEMORY_SIZE, STACK_LIMIT, TABLE_BASE, TABLE_LEN, TRAP,
};
use varde_aot::x86_64::{CALLEE_SAVED, Code, INT_MAP, VOLATILE, compile};
use varde_aot::{Function, Inst, Op, Program, Reg};
use varde_wasm::ValType;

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
    fn munmap(addr: *mut c_void, len: usize) -> i32;
}

const PROT_READ: i32 = 1;
const PROT_WRITE: i32 = 2;
const PROT_EXEC: i32 = 4;
const MAP_PRIVATE: i32 = 2;
#[cfg(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
const MAP_ANON: i32 = 0x1000;
#[cfg(any(target_os = "linux", target_os = "android"))]
const MAP_ANON: i32 = 0x20;
#[cfg(not(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly",
    target_os = "linux",
    target_os = "android"
)))]
compile_error!("native_x86: MAP_ANON is not known for this operating system");

/// Instance words the native host stubs write: calls, and calls whose stack was
/// not aligned the way System V requires.
const HOST_CALLS: usize = 16;
const HOST_MISALIGNED: usize = 17;

/// Words of the call context that `tramp` reads and writes.
const CTX_TARGET: usize = 0;
const CTX_INSTANCE: usize = 1;
const CTX_NARGS: usize = 2;
const CTX_SKEW: usize = 3;
const CTX_ARGS: usize = 4;
const CTX_PRESET: usize = 32;
const CTX_OUT: usize = 40;
const MAX_ARGS: usize = 24;

/// Describes where the test runs and whether it is native hardware.
fn environment() -> String {
    let translated = cfg!(target_os = "macos")
        && std::process::Command::new("sysctl")
            .args(["-n", "sysctl.proc_translated"])
            .output()
            .ok()
            .is_some_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "1");
    format!(
        "arch={} os={} {}",
        std::env::consts::ARCH,
        std::env::consts::OS,
        if translated {
            "TRANSLATED (Rosetta 2): not native hardware"
        } else {
            "native"
        }
    )
}

/// Executable memory: the generated code, then the stubs.
struct Exec {
    base: *mut u8,
    len: usize,
    stubs_at: usize,
}

impl Exec {
    fn new(code: &Code) -> Exec {
        let stubs_at = (code.text.len() + 15) & !15;
        let len = (stubs_at + stubs::STUBS.len() + 4095) & !4095;
        unsafe {
            let p = mmap(
                std::ptr::null_mut(),
                len,
                PROT_READ | PROT_WRITE,
                MAP_PRIVATE | MAP_ANON,
                -1,
                0,
            );
            assert!(p as isize != -1, "mmap failed for {len} bytes");
            let base = p as *mut u8;
            std::ptr::copy_nonoverlapping(code.text.as_ptr(), base, code.text.len());
            std::ptr::copy_nonoverlapping(
                stubs::STUBS.as_ptr(),
                base.add(stubs_at),
                stubs::STUBS.len(),
            );
            // Write, then execute: never both at once.
            assert_eq!(
                mprotect(p, len, PROT_READ | PROT_EXEC),
                0,
                "mprotect failed"
            );
            Exec {
                base,
                len,
                stubs_at,
            }
        }
    }

    fn code(&self, offset: u32) -> u64 {
        self.base as u64 + offset as u64
    }

    fn stub(&self, offset: usize) -> u64 {
        self.base as u64 + (self.stubs_at + offset) as u64
    }
}

impl Drop for Exec {
    fn drop(&mut self) {
        unsafe {
            munmap(self.base as *mut c_void, self.len);
        }
    }
}

/// What a call came back with.
#[derive(Debug)]
struct Outcome {
    rax: u64,
    xmm0: u64,
    rbx: u64,
    r12: u64,
    r13: u64,
    r14: u64,
    r15: u64,
    rbp: u64,
    rsp: u64,
}

const PRESETS: [u64; 4] = [
    0xCAFE_0000_0000_0003,
    0xCAFE_0000_0000_000C,
    0xCAFE_0000_0000_000D,
    0xCAFE_0000_0000_000E,
];

/// A compiled module mapped for execution, with a real instance.
struct Native {
    exec: Exec,
    code: Code,
    instance: Vec<u64>,
    _memory: Vec<u8>,
    _table: Vec<u64>,
    _hosts: Vec<u64>,
}

impl Native {
    /// `imports` function imports (all served by the native `host_add`), the
    /// `memory.grow` hook set to the native `host_grow`, and slot 0 of the
    /// indirect-call table pointing at the external entry of `table_entry`.
    fn new(program: &Program, imports: u32, table_entry: Option<u32>) -> Native {
        let code = compile(program, imports).expect("encodes");
        let exec = Exec::new(&code);
        let mut memory = vec![0u8; 65_536];
        let hosts = vec![exec.stub(stubs::HOST_ADD)];
        let mut table = vec![0u64; 2];
        if let Some(func) = table_entry {
            table[0] = 0; // type index 0
            table[1] = exec.code(code.entries[func as usize].expect("code"));
        }
        let mut instance = vec![0u64; 64];
        instance[MEMORY_BASE] = memory.as_mut_ptr() as u64;
        instance[MEMORY_SIZE] = memory.len() as u64;
        instance[STACK_LIMIT] = 0;
        instance[TABLE_BASE] = table.as_ptr() as u64;
        instance[TABLE_LEN] = u64::from(table_entry.is_some());
        instance[HOST_TABLE] = hosts.as_ptr() as u64;
        instance[GROW] = exec.stub(stubs::HOST_GROW);
        const { assert!(HEADER <= HOST_CALLS) };
        Native {
            exec,
            code,
            instance,
            _memory: memory,
            _table: table,
            _hosts: hosts,
        }
    }

    /// Enters `target` (an address) through the trampoline, with the host's
    /// stack `skew` bytes off System V alignment, and returns what came back.
    fn enter_at(&mut self, target: u64, args: &[u64], skew: u64) -> Outcome {
        assert!(args.len() <= MAX_ARGS);
        let mut ctx = vec![0u64; 64];
        ctx[CTX_TARGET] = target;
        ctx[CTX_INSTANCE] = self.instance.as_mut_ptr() as u64;
        ctx[CTX_NARGS] = args.len() as u64;
        ctx[CTX_SKEW] = skew;
        ctx[CTX_ARGS..CTX_ARGS + args.len()].copy_from_slice(args);
        ctx[CTX_PRESET..CTX_PRESET + 4].copy_from_slice(&PRESETS);
        let tramp: extern "C" fn(*mut u64) =
            unsafe { std::mem::transmute(self.exec.stub(stubs::TRAMP) as *const u8) };
        tramp(ctx.as_mut_ptr());
        let o = &ctx[CTX_OUT..CTX_OUT + 9];
        Outcome {
            rax: o[0],
            xmm0: o[1],
            rbx: o[2],
            r12: o[3],
            r13: o[4],
            r14: o[5],
            r15: o[6],
            rbp: o[7],
            rsp: o[8],
        }
    }

    fn enter(&mut self, func: u32, args: &[u64], skew: u64) -> Outcome {
        let target = self
            .exec
            .code(self.code.entries[func as usize].expect("code"));
        self.enter_at(target, args, skew)
    }

    fn host_calls(&self) -> u64 {
        self.instance[HOST_CALLS]
    }

    fn host_misaligned(&self) -> u64 {
        self.instance[HOST_MISALIGNED]
    }

    /// What must hold after any call: the System V callee-saved registers and
    /// the instance register are intact, the stack is back where it started, and
    /// no native host saw a misaligned stack.
    fn check(&self, o: &Outcome, nargs: usize, skew: u64, min_host_calls: u64, what: &str) {
        assert_eq!(o.rbx, PRESETS[0], "{what}: rbx changed");
        assert_eq!(o.r12, PRESETS[1], "{what}: r12 changed");
        assert_eq!(o.r13, PRESETS[2], "{what}: r13 changed");
        assert_eq!(o.r14, PRESETS[3], "{what}: r14 changed");
        assert_eq!(o.r15, self.instance.as_ptr() as u64, "{what}: r15 changed");
        let expected_rsp = o.rbp - 48 - skew - 8 * nargs as u64;
        assert_eq!(o.rsp, expected_rsp, "{what}: the stack is unbalanced");
        assert!(
            self.host_calls() >= min_host_calls,
            "{what}: only {} native host calls ran",
            self.host_calls()
        );
        assert_eq!(
            self.host_misaligned(),
            0,
            "{what}: a native host was called with a misaligned stack"
        );
    }
}

fn r10_holds_a_live_value(fun: &Function, n: u32) -> bool {
    let alloc = varde_aot::regalloc::allocate_pools(fun, CALLEE_SAVED, 0, VOLATILE);
    (0..n).any(|i| {
        alloc
            .regs
            .get(i as usize)
            .copied()
            .flatten()
            .is_some_and(|p| INT_MAP[p.0 as usize] == 10)
    })
}

macro_rules! native_test {
    ($(#[$meta:meta])* fn $name:ident() $body:block) => {
        $(#[$meta])*
        #[test]
        #[cfg_attr(
            not(all(target_arch = "x86_64", unix)),
            ignore = "needs an x86-64 Unix CPU: this host cannot execute x86-64 machine code"
        )]
        fn $name() {
            eprintln!("[{}] {}", stringify!($name), environment());
            $body
        }
    };
}

native_test! {
    /// The trampoline and the stubs on their own: a function that returns 42.
    fn the_native_trampoline_enters_and_leaves_cleanly() {
        let mut n = Native::new(&Program { functions: vec![] }, 0, None);
        for skew in [0u64, 8] {
            for args in [vec![], vec![1u64], vec![1, 2, 3]] {
                let target = n.exec.stub(stubs::RETURNS_42);
                let o = n.enter_at(target, &args, skew);
                assert_eq!(o.rax as u32, 42);
                n.check(&o, args.len(), skew, 0, "trampoline");
            }
        }
    }
}

native_test! {
    /// Host calls and `memory.grow` from code with zero to many stack-passed
    /// arguments, integer and floating-point, with the host entering aligned and
    /// 8 bytes off. The native host stubs check the alignment themselves.
    fn native_external_calls_are_aligned_for_every_signature() {
        let mut runs = 0;
        for boundary in [Boundary::Host, Boundary::Grow] {
            for params in alignment_signatures() {
                for ty in [ValType::I64, ValType::F64] {
                    let index = u32::from(boundary == Boundary::Host);
                    let program = Program {
                        functions: vec![with_external_call(index, &params, boundary, ty)],
                    };
                    let args = args_for(&params);
                    for skew in [0u64, 8] {
                        let mut n = Native::new(&program, index, None);
                        let o = n.enter(index, &args, skew);
                        n.check(&o, args.len(), skew, 1, &format!("{boundary:?} {params:?}"));
                        let want = weighted_model(&params, &args, ty)
                            .wrapping_add(external_answer(boundary, ty));
                        let got = if ty == ValType::F64 { o.xmm0 } else { o.rax };
                        assert_eq!(got, want, "{boundary:?} {params:?} {ty:?} skew {skew}");
                        runs += 1;
                    }
                }
            }
        }
        assert!(runs >= 80, "{runs}");
    }
}

native_test! {
    /// Values in every allocatable register, `r10` included, live across a host
    /// call and across `memory.grow`; the native hosts overwrite `r10`.
    fn native_r10_and_every_live_value_survive_external_calls() {
        let mut r10_seen = 0;
        for boundary in [Boundary::Grow, Boundary::Host] {
            for n in [6u32, 8, 9, 10, 12, 14] {
                for d in 0..n {
                    let index = u32::from(boundary == Boundary::Host);
                    let fun = pressure(index, n, d, boundary);
                    if n >= 9 && r10_holds_a_live_value(&fun, n) {
                        r10_seen += 1;
                    }
                    let program = Program { functions: vec![fun] };
                    let mut nat = Native::new(&program, index, None);
                    let o = nat.enter(index, &[], 0);
                    nat.check(&o, 0, 0, 1, &format!("{boundary:?} n={n} d={d}"));
                    assert_eq!(o.rax as u32, model(n, d, boundary), "{boundary:?} n={n} d={d}");
                }
            }
        }
        assert!(r10_seen > 50, "r10 carried a live value in only {r10_seen}");
    }
}

native_test! {
    /// A caller keeps values live across a direct call of a function that makes
    /// the external call, so both frames use the callee-saved registers.
    fn native_nested_frames_preserve_each_others_registers() {
        let (n, d) = (12u32, 4u32);
        let callee = pressure(0, n, d, Boundary::Grow);
        let mut insts: Vec<Inst> = (0..n).map(|i| konst(value(i) ^ 0x55, i)).collect();
        insts.push(Inst {
            op: Op::Call(0),
            src: vec![],
            dst: vec![Reg(n)],
            dst_ty: vec![I32],
        });
        let mut acc = n;
        for (t, i) in (n + 1..).zip(0..n) {
            insts.push(inst(Op::Num(0x6A), &[acc, i], t));
            acc = t;
        }
        let program = Program { functions: vec![callee, function(1, insts, acc)] };
        let want = (0..n).fold(model(n, d, Boundary::Grow), |a, i| {
            a.wrapping_add((value(i) ^ 0x55) as u32)
        });
        let mut nat = Native::new(&program, 0, None);
        let o = nat.enter(1, &[], 0);
        nat.check(&o, 0, 0, 1, "nested");
        assert_eq!(o.rax as u32, want);
    }
}

native_test! {
    /// `outer` forwards its parameters, stack-passed ones included, to `inner`,
    /// which makes the external call.
    fn native_internal_calls_with_stack_arguments() {
        let mut runs = 0;
        for boundary in [Boundary::Host, Boundary::Grow] {
            for params in alignment_signatures() {
                let ty = if params.contains(&ValType::I64) { ValType::I64 } else { ValType::F64 };
                let base = u32::from(boundary == Boundary::Host);
                let inner = with_external_call(base, &params, boundary, ty);
                let n = params.len() as u32;
                let outer = with_params(
                    base + 1,
                    &params,
                    ty,
                    vec![Inst {
                        op: Op::Call(base),
                        src: (0..n).map(Reg).collect(),
                        dst: vec![Reg(n)],
                        dst_ty: vec![ty],
                    }],
                    n,
                );
                let program = Program { functions: vec![inner, outer] };
                let args = args_for(&params);
                for skew in [0u64, 8] {
                    let mut nat = Native::new(&program, base, None);
                    let o = nat.enter(base + 1, &args, skew);
                    nat.check(&o, args.len(), skew, 1, &format!("{boundary:?} {params:?}"));
                    let want = weighted_model(&params, &args, ty)
                        .wrapping_add(external_answer(boundary, ty));
                    assert_eq!(if ty == ValType::F64 { o.xmm0 } else { o.rax }, want, "{params:?}");
                    runs += 1;
                }
            }
        }
        assert!(runs >= 40, "{runs}");
    }
}

native_test! {
    /// `call_indirect` through the table, whose entry is the callee's external
    /// thunk, to a function that makes the external call.
    fn native_indirect_calls_through_the_thunk() {
        let mut runs = 0;
        for boundary in [Boundary::Host, Boundary::Grow] {
            for params in alignment_signatures() {
                if params.len() > 6 {
                    continue; // the indirect-call encoder carries at most six values
                }
                let ty = if params.contains(&ValType::I64) { ValType::I64 } else { ValType::F64 };
                let base = u32::from(boundary == Boundary::Host);
                let inner = with_external_call(base, &params, boundary, ty);
                let n = params.len() as u32;
                let mut src: Vec<Reg> = (0..n).map(Reg).collect();
                src.push(Reg(n + 1));
                let insts = vec![
                    typed_const(I32, 0, n + 1),
                    Inst {
                        op: Op::CallIndirect { ty: 0, table: 0 },
                        src,
                        dst: vec![Reg(n + 2)],
                        dst_ty: vec![ty],
                    },
                ];
                let caller = with_params(base + 1, &params, ty, insts, n + 2);
                let program = Program { functions: vec![inner, caller] };
                let args = args_for(&params);
                for skew in [0u64, 8] {
                    let mut nat = Native::new(&program, base, Some(base));
                    let o = nat.enter(base + 1, &args, skew);
                    nat.check(&o, args.len(), skew, 1, &format!("{boundary:?} {params:?}"));
                    let want = weighted_model(&params, &args, ty)
                        .wrapping_add(external_answer(boundary, ty));
                    assert_eq!(if ty == ValType::F64 { o.xmm0 } else { o.rax }, want, "{params:?}");
                    runs += 1;
                }
            }
        }
        assert!(runs >= 16, "{runs}");
    }
}

native_test! {
    /// An external call at every level of a recursion.
    fn native_recursion_with_an_external_call_per_level() {
        let program = recursive_program();
        for depth in [0u64, 1, 2, 3, 6, 9, 40] {
            for skew in [0u64, 8] {
                let mut nat = Native::new(&program, 1, None);
                let o = nat.enter(1, &[depth], skew);
                nat.check(&o, 1, skew, depth + 1, &format!("depth {depth}"));
                let want: u64 = 17 + (1..=depth).map(|n| 2 * n + 7).sum::<u64>();
                assert_eq!(o.rax, want, "depth {depth} skew {skew}");
                assert_eq!(nat.host_calls(), depth + 1, "one external call per level");
            }
        }
    }
}

native_test! {
    /// A trap in the callee comes back through the thunk as a trap code, and a
    /// runaway recursion stops at the stack limit instead of running off the
    /// stack: stack-overflow protection on the real stack.
    fn native_traps_and_the_stack_limit_work_through_the_thunk() {
        // 7 / 0 traps (division by zero).
        let div = with_params(
            0,
            &[I32, I32],
            I32,
            vec![typed(0x6D, &[0, 1], 2, I32)],
            2,
        );
        let mut nat = Native::new(&Program { functions: vec![div] }, 0, None);
        let o = nat.enter(0, &[14, 2], 0);
        assert_eq!(o.rax as u32, 7);
        assert_eq!(nat.instance[TRAP], 0);
        let _ = nat.enter(0, &[7, 0], 0);
        assert_eq!(nat.instance[TRAP], varde_aot::TRAP_DIV_ZERO as u64);

        // f(n) = f(n + 1), with the limit 256 KiB below this thread's stack.
        let i64t = ValType::I64;
        let rec = with_params(
            0,
            &[i64t],
            i64t,
            vec![
                typed_const(i64t, 1, 1),
                typed(0x7C, &[0, 1], 2, i64t),
                Inst { op: Op::Call(0), src: vec![Reg(2)], dst: vec![Reg(3)], dst_ty: vec![i64t] },
            ],
            3,
        );
        let mut nat = Native::new(&Program { functions: vec![rec] }, 0, None);
        let marker = 0u8;
        nat.instance[STACK_LIMIT] = (&marker as *const u8 as u64) - 256 * 1024;
        let o = nat.enter(0, &[0], 0);
        assert_eq!(nat.instance[TRAP], varde_aot::TRAP_STACK as u64, "{o:?}");
        assert_eq!(o.rbx, PRESETS[0]);
        assert_eq!(o.rsp, o.rbp - 48 - 8);
    }
}
