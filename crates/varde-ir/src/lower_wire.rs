// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! The format of messages between an app and a service (D32): one
//! encoding function and one decoding function per type, made on first use.
//! Everything is a `String` of bytes; both sides know the types, so nothing
//! in the stream says what comes next.

use super::*;
use varde_rt::layout::{ARR_ELEMS, ARR_LEN, HEADER, STR_BYTES, STR_LEN};

use ValType::I32;

impl<'a> Lowerer<'_, 'a> {
    /// A new string of `n` zeroed bytes with `store` run on its payload.
    fn small(&mut self, f: &mut Fx<'a>, n: i32, put: impl FnOnce(&mut Fx<'a>, u32)) -> u32 {
        let s = f.b.local(I32);
        f.b.i32(n);
        f.b.call(self.rt.str_new);
        f.b.set(s);
        put(f, s);
        s
    }

    /// `acc = acc + piece`, where `piece` is the string in local `p`.
    fn join(&mut self, f: &mut Fx<'a>, acc: u32, p: u32) {
        f.b.get(p);
        self.concat_into(f, acc);
    }

    /// `enc(value) -> String` for a borrowed value of `ty`.
    pub(super) fn enc_fn(&mut self, ty: TyId) -> FuncId {
        if let Some(&id) = self.enc_fns.get(&ty) {
            return id;
        }
        let repr = self.repr(ty);
        let params: Vec<ValType> = repr.val().into_iter().collect();
        let id = self.m.add_func(Func {
            name: "enc".into(),
            params: params.clone(),
            results: vec![I32],
            locals: vec![],
            body: vec![],
            export: None,
        });
        self.enc_fns.insert(ty, id);
        let mut f = Self::scratch(&params, &[I32]);
        let acc = f.b.local(I32);
        let empty = self.string_literal("");
        f.b.i32(empty as i32);
        f.b.set(acc);
        let v = 0u32;
        match self.env.types.get(ty).clone() {
            Ty::Void => {}
            _ if repr == Repr::I64 => {
                let p = self.small(&mut f, 8, |f, s| {
                    f.b.get(s);
                    f.b.get(v);
                    f.b.store(Mem::I64, STR_BYTES);
                });
                self.join(&mut f, acc, p);
            }
            _ if repr == Repr::F64 => {
                let p = self.small(&mut f, 8, |f, s| {
                    f.b.get(s);
                    f.b.get(v);
                    f.b.store(Mem::F64, STR_BYTES);
                });
                self.join(&mut f, acc, p);
            }
            _ if repr == Repr::I32 => {
                let p = self.small(&mut f, 4, |f, s| {
                    f.b.get(s);
                    f.b.get(v);
                    f.b.store(Mem::I32, STR_BYTES);
                });
                self.join(&mut f, acc, p);
            }
            Ty::Prim(Prim::String) => {
                let p = self.small(&mut f, 4, |f, s| {
                    f.b.get(s);
                    f.b.get(v);
                    f.b.load(Mem::I32, STR_LEN);
                    f.b.store(Mem::I32, STR_BYTES);
                });
                self.join(&mut f, acc, p);
                // `concat_into` releases what it joins: give it its own reference.
                f.b.get(v);
                f.b.call(self.rt.retain);
                f.b.get(v);
                self.concat_into(&mut f, acc);
            }
            Ty::Optional(inner) => {
                let p = self.small(&mut f, 1, |f, s| {
                    f.b.get(s);
                    f.b.get(v);
                    f.b.i32(0);
                    f.b.op(Op::I32Ne);
                    f.b.store(Mem::I32Store8, STR_BYTES);
                });
                self.join(&mut f, acc, p);
                f.b.get(v);
                f.b.open();
                let x = self.unwrap_into(&mut f, v, inner);
                let e = self.enc_fn(inner);
                if self.repr(inner) != Repr::Void {
                    f.b.get(x);
                }
                f.b.call(e);
                self.concat_into(&mut f, acc);
                let then = f.b.close();
                f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
            }
            Ty::Array(_) | Ty::Dict(..) => {
                let elem = self.arr_elem(ty).unwrap_or(Types::ERROR);
                let n = f.b.local(I32);
                f.b.get(v);
                f.b.load(Mem::I32, ARR_LEN);
                f.b.set(n);
                let p = self.small(&mut f, 4, |f, s| {
                    f.b.get(s);
                    f.b.get(n);
                    f.b.store(Mem::I32, STR_BYTES);
                });
                self.join(&mut f, acc, p);
                let e = self.enc_fn(elem);
                let er = self.repr(elem);
                self.count_loop(&mut f, n, &mut |this, f, i| {
                    let x = f.b.local(er.val().unwrap_or(I32));
                    Self::elem_at(f, v, i, Self::compact(elem));
                    f.b.load(this.elem_mem(elem).0, ARR_ELEMS);
                    f.b.set(x);
                    if er != Repr::Void {
                        f.b.get(x);
                    }
                    f.b.call(e);
                    this.concat_into(f, acc);
                });
            }
            Ty::Named(d, _) if self.kind_of(d) == Some(Kind::Enum) => {
                let cases = self.enum_cases(ty).unwrap_or_default();
                let tag = f.b.local(I32);
                f.b.get(v);
                if repr == Repr::Ptr {
                    f.b.load(Mem::I32, HEADER);
                }
                f.b.set(tag);
                let p = self.small(&mut f, 4, |f, s| {
                    f.b.get(s);
                    f.b.get(tag);
                    f.b.store(Mem::I32, STR_BYTES);
                });
                self.join(&mut f, acc, p);
                if repr == Repr::Ptr {
                    for (i, (_, fields)) in cases.iter().enumerate() {
                        if fields.is_empty() {
                            continue;
                        }
                        f.b.get(tag);
                        f.b.i32(i as i32);
                        f.b.op(Op::I32Eq);
                        f.b.open();
                        for (j, (_, ft)) in fields.iter().enumerate() {
                            let r = self.repr(*ft);
                            let x = self.field_into(&mut f, v, r, case_offset(j));
                            let e = self.enc_fn(*ft);
                            if r != Repr::Void {
                                f.b.get(x);
                            }
                            f.b.call(e);
                            self.concat_into(&mut f, acc);
                        }
                        let then = f.b.close();
                        f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
                    }
                }
            }
            Ty::Named(d, _) if self.kind_of(d) == Some(Kind::Struct) => {
                for slot in self.slots(ty).unwrap_or_default() {
                    let x = self.field_into(&mut f, v, slot.repr, slot.offset);
                    let e = self.enc_fn(slot.ty);
                    if slot.repr != Repr::Void {
                        f.b.get(x);
                    }
                    f.b.call(e);
                    self.concat_into(&mut f, acc);
                }
            }
            Ty::Tuple(_) => {
                for slot in self.slots(ty).unwrap_or_default() {
                    let x = self.field_into(&mut f, v, slot.repr, slot.offset);
                    let e = self.enc_fn(slot.ty);
                    if slot.repr != Repr::Void {
                        f.b.get(x);
                    }
                    f.b.call(e);
                    self.concat_into(&mut f, acc);
                }
            }
            _ => {
                // Classes, functions and handles cannot be sent (the checker
                // keeps most of them out of messages).
                if self.failed.is_none() {
                    self.failed = Some(Diagnostic::new(Span { start: 0, end: 0 }, NOT_YET));
                }
            }
        }
        f.b.get(acc);
        *self.m.func_mut(id) = f.b.finish("enc", None);
        id
    }

    /// Checks that `n` more bytes are left in the string in local `buf`
    /// from the position in the global `dec_pos`, and traps otherwise (a
    /// corrupt message).
    fn dec_room(&mut self, f: &mut Fx<'a>, buf: u32, n: i32) {
        let pos = self.dec_pos();
        f.b.global_get(pos);
        f.b.i32(n);
        f.b.op(Op::I32Add);
        f.b.get(buf);
        f.b.load(Mem::I32, STR_LEN);
        f.b.op(Op::I32GtU);
        f.b.if_(|b| b.trap());
    }

    pub(super) fn dec_pos(&mut self) -> crate::ir::GlobalId {
        if let Some(g) = self.dec_pos {
            return g;
        }
        let g = self.m.add_global(crate::ir::Global {
            name: "dec_pos".into(),
            ty: I32,
            mutable: true,
            init: Instr::I32Const(0),
        });
        self.dec_pos = Some(g);
        g
    }

    /// Reads a fixed-size value at `dec_pos`; leaves it on the stack.
    fn dec_load(&mut self, f: &mut Fx<'a>, buf: u32, m: Mem, size: i32) {
        self.dec_room(f, buf, size);
        let pos = self.dec_pos();
        f.b.get(buf);
        f.b.global_get(pos);
        f.b.op(Op::I32Add);
        f.b.load(m, STR_BYTES);
        f.b.global_get(pos);
        f.b.i32(size);
        f.b.op(Op::I32Add);
        f.b.global_set(pos);
    }

    /// `dec(buf) -> value` (+1): reads a value of `ty` from the string at
    /// `dec_pos`, which moves past it.
    pub(super) fn dec_fn(&mut self, ty: TyId) -> FuncId {
        if let Some(&id) = self.dec_fns.get(&ty) {
            return id;
        }
        let repr = self.repr(ty);
        let results: Vec<ValType> = repr.val().into_iter().collect();
        let id = self.m.add_func(Func {
            name: "dec".into(),
            params: vec![I32],
            results: results.clone(),
            locals: vec![],
            body: vec![],
            export: None,
        });
        self.dec_fns.insert(ty, id);
        let mut f = Self::scratch(&[I32], &results);
        let buf = 0u32;
        let pos = self.dec_pos();
        match self.env.types.get(ty).clone() {
            Ty::Void => {}
            _ if repr == Repr::I64 => self.dec_load(&mut f, buf, Mem::I64, 8),
            _ if repr == Repr::F64 => self.dec_load(&mut f, buf, Mem::F64, 8),
            _ if repr == Repr::I32 => self.dec_load(&mut f, buf, Mem::I32, 4),
            Ty::Prim(Prim::String) => {
                let n = f.b.local(I32);
                self.dec_load(&mut f, buf, Mem::I32, 4);
                f.b.set(n);
                self.dec_room_dyn(&mut f, buf, n);
                let s = f.b.local(I32);
                f.b.get(n);
                f.b.call(self.rt.str_new);
                f.b.set(s);
                f.b.get(s);
                f.b.i32(STR_BYTES as i32);
                f.b.op(Op::I32Add);
                f.b.get(buf);
                f.b.global_get(pos);
                f.b.op(Op::I32Add);
                f.b.i32(STR_BYTES as i32);
                f.b.op(Op::I32Add);
                f.b.get(n);
                f.b.emit(Instr::MemoryCopy);
                f.b.global_get(pos);
                f.b.get(n);
                f.b.op(Op::I32Add);
                f.b.global_set(pos);
                f.b.get(s);
            }
            Ty::Optional(inner) => {
                self.dec_room(&mut f, buf, 1);
                let flag = f.b.local(I32);
                f.b.get(buf);
                f.b.global_get(pos);
                f.b.op(Op::I32Add);
                f.b.load(Mem::I32U8, STR_BYTES);
                f.b.set(flag);
                f.b.global_get(pos);
                f.b.i32(1);
                f.b.op(Op::I32Add);
                f.b.global_set(pos);
                f.b.get(flag);
                f.b.open();
                let d = self.dec_fn(inner);
                f.b.get(buf);
                f.b.call(d);
                self.coerce(&mut f, inner, ty, Span { start: 0, end: 0 });
                let then = f.b.close();
                f.b.open();
                f.b.i32(0);
                let els = f.b.close();
                f.b.emit(Instr::If(BlockType::Value(I32), then, els));
            }
            Ty::Array(_) | Ty::Dict(..) => {
                let elem = self.arr_elem(ty).unwrap_or(Types::ERROR);
                let n = f.b.local(I32);
                self.dec_load(&mut f, buf, Mem::I32, 4);
                f.b.set(n);
                // Every element takes at least a byte: a count larger than
                // what is left is corrupt.
                self.dec_room_dyn(&mut f, buf, n);
                let a = f.b.local(I32);
                f.b.get(n);
                let drop = self.arr_drop(elem);
                f.b.i32(drop);
                f.b.call(self.rt.arr_alloc);
                f.b.set(a);
                let d = self.dec_fn(elem);
                let er = self.repr(elem);
                self.count_loop(&mut f, n, &mut |this, f, _| {
                    let x = f.b.local(er.val().unwrap_or(I32));
                    f.b.get(buf);
                    f.b.call(d);
                    if er != Repr::Void {
                        f.b.set(x);
                    }
                    this.arr_push(f, a, x, elem);
                });
                f.b.get(a);
            }
            Ty::Named(d, _) if self.kind_of(d) == Some(Kind::Enum) => {
                let cases = self.enum_cases(ty).unwrap_or_default();
                let tag = f.b.local(I32);
                self.dec_load(&mut f, buf, Mem::I32, 4);
                f.b.set(tag);
                f.b.get(tag);
                f.b.i32(cases.len() as i32);
                f.b.op(Op::I32GeU);
                f.b.if_(|b| b.trap());
                if repr == Repr::I32 {
                    f.b.get(tag);
                } else {
                    let width = cases.iter().map(|c| c.1.len()).max().unwrap_or(0);
                    let drop = self.enum_drop(ty);
                    let p = f.b.local(I32);
                    f.b.i32(SLOT as i32 * (width as i32 + 1));
                    f.b.i32(drop);
                    f.b.call(self.rt.alloc);
                    f.b.tee(p);
                    f.b.get(tag);
                    f.b.store(Mem::I32, HEADER);
                    for (i, (_, fields)) in cases.iter().enumerate() {
                        if fields.is_empty() {
                            continue;
                        }
                        f.b.get(tag);
                        f.b.i32(i as i32);
                        f.b.op(Op::I32Eq);
                        f.b.open();
                        for (j, (_, ft)) in fields.iter().enumerate() {
                            let r = self.repr(*ft);
                            let dd = self.dec_fn(*ft);
                            f.b.get(p);
                            f.b.get(buf);
                            f.b.call(dd);
                            if r == Repr::Void {
                                continue;
                            }
                            f.b.store(mem(r), case_offset(j));
                        }
                        let then = f.b.close();
                        f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
                    }
                    f.b.get(p);
                }
            }
            Ty::Named(d, _) if self.kind_of(d) != Some(Kind::Struct) => {
                if self.failed.is_none() {
                    self.failed = Some(Diagnostic::new(Span { start: 0, end: 0 }, NOT_YET));
                }
                self.zero(&mut f, ty);
            }
            Ty::Named(..) | Ty::Tuple(_) => {
                let slots = self.slots(ty).unwrap_or_default();
                let mut values = Vec::new();
                for slot in &slots {
                    let dd = self.dec_fn(slot.ty);
                    f.b.get(buf);
                    f.b.call(dd);
                    values.push(self.stash(&mut f, slot.repr, false));
                }
                self.alloc_instance(&mut f, ty, &slots, values);
            }
            _ => {
                if self.failed.is_none() {
                    self.failed = Some(Diagnostic::new(Span { start: 0, end: 0 }, NOT_YET));
                }
                self.zero(&mut f, ty);
            }
        }
        *self.m.func_mut(id) = f.b.finish("dec", None);
        id
    }

    /// Like `dec_room`, for a size in local `n`.
    fn dec_room_dyn(&mut self, f: &mut Fx<'a>, buf: u32, n: u32) {
        let pos = self.dec_pos();
        f.b.global_get(pos);
        f.b.get(n);
        f.b.op(Op::I32Add);
        f.b.get(buf);
        f.b.load(Mem::I32, STR_LEN);
        f.b.op(Op::I32GtU);
        f.b.if_(|b| b.trap());
    }
}
