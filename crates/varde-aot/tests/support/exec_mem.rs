// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Executable memory for the tests that run generated code natively.
//!
//! Shared by the ARM64 drivers (`jit.rs`, `run.rs` and `support/aarch64.rs`).
//! Everything platform specific lives here.
//!
//! Supported hosts (anything else is a compile-time error, never a guess):
//!
//! | Host | `MAP_ANON` | Instruction-cache synchronisation |
//! |---|---|---|
//! | macOS ARM64 | `0x1000` | `sys_icache_invalidate` |
//! | Linux/Android ARM64 | `0x20` | the Arm cache-maintenance sequence, issued directly |
//! | x86-64 (Linux, macOS) | `0x20` / `0x1000` | none: x86-64 keeps the instruction cache coherent |
//!
//! The same `MAP_ANON` values apply to iOS and the BSDs (`0x1000`), but those
//! are not supported hosts and are only accepted for the constant.
//!
//! `sys_icache_invalidate` exists only on Apple systems, so it is declared and
//! referenced only for ARM64 macOS; referencing it elsewhere is a link error.
//! The ARM64 instruction cache is not coherent with the data cache, so code
//! that was just written must be made visible to instruction fetch before it
//! runs. The ARM64 Linux sequence is the one the Arm Architecture Reference
//! Manual gives for this: `DC CVAU` over the range, `DSB ISH`, `IC IVAU` over the
//! range, `DSB ISH`, `ISB`. It has been compiled for `aarch64-unknown-linux-gnu`
//! but not run on ARM64 Linux hardware.

use std::ffi::c_void;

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
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    fn sys_icache_invalidate(start: *mut c_void, len: usize);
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
compile_error!("exec_mem: MAP_ANON is not known for this operating system");

/// Makes freshly written code in `[start, start + len)` visible to instruction
/// fetch. Call it after the bytes are written and the pages are executable.
///
/// # Safety
/// `start..start + len` must be mapped memory.
pub unsafe fn flush_icache(start: *mut c_void, len: usize) {
    #[cfg(all(target_arch = "aarch64", target_os = "macos"))]
    unsafe {
        sys_icache_invalidate(start, len);
    }
    #[cfg(all(
        target_arch = "aarch64",
        any(target_os = "linux", target_os = "android")
    ))]
    unsafe {
        let ctr: u64;
        std::arch::asm!("mrs {}, ctr_el0", out(reg) ctr, options(nomem, nostack));
        // CTR_EL0.DminLine / IminLine are log2 of the line size in words.
        let dline = 4usize << ((ctr >> 16) & 0xF);
        let iline = 4usize << (ctr & 0xF);
        let begin = start as usize;
        let end = begin + len;
        let mut a = begin & !(dline - 1);
        while a < end {
            std::arch::asm!("dc cvau, {}", in(reg) a, options(nostack));
            a += dline;
        }
        std::arch::asm!("dsb ish", options(nostack));
        let mut a = begin & !(iline - 1);
        while a < end {
            std::arch::asm!("ic ivau, {}", in(reg) a, options(nostack));
            a += iline;
        }
        std::arch::asm!("dsb ish", "isb", options(nostack));
    }
    #[cfg(target_arch = "x86_64")]
    {
        // x86-64: the instruction cache is coherent with stores, nothing to do.
        let _ = (start, len);
    }
    #[cfg(not(any(
        target_arch = "x86_64",
        all(
            target_arch = "aarch64",
            any(target_os = "macos", target_os = "linux", target_os = "android")
        )
    )))]
    compile_error!("exec_mem: no instruction-cache synchronisation for this architecture/OS");
}
