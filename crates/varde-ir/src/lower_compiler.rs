// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V10.1b: the `kompilator` unit and its V9 memory ABI (decision D78).
//!
//! A compiler unit owns a `kompilere(String) -> Kompileringsresultat`
//! function, where `Kompileringsresultat` is declared in the unit's package as
//!
//! ```text
//! enum Kompileringsresultat { ok([UInt8]) feil(String) }
//! ```
//!
//! The declaration is verified structurally (name, no generics, exactly these
//! two cases with exactly these payload types); the case order is free, the
//! tag and payload offset are derived from the declaration. The prelude
//! `Result` is deliberately not the ABI. The legacy `-> [UInt8]` signature
//! stays accepted until V10.5. `throws` and `async` are rejected: the ABI has
//! nothing that would look at the error register or await a future.
//!
//! The generated module exposes the same input/result/error buffers as
//! `crates/varde-selfhost`: the host writes UTF-8 source at
//! `varde_input_ptr()`, calls `varde_compile(len)`, and reads either the
//! module bytes or a diagnostic. The ABI is only a transport; the compiler
//! logic in the unit is written in Varde.
//!
//! Status codes returned by `varde_compile` (the Tindr contract, unchanged):
//!   0 = success, result buffer contains WASM bytes
//!   1 = compiler error, error buffer contains UTF-8 diagnostic text
//!   2 = invalid input (too large or not UTF-8)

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
                    "a compiler unit needs a 'kompilere(kilde: String) -> Kompileringsresultat' function",
                )
            })?;
        let function =
            self.env.fn_info(compile).cloned().ok_or_else(|| {
                Diagnostic::new(info.span, "the compiler function has no signature")
            })?;
        let one_string =
            function.params.len() == 1 && self.prim(function.params[0].ty) == Some(Prim::String);
        if function.throws {
            return Err(Diagnostic::new(
                function.span,
                "the compiler function 'kompilere' must not be 'throws': report failures with the 'feil' case of 'Kompileringsresultat'",
            ));
        }
        // Either the dedicated enum (verified by structure) or the legacy `[UInt8]`.
        let abi = self.compiler_abi(function.ret);
        let returns_legacy_bytes = matches!(
            self.env.types.get(function.ret),
            Ty::Array(e) if self.prim(*e) == Some(Prim::UInt8)
        );
        if !one_string || !(abi.is_some() || returns_legacy_bytes) || function.is_async {
            return Err(Diagnostic::new(
                function.span,
                "the compiler function 'kompilere' must be 'fn kompilere(kilde: String) -> Kompileringsresultat' (not async), \
                     with the enum declared exactly as: enum Kompileringsresultat { ok([UInt8]) feil(String) } \
                     (the legacy '-> [UInt8]' is still accepted)"
                    .to_string(),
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
        // handle Result<[UInt8], String>, and publish either result or error.
        let mut b = FuncBuilder::new(&[I32], &[I32]);
        let p = b.local(I32);
        let s = b.local(I32);
        let ret = b.local(I32);
        let out = b.local(I32);
        let is_ok = b.local(I32);
        let err_msg = b.local(I32);
        let prev = b.local(I32);
        b.global_get(result);
        b.tee(prev);
        b.if_(|b| {
            b.get(prev);
            b.call(self.rt.release);
        });
        b.i32(0);
        b.global_set(result);

        b.global_get(error);
        b.tee(prev);
        b.if_(|b| {
            b.get(prev);
            b.call(self.rt.release);
        });
        b.i32(0);
        b.global_set(error);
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
        b.set(ret);
        if let Some(ok_index) = abi {
            // An enum cell: the case index at HEADER, field 0 of the case at
            // `case_offset(0)`. Both cases have exactly one field.
            let payload = case_offset(0);
            b.get(ret);
            b.load(Mem::I32, HEADER);
            b.i32(ok_index as i32);
            b.op(Op::I32Eq);
            b.set(is_ok);
            b.get(is_ok);
            b.if_else(
                BlockType::Value(I32),
                |b| {
                    // `ok`: `bytes_pack` borrows the array, the enum owns it.
                    b.get(ret);
                    b.load(Mem::I32, payload);
                    b.set(out);
                    b.get(out);
                    b.call(self.rt.bytes_pack);
                    b.set(out);
                    b.get(out);
                    b.global_set(result);
                    b.get(ret);
                    b.call(self.rt.release);
                    b.i32(0);
                },
                |b| {
                    // `feil`: keep the text alive past the enum's release.
                    b.get(ret);
                    b.load(Mem::I32, payload);
                    b.set(err_msg);
                    b.get(err_msg);
                    b.call(self.rt.retain);
                    b.get(err_msg);
                    b.global_set(error);
                    b.get(ret);
                    b.call(self.rt.release);
                    b.i32(1);
                },
            );
        } else {
            // Legacy [UInt8] return: always success. `bytes_pack` borrows
            // the array, so the unit's returned value is released here.
            b.get(ret);
            b.call(self.rt.bytes_pack);
            b.set(out);
            b.get(ret);
            b.call(self.rt.release);
            b.get(out);
            b.global_set(result);
            b.i32(0);
        }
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

    /// The index of the `ok` case when `ty` is the dedicated
    /// `Kompileringsresultat` enum, verified by structure: a non-generic enum
    /// of exactly that name with exactly the cases `ok([UInt8])` and
    /// `feil(String)` in either order. `None` for anything else, including
    /// the prelude `Result`.
    fn compiler_abi(&self, ty: TyId) -> Option<usize> {
        let Ty::Named(decl, args) = self.env.types.get(ty).clone() else {
            return None;
        };
        let info = self.env.ty_info(decl)?;
        if info.kind != Kind::Enum
            || info.name != "Kompileringsresultat"
            || !args.is_empty()
            || !info.generics.is_empty()
            || info.cases.len() != 2
        {
            return None;
        }
        let one_field = |case: &varde_types::env::CaseInfo| match case.fields.as_slice() {
            [(_, field)] => Some(*field),
            _ => None,
        };
        let ok = info.cases.iter().position(|c| c.name == "ok")?;
        let feil = info.cases.iter().position(|c| c.name == "feil")?;
        let bytes = matches!(
            self.env.types.get(one_field(&info.cases[ok])?),
            Ty::Array(e) if self.prim(*e) == Some(Prim::UInt8)
        );
        let text = self.prim(one_field(&info.cases[feil])?) == Some(Prim::String);
        (bytes && text).then_some(ok)
    }
}
