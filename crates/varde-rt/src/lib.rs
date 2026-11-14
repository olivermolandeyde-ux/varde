// SPDX-License-Identifier: Apache-2.0
//! Varde runtime support shared by the compiler, the host mock and Tindr.
//!
//! V0 holds only the ABI constants of contract 0.2 (see `docs/tindr-api.md`).
#![no_std]

/// Version of the host contract this crate describes.
pub const CONTRACT_VERSION: &str = "0.2";
/// Import module name of every Tindr host function.
pub const HOST_MODULE: &str = "tindr";
/// `log_write(handle: i32, ptr: i32, len: i32)`: write one UTF-8 line to a log.
pub const LOG_WRITE: &str = "log_write";
/// Handle of the default log, given to every app at start.
pub const LOG_HANDLE: i32 = 1;
/// Exported entry function, `() -> ()`.
pub const ENTRY: &str = "main";
/// Exported linear memory.
pub const MEMORY: &str = "memory";
