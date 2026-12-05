// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V9: the Varde compiler as a WebAssembly module that Tindr runs on
//! `varde-wasm`.
//!
//! The module never touches a file system. The host writes UTF-8 source into
//! the buffer at `varde_input_ptr()` (at most `varde_input_capacity()` bytes),
//! calls `varde_compile(len)`, and then reads either the module from
//! `varde_result_ptr()`/`varde_result_len()` or the diagnostics from
//! `varde_error_ptr()`/`varde_error_len()`.
//!
//! `varde_compile` returns 0 on success, 1 when the source has errors, and 2
//! when the input is too large or not UTF-8. One instance is single-threaded;
//! the buffers are reused by the next call, so the host must copy what it
//! needs before compiling again.

use std::sync::{Mutex, MutexGuard};
use varde_syntax::Lang;

/// Largest source the module accepts. Tindr should check this before copying.
pub const INPUT_CAPACITY: usize = 4 << 20;

static INPUT: Mutex<[u8; INPUT_CAPACITY]> = Mutex::new([0; INPUT_CAPACITY]);
static RESULT: Mutex<Vec<u8>> = Mutex::new(Vec::new());
static ERROR: Mutex<Vec<u8>> = Mutex::new(Vec::new());

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // A poisoned lock only means an earlier call panicked; the buffers are
    // plain bytes and are still safe to reuse.
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[unsafe(no_mangle)]
pub extern "C" fn varde_input_ptr() -> u32 {
    lock(&INPUT).as_ptr() as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn varde_input_capacity() -> u32 {
    INPUT_CAPACITY as u32
}

/// Compiles the UTF-8 source in the input buffer and stores the result.
#[unsafe(no_mangle)]
pub extern "C" fn varde_compile(len: u32) -> u32 {
    // Every call starts with both output buffers empty, so the buffer that
    // does not match the status never holds text from an earlier call.
    lock(&RESULT).clear();
    lock(&ERROR).clear();
    let len = len as usize;
    if len > INPUT_CAPACITY {
        *lock(&ERROR) = b"the source is larger than the compiler's input buffer".to_vec();
        return 2;
    }
    let input = lock(&INPUT);
    let src = match core::str::from_utf8(&input[..len]) {
        Ok(src) => src,
        Err(_) => {
            *lock(&ERROR) = b"the source is not valid UTF-8".to_vec();
            return 2;
        }
    };
    match varde_cli::compile(src) {
        Ok(wasm) => {
            *lock(&RESULT) = wasm;
            0
        }
        Err(errors) => {
            let text = errors
                .iter()
                .map(|d| d.report("<selfhost>", src, Lang::English))
                .collect::<Vec<_>>()
                .join("\n");
            *lock(&ERROR) = text.into_bytes();
            1
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn varde_result_ptr() -> u32 {
    lock(&RESULT).as_ptr() as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn varde_result_len() -> u32 {
    lock(&RESULT).len() as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn varde_error_ptr() -> u32 {
    lock(&ERROR).as_ptr() as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn varde_error_len() -> u32 {
    lock(&ERROR).len() as u32
}
