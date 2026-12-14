// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Native x86-64 execution of generated code: executable memory, a real
//! instance, and the trampoline and host stubs (`native/x86_stubs.s`). Shared
//! by `native_x86.rs` (the correctness tests, D85) and `perf_x86.rs` (timing).
#![allow(dead_code)]

#[path = "../native/x86_stubs.rs"]
pub mod stubs;

use std::ffi::c_void;

use varde_aot::Program;
use varde_aot::runtime::{
    GROW, HEADER, HOST_TABLE, MEMORY_BASE, MEMORY_SIZE, STACK_LIMIT, TABLE_BASE, TABLE_LEN,
};
use varde_aot::x86_64::{Code, compile};

unsafe extern "C" {
    pub fn mmap(
        addr: *mut c_void,
        len: usize,
        prot: i32,
        flags: i32,
        fd: i32,
        offset: i64,
    ) -> *mut c_void;
    pub fn mprotect(addr: *mut c_void, len: usize, prot: i32) -> i32;
    pub fn munmap(addr: *mut c_void, len: usize) -> i32;
}

pub const PROT_READ: i32 = 1;
pub const PROT_WRITE: i32 = 2;
pub const PROT_EXEC: i32 = 4;
pub const MAP_PRIVATE: i32 = 2;
#[cfg(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
pub const MAP_ANON: i32 = 0x1000;
#[cfg(any(target_os = "linux", target_os = "android"))]
pub const MAP_ANON: i32 = 0x20;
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
pub const HOST_CALLS: usize = 16;
pub const HOST_MISALIGNED: usize = 17;

/// Words of the call context that `tramp` reads and writes.
pub const CTX_TARGET: usize = 0;
pub const CTX_INSTANCE: usize = 1;
pub const CTX_NARGS: usize = 2;
pub const CTX_SKEW: usize = 3;
pub const CTX_ARGS: usize = 4;
pub const CTX_PRESET: usize = 32;
pub const CTX_OUT: usize = 40;
pub const MAX_ARGS: usize = 24;

/// Describes where the test runs and whether it is native hardware.
pub fn environment() -> String {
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
pub struct Exec {
    pub base: *mut u8,
    pub len: usize,
    pub stubs_at: usize,
}

impl Exec {
    pub fn new(code: &Code) -> Exec {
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

    pub fn code(&self, offset: u32) -> u64 {
        self.base as u64 + offset as u64
    }

    pub fn stub(&self, offset: usize) -> u64 {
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
pub struct Outcome {
    pub rax: u64,
    pub xmm0: u64,
    pub rbx: u64,
    pub r12: u64,
    pub r13: u64,
    pub r14: u64,
    pub r15: u64,
    pub rbp: u64,
    pub rsp: u64,
}

pub const PRESETS: [u64; 4] = [
    0xCAFE_0000_0000_0003,
    0xCAFE_0000_0000_000C,
    0xCAFE_0000_0000_000D,
    0xCAFE_0000_0000_000E,
];

/// A compiled module mapped for execution, with a real instance.
pub struct Native {
    pub exec: Exec,
    pub code: Code,
    pub instance: Vec<u64>,
    pub _memory: Vec<u8>,
    pub _table: Vec<u64>,
    pub _hosts: Vec<u64>,
}

impl Native {
    /// `imports` function imports (all served by the native `host_add`), the
    /// `memory.grow` hook set to the native `host_grow`, and slot 0 of the
    /// indirect-call table pointing at the external entry of `table_entry`.
    pub fn new(program: &Program, imports: u32, table_entry: Option<u32>) -> Native {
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
    pub fn enter_at(&mut self, target: u64, args: &[u64], skew: u64) -> Outcome {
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

    pub fn enter(&mut self, func: u32, args: &[u64], skew: u64) -> Outcome {
        let target = self
            .exec
            .code(self.code.entries[func as usize].expect("code"));
        self.enter_at(target, args, skew)
    }

    pub fn host_calls(&self) -> u64 {
        self.instance[HOST_CALLS]
    }

    pub fn host_misaligned(&self) -> u64 {
        self.instance[HOST_MISALIGNED]
    }

    /// What must hold after any call: the System V callee-saved registers and
    /// the instance register are intact, the stack is back where it started, and
    /// no native host saw a misaligned stack.
    pub fn check(&self, o: &Outcome, nargs: usize, skew: u64, min_host_calls: u64, what: &str) {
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
