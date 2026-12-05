// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Instance layout for AOT-compiled modules (V7 task 7, D48).
//!
//! Both backends read what they share with the runtime from one table of
//! words: 0 the memory base, 1 its size in bytes, 2 the lowest stack address
//! the code may use, 3 the trap code, 4 the indirect-call table, 5 its length,
//! 6 the host-call table and 7 the grow hook, then one word per global. This
//! module fills those words from a
//! validated module, copies the data segments into the memory and builds the
//! call table from the element segments, so a host only has to choose the
//! addresses.

use alloc::vec;
use alloc::vec::Vec;

use varde_wasm::{ExternType, Instr, Module};

use crate::Unsupported;

pub const MEMORY_BASE: usize = 0;
pub const MEMORY_SIZE: usize = 1;
pub const STACK_LIMIT: usize = 2;
pub const TRAP: usize = 3;
pub const TABLE_BASE: usize = 4;
pub const TABLE_LEN: usize = 5;
/// Address of the host-call table, eight bytes per imported function. The
/// host fills it (D51).
pub const HOST_TABLE: usize = 6;
/// Address of the function that grows the memory, or 0: a host function
/// `extern "C" fn(instance: *mut u64, delta: u64) -> u64` that returns the old
/// size in pages and updates words 0 and 1. The host owns the allocation, so
/// the code cannot grow it alone (D52).
pub const GROW: usize = 7;
/// The globals start after the header.
pub const HEADER: usize = 8;
/// Words per call-table entry: the type index, then the code address.
pub const ENTRY: usize = 2;

/// The words a host hands to the generated code, plus the table they point at.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Layout {
    pub instance: Vec<u64>,
    pub table: Vec<u64>,
}

impl Layout {
    /// The trap code written by the last call; zero means none.
    pub fn trap(&self) -> u8 {
        self.instance[TRAP] as u8
    }

    /// Clears the trap code before the next call.
    pub fn clear_trap(&mut self) {
        self.instance[TRAP] = 0;
    }
}

fn func_types(module: &Module<'_>) -> Vec<u32> {
    let mut out = Vec::new();
    for imp in &module.imports {
        if let ExternType::Func(t) = imp.ty {
            out.push(t);
        }
    }
    out.extend_from_slice(&module.funcs);
    out
}

fn constant(expr: &[Instr]) -> Result<u64, Unsupported> {
    match expr.first() {
        Some(Instr::I32Const(v)) => Ok(*v as u32 as u64),
        Some(Instr::I64Const(v)) => Ok(*v as u64),
        Some(Instr::F32Const(bits)) => Ok(*bits as u64),
        Some(Instr::F64Const(bits)) => Ok(*bits),
        _ => Err(Unsupported::new(
            "a constant expression that is not a literal",
        )),
    }
}

/// Fills the instance for a compiled module.
///
/// `code_base` is the run-time address of the first byte of the generated
/// code, and `stride` the size of one entry offset in bytes (1 for x86-64's
/// byte offsets, 4 for ARM64's words), so the table can hold absolute
/// addresses. The host owns the memory and passes its base address and size;
/// the data segments are copied into it here.
pub fn layout(
    module: &Module<'_>,
    entries: &[Option<u32>],
    code_base: u64,
    stride: u64,
    memory_base: u64,
    memory: &mut [u8],
) -> Result<Layout, Unsupported> {
    let types = func_types(module);
    let mut instance = vec![0u64; HEADER + module.globals.len()];
    instance[MEMORY_BASE] = memory_base;
    instance[MEMORY_SIZE] = memory.len() as u64;

    for (i, g) in module.globals.iter().enumerate() {
        instance[HEADER + i] = constant(&g.init)?;
    }

    let address = |index: u32| -> Result<u64, Unsupported> {
        let at = entries
            .get(index as usize)
            .copied()
            .flatten()
            .ok_or(Unsupported::new("a table entry that points at an import"))?;
        Ok(code_base + at as u64 * stride)
    };

    let len = module.tables.first().map_or(0, |t| t.limits.min as usize);
    let mut table = vec![0u64; len * ENTRY];
    for seg in &module.elems {
        let at = constant(&seg.offset)? as usize;
        for (i, func) in seg.funcs.iter().enumerate() {
            let slot = at + i;
            if slot >= len {
                return Err(Unsupported::new("an element segment outside the table"));
            }
            let ty = *types.get(*func as usize).ok_or(Unsupported::new(
                "an element segment that names an unknown function",
            ))?;
            table[slot * ENTRY] = ty as u64;
            table[slot * ENTRY + 1] = address(*func)?;
        }
    }

    for seg in &module.data {
        let at = constant(&seg.offset)? as usize;
        let end = at + seg.bytes.len();
        if end > memory.len() {
            return Err(Unsupported::new("a data segment outside the memory"));
        }
        memory[at..end].copy_from_slice(seg.bytes);
    }

    instance[TABLE_BASE] = if len == 0 { 0 } else { table.as_ptr() as u64 };
    instance[TABLE_LEN] = len as u64;
    Ok(Layout { instance, table })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trap_code_can_be_read_and_cleared() {
        let mut layout = Layout {
            instance: vec![0; HEADER],
            table: Vec::new(),
        };
        assert_eq!(layout.trap(), 0);
        layout.instance[TRAP] = 6;
        assert_eq!(layout.trap(), 6);
        layout.clear_trap();
        assert_eq!(layout.trap(), 0);
    }
}
