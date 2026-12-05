// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Varde runtime support shared by the compiler, the host mock and Tindr.
//!
//! Holds the ABI constants of contract 0.8 (see `docs/tindr-api.md`).
#![no_std]

/// Version of the host contract this crate describes.
pub const CONTRACT_VERSION: &str = "0.8";
/// Import module name of every Tindr host function.
pub const HOST_MODULE: &str = "tindr";
/// `log_write(handle: i32, ptr: i32, len: i32)`: write one UTF-8 line to a log.
pub const LOG_WRITE: &str = "log_write";
/// Handle of the default log, given to every app at start.
pub const LOG_HANDLE: i32 = 1;
/// Exported entry function, `() -> ()`.
pub const ENTRY: &str = "main";
/// Exported by every app: draws the view tree again from the current state.
/// The host calls it after a hot reload (V8, D64).
pub const RENDER: &str = "render";
/// Name of the custom section with one 24-byte entry per function table
/// slot (V8.2): captured layout, code fingerprint and transient flag.
pub const CLOSURE_SECTION: &str = "varde.closures";
/// Version of the closure-table payload (V8.2, D68). A host refuses a
/// table it does not know instead of guessing at its bytes.
pub const CLOSURE_TABLE_VERSION: u32 = 1;
/// Exported linear memory.
pub const MEMORY: &str = "memory";

/// Memory layout of heap blocks in a compiled module (docs/decisions.md
/// D21). Every block starts with a 16-byte header.
pub mod layout {
    /// Reference count (i32). Counts at or above `IMMORTAL` are never
    /// changed: such blocks are static data.
    pub const RC: u32 = 0;
    /// Table index of the function that releases what the block holds
    /// (i32), or -1 when it holds no references.
    pub const DROP: u32 = 4;
    /// Payload size in bytes (i32), a multiple of 8.
    pub const SIZE: u32 = 8;
    /// The block's weak-reference cell (i32 pointer) or 0.
    pub const WEAK: u32 = 12;
    /// Where the payload starts.
    pub const HEADER: u32 = 16;
    pub const IMMORTAL: i32 = 0x4000_0000;
    /// Strings: byte length (i32) at `HEADER`, UTF-8 bytes from `STR_BYTES`.
    pub const STR_LEN: u32 = 16;
    pub const STR_BYTES: u32 = 24;
    /// Every stored value takes one 8-byte slot.
    pub const SLOT: u32 = 8;
    /// Lists: length and capacity (i32) at `HEADER` and `HEADER + 4`,
    /// elements from `ARR_ELEMS`.
    pub const ARR_LEN: u32 = 16;
    pub const ARR_CAP: u32 = 20;
    pub const ARR_ELEMS: u32 = 24;
}

/// Exported by every compiled program: the number of live heap blocks.
pub const LIVE_EXPORT: &str = "varde_live";
