// SPDX-License-Identifier: Apache-2.0
//! V10.1: the `kompilator` unit and its V9 memory ABI.
//!
//! A compiler unit owns a `kompilere(String) -> [UInt8]` function. The
//! generated module exposes the same input/result/error buffers as
//! `crates/varde-selfhost`: the host writes UTF-8 source at
//! `varde_input_ptr()`, calls `varde_compile(len)`, and reads either the
//! module bytes or a diagnostic. The ABI is only a transport; the compiler
//! logic in the unit is written in Varde.

use super::*;
use crate::ir::ValType::I32;
use crate::rt::static_str;
use varde_rt::layout::{HEADER, STR_BYTES, STR_LEN};

/// Largest source accepted through the ABI, as in the V9 selfhost module.
pub(super) const INPUT_CAPACITY: i32 = 4 << 20;

impl<'a> Lowerer<'_, 'a> {
    /// Builds the exports of a compiler unit: the V9 memory ABI around the
    /// unit's `kompilere` function.
    pub(super) fn compiler_entry(&mut self, decl: DeclId) -> Result<(), Diagnostic> {
        let info = self
            .env
            .ty_info(decl)
            .cloned()
            .ok_or_else(|| Diagnostic::new(Span { start: 0, end: 0 }, "not a compiler unit"))?;
        let compile = info
            .members
            .get("kompilere")
            .or_else(|| info.members.get("compile"))
            .copied()
            .ok_or_else(|| {
                Diagnostic::new(
                    info.span,
                    "a compiler unit needs a 'kompilere(kilde: String) -> [UInt8]' function",
                )
            })?;
        let function =
            self.env.fn_info(compile).cloned().ok_or_else(|| {
                Diagnostic::new(info.span, "the compiler function has no signature")
            })?;
        let one_string =
            function.params.len() == 1 && self.prim(function.params[0].ty) == Some(Prim::String);
        let returns_bytes = matches!(
            self.env.types.get(function.ret),
            Ty::Array(e) if self.prim(*e) == Some(Prim::UInt8)
        );
        if !one_string || !returns_bytes || function.is_async || function.throws {
            return Err(Diagnostic::new(
                function.span,
                "the compiler function must be 'fn kompilere(kilde: String) -> [UInt8]'",
            ));
        }
        let compile_fn = self.instance(compile, HashMap::new());

        let int = |name: &str| crate::ir::Global {
            name: name.into(),
            ty: I32,
            mutable: true,
            init: Instr::I32Const(0),
        };
        let input = self.m.add_global(int("compiler_input"));
        let result = self.m.add_global(int("compiler_result"));
        let error = self.m.add_global(int("compiler_error"));
        let too_large = static_str(
            &mut self.m,
            "the source is larger than the compiler's input buffer",
        );
        let not_utf8 = static_str(&mut self.m, "the source is not valid UTF-8");

        // varde_input_ptr(): allocate the writable raw input buffer once.
        let mut b = FuncBuilder::new(&[], &[I32]);
        let p = b.local(I32);
        b.global_get(input);
        b.tee(p);
        b.op(Op::I32Eqz);
        b.if_(|b| {
            b.i32(INPUT_CAPACITY);
            b.i32(-1);
            b.call(self.rt.alloc);
            b.tee(p);
            b.global_set(input);
        });
        b.get(p);
        b.i32(HEADER as i32);
        b.op(Op::I32Add);
        self.m
            .add_func(b.finish("varde_input_ptr", Some("varde_input_ptr")));

        // varde_input_capacity().
        let mut b = FuncBuilder::new(&[], &[I32]);
        b.i32(INPUT_CAPACITY);
        self.m
            .add_func(b.finish("varde_input_capacity", Some("varde_input_capacity")));

        // varde_compile(len): copy the input into a String, run the unit,
        // pack the resulting bytes, and publish either result or error.
        let mut b = FuncBuilder::new(&[I32], &[I32]);
        let p = b.local(I32);
        let s = b.local(I32);
        let bytes = b.local(I32);
        let out = b.local(I32);
        b.i32(0);
        b.global_set(error);
        b.i32(0);
        b.global_set(result);
        b.get(0);
        b.i32(INPUT_CAPACITY);
        b.op(Op::I32GtU);
        b.if_(|b| {
            b.i32(too_large as i32);
            b.global_set(error);
            b.i32(2);
            b.emit(Instr::Return);
        });
        // Make sure the input buffer exists before the copy.
        b.global_get(input);
        b.tee(p);
        b.op(Op::I32Eqz);
        b.if_(|b| {
            b.i32(INPUT_CAPACITY);
            b.i32(-1);
            b.call(self.rt.alloc);
            b.tee(p);
            b.global_set(input);
        });
        b.get(0);
        b.call(self.rt.str_new);
        b.set(s);
        b.get(s);
        b.i32(STR_BYTES as i32);
        b.op(Op::I32Add);
        b.get(p);
        b.i32(HEADER as i32);
        b.op(Op::I32Add);
        b.get(0);
        b.emit(Instr::MemoryCopy);
        // The ABI receives UTF-8 source, like the V9 compiler.
        b.get(s);
        b.call(self.rt.utf8_valid);
        b.op(Op::I32Eqz);
        b.if_(|b| {
            b.get(s);
            b.call(self.rt.release);
            b.i32(not_utf8 as i32);
            b.global_set(error);
            b.i32(2);
            b.emit(Instr::Return);
        });
        // The unit owns the String passed to it.
        b.get(s);
        b.call(compile_fn);
        b.set(bytes);
        b.get(bytes);
        b.call(self.rt.bytes_pack);
        b.set(out);
        b.get(bytes);
        b.call(self.rt.release);
        b.get(out);
        b.global_set(result);
        b.i32(0);
        self.m
            .add_func(b.finish("varde_compile", Some("varde_compile")));

        // Pointer/length getters for the two owned output blocks.
        for (name, global) in [("varde_result_ptr", result), ("varde_error_ptr", error)] {
            let mut b = FuncBuilder::new(&[], &[I32]);
            let p = b.local(I32);
            b.global_get(global);
            b.tee(p);
            b.if_else(
                BlockType::Value(I32),
                |b| {
                    b.get(p);
                    b.i32(STR_BYTES as i32);
                    b.op(Op::I32Add);
                },
                |b| b.i32(0),
            );
            self.m.add_func(b.finish(name, Some(name)));
        }
        for (name, global) in [("varde_result_len", result), ("varde_error_len", error)] {
            let mut b = FuncBuilder::new(&[], &[I32]);
            b.global_get(global);
            b.if_else(
                BlockType::Value(I32),
                |b| {
                    b.global_get(global);
                    b.load(Mem::I32, STR_LEN);
                },
                |b| b.i32(0),
            );
            self.m.add_func(b.finish(name, Some(name)));
        }
        Ok(())
    }
}
