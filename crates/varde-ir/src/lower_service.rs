// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Services and the messages to them (D32): the service module with its
//! mailbox, the call of a message from another module, and how thrown
//! errors travel.

use super::*;
use varde_rt::layout::{HEADER, STR_BYTES, STR_LEN};

use ValType::I32;

/// How much of a reply the caller makes room for.
const REPLY_CAP: i32 = 16 * 1024;

impl<'a> Lowerer<'_, 'a> {
    /// The messages of a service, in the order they are declared: the
    /// number of a message is its place in this list.
    pub(super) fn messages_of(&self, service: DeclId) -> Vec<DeclId> {
        let mut ids: Vec<DeclId> = self
            .env
            .ty_info(service)
            .map(|i| i.members.values().copied().collect())
            .unwrap_or_default();
        ids.retain(|d| self.env.fn_info(*d).is_some_and(|f| f.message));
        ids.sort();
        ids.dedup();
        ids
    }

    /// `lager.leggTil(...)` where `lager` is a gate to a service: the
    /// arguments go to the function that makes the call; what comes out is
    /// the task of that call.
    pub(super) fn message_call(
        &mut self,
        f: &mut Fx<'a>,
        span: Span,
        receiver: Option<&'a Expr>,
        id: DeclId,
        args: &'a [Arg],
        ty: TyId,
    ) -> TyId {
        let info = self.env.fn_info(id).cloned().expect("message");
        let Some(r) = receiver else {
            self.not_yet(f, span);
            self.zero(f, ty);
            return ty;
        };
        let gate = self.expr(f, r);
        let _ = gate;
        self.arguments(f, &info.params, info.file, &HashMap::new(), args, None);
        let call = self.msg_call_fn(id);
        f.b.call(call);
        self.task_ty(info.ret)
    }

    /// Whether a function is compiled as an async function: `async fn`
    /// and message handlers (which may wait for things too).
    pub(super) fn is_async_fn(info: &FnInfo<'_>) -> bool {
        (info.is_async || info.message) && !info.builtin
    }

    /// The enums that can be thrown across a message: every error enum.
    fn error_enums(&mut self) -> Vec<(DeclId, TyId)> {
        let Some(&error) = self.env.known.get("Error") else {
            return vec![];
        };
        let mut out = Vec::new();
        for i in 0..self.env.decls.len() {
            let d = DeclId(i as u32);
            let ok = self
                .env
                .ty_info(d)
                .is_some_and(|t| t.kind == Kind::Enum && t.generics.is_empty());
            if !ok {
                continue;
            }
            let ty = self.env.types.intern(Ty::Named(d, vec![]));
            if self.conforms(ty, error) {
                out.push((d, ty));
            }
        }
        out
    }

    /// `err_enc(box) -> String`: the declaration number of the error's type
    /// and the error itself.
    fn err_enc_fn(&mut self) -> FuncId {
        if let Some(id) = self.err_enc {
            return id;
        }
        let id = self.m.add_func(Func {
            name: "err_enc".into(),
            params: vec![I32],
            results: vec![I32],
            locals: vec![],
            body: vec![],
            export: None,
        });
        self.err_enc = Some(id);
        let mut f = Self::scratch(&[I32], &[I32]);
        let empty = self.string_literal("");
        for (d, ty) in self.error_enums() {
            let tid = self.type_id(ty);
            let repr = self.repr(ty);
            f.b.get(0);
            f.b.load(Mem::I32, HEADER);
            f.b.i32(tid);
            f.b.op(Op::I32Eq);
            f.b.open();
            let acc = f.b.local(I32);
            let head = f.b.local(I32);
            f.b.i32(4);
            f.b.call(self.rt.str_new);
            f.b.tee(head);
            f.b.i32(d.0 as i32);
            f.b.store(Mem::I32, STR_BYTES);
            f.b.get(head);
            f.b.set(acc);
            let x = f.b.local(repr.val().unwrap_or(I32));
            if repr != Repr::Void {
                f.b.get(0);
                f.b.load(mem(repr), HEADER + SLOT);
                f.b.set(x);
            }
            let e = self.enc_fn(ty);
            if repr != Repr::Void {
                f.b.get(x);
            }
            f.b.call(e);
            self.concat_into(&mut f, acc);
            f.b.get(acc);
            f.b.emit(Instr::Return);
            let then = f.b.close();
            f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
        }
        f.b.i32(empty as i32);
        *self.m.func_mut(id) = f.b.finish("err_enc", None);
        id
    }

    /// `err_dec(buf) -> box`: the error that `err_enc` wrote.
    fn err_dec_fn(&mut self) -> FuncId {
        if let Some(id) = self.err_dec {
            return id;
        }
        let id = self.m.add_func(Func {
            name: "err_dec".into(),
            params: vec![I32],
            results: vec![I32],
            locals: vec![],
            body: vec![],
            export: None,
        });
        self.err_dec = Some(id);
        let mut f = Self::scratch(&[I32], &[I32]);
        let pos = self.dec_pos();
        let n = f.b.local(I32);
        f.b.get(0);
        f.b.global_get(pos);
        f.b.op(Op::I32Add);
        f.b.load(Mem::I32, STR_BYTES);
        f.b.set(n);
        f.b.global_get(pos);
        f.b.i32(4);
        f.b.op(Op::I32Add);
        f.b.global_set(pos);
        for (d, ty) in self.error_enums() {
            f.b.get(n);
            f.b.i32(d.0 as i32);
            f.b.op(Op::I32Eq);
            f.b.open();
            let dd = self.dec_fn(ty);
            f.b.get(0);
            f.b.call(dd);
            self.box_proto(&mut f, ty);
            f.b.emit(Instr::Return);
            let then = f.b.close();
            f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
        }
        f.b.trap();
        *self.m.func_mut(id) = f.b.finish("err_dec", None);
        id
    }

    /// The async function that calls message `msg` of a service through
    /// a gate: `(gate, args...) -> task`. The task throws what the handler
    /// throws, or `TjenesteFeil.krasjet` if the service crashes.
    pub(super) fn msg_call_fn(&mut self, msg: DeclId) -> FuncId {
        if let Some(&id) = self.msg_calls.get(&msg) {
            return id;
        }
        let info = self.env.fn_info(msg).cloned().expect("message");
        let service = info.owner.expect("message of a service");
        let index = self
            .messages_of(service)
            .iter()
            .position(|m| *m == msg)
            .unwrap_or(0) as i32;
        let arg_tys: Vec<TyId> = info.params.iter().map(|p| p.ty).collect();
        let ret = info.ret;
        let mut params = vec![I32];
        for t in &arg_tys {
            params.extend(self.repr(*t).val());
        }
        let err_dec = self.err_dec_fn();
        let pos = self.dec_pos();
        let rt = self.async_rt();
        let enc: Vec<FuncId> = arg_tys.iter().map(|t| self.enc_fn(*t)).collect();
        let dec_ret = self.dec_fn(ret);
        let call = self.host("gate_call");
        let id = self.custom_async("message", &params, &mut |this, f, locals| {
            let ctx = f.async_ctx.clone().expect("async");
            let gate = locals[0];
            let (req, tl) = (f.b.local(I32), f.b.local(I32));
            // First time: encode the request and start the call.
            f.b.get(ctx.state);
            f.b.op(Op::I32Eqz);
            f.b.open();
            f.b.i32(4);
            f.b.call(this.rt.str_new);
            f.b.tee(req);
            f.b.i32(index);
            f.b.store(Mem::I32, STR_BYTES);
            let mut at = 1;
            for (k, t) in arg_tys.iter().enumerate() {
                let r = this.repr(*t);
                if r != Repr::Void {
                    f.b.get(locals[at]);
                }
                f.b.call(enc[k]);
                this.concat_into(f, req);
                if r == Repr::Ptr {
                    f.b.get(locals[at]);
                    f.b.call(this.rt.release);
                }
                if r != Repr::Void {
                    at += 1;
                }
            }
            let reply = f.b.local(I32);
            f.b.i32(REPLY_CAP);
            f.b.call(this.rt.str_new);
            f.b.set(reply);
            f.b.get(gate);
            f.b.load(Mem::I32, HEADER);
            f.b.get(req);
            f.b.i32(STR_BYTES as i32);
            f.b.op(Op::I32Add);
            f.b.get(req);
            f.b.load(Mem::I32, STR_LEN);
            f.b.get(reply);
            f.b.i32(STR_BYTES as i32);
            f.b.op(Op::I32Add);
            f.b.i32(REPLY_CAP);
            f.b.emit(Instr::CallImport(call));
            // The task owns the reply buffer.
            let op = f.b.local(I32);
            f.b.set(op);
            f.b.i32(-1);
            f.b.get(reply);
            f.b.call(rt.task_new);
            f.b.set(tl);
            f.b.get(tl);
            f.b.get(op);
            f.b.call(rt.op_register);
            let then = f.b.close();
            f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
            this.wait_for(f, tl, 1, Some(&[gate, req, tl]));
            // Done: the gate and the request are no longer needed.
            f.b.get(gate);
            f.b.call(this.rt.release);
            f.b.get(req);
            f.b.call(this.rt.release);
            // The call itself failed (the service crashed, the gate closed).
            f.b.get(tl);
            f.b.load(Mem::I32, asyn::T_STATUS);
            f.b.i32(2);
            f.b.op(Op::I32Eq);
            f.b.open();
            f.b.get(tl);
            f.b.load(Mem::I32, asyn::T_ERROR);
            f.b.call(this.rt.retain);
            f.b.get(tl);
            f.b.load(Mem::I32, asyn::T_ERROR);
            f.b.global_set(this.err);
            f.b.get(tl);
            f.b.call(this.rt.release);
            this.async_exit(f, Repr::Void, true, None);
            let then = f.b.close();
            f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
            // The reply: a byte saying ok or thrown, then the value or the error.
            let buf = f.b.local(I32);
            f.b.get(tl);
            f.b.load(Mem::I32, asyn::T_FRAME);
            f.b.set(buf);
            f.b.get(buf);
            f.b.get(tl);
            f.b.load(Mem::I32, asyn::T_RESULT);
            f.b.store(Mem::I32, STR_LEN);
            f.b.i32(1);
            f.b.global_set(pos);
            f.b.get(buf);
            f.b.i32(STR_BYTES as i32);
            f.b.op(Op::I32Add);
            f.b.load(Mem::I32U8, 0);
            f.b.open();
            f.b.get(buf);
            f.b.call(err_dec);
            f.b.global_set(this.err);
            f.b.get(tl);
            f.b.call(this.rt.release);
            this.async_exit(f, Repr::Void, true, None);
            let then = f.b.close();
            f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
            let rr = this.repr(ret);
            let value = rr.val().map(|vt| f.b.local(vt));
            f.b.get(buf);
            f.b.call(dec_ret);
            if let Some(v) = value {
                f.b.set(v);
            }
            f.b.get(tl);
            f.b.call(this.rt.release);
            this.async_exit(f, rr, false, value);
        });
        self.msg_calls.insert(msg, id);
        id
    }

    /// The async function that serves one request for message `msg`:
    /// `(self, gate, request, payload) -> task`. It decodes the arguments,
    /// runs the handler, sends the reply and lets the next request in.
    fn serve_fn(&mut self, msg: DeclId, globals: (crate::ir::GlobalId, FuncId)) -> FuncId {
        let info = self.env.fn_info(msg).cloned().expect("message");
        let arg_tys: Vec<TyId> = info.params.iter().map(|p| p.ty).collect();
        let ret = info.ret;
        let (busy, pump) = globals;
        let handler = self.instance(msg, HashMap::new());
        let (err_enc, pos) = (self.err_enc_fn(), self.dec_pos());
        let dec: Vec<FuncId> = arg_tys.iter().map(|t| self.dec_fn(*t)).collect();
        let enc_ret = self.enc_fn(ret);
        let reply_fn = self.host("gate_reply");
        self.custom_async("serve", &[I32, I32, I32, I32], &mut |this, f, locals| {
            let ctx = f.async_ctx.clone().expect("async");
            let (svc, gate, request, payload) = (locals[0], locals[1], locals[2], locals[3]);
            let tl = f.b.local(I32);
            f.b.get(ctx.state);
            f.b.op(Op::I32Eqz);
            f.b.open();
            // The message number is skipped; the arguments follow.
            f.b.i32(4);
            f.b.global_set(pos);
            f.b.get(svc);
            for (k, t) in arg_tys.iter().enumerate() {
                f.b.get(payload);
                f.b.call(dec[k]);
                let _ = t;
            }
            f.b.call(handler);
            f.b.set(tl);
            let then = f.b.close();
            f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
            this.wait_for(f, tl, 1, None);
            // The reply: 0 and the value, or 1 and the error.
            let (tag, body) = (f.b.local(I32), f.b.local(I32));
            let failed = f.b.local(I32);
            f.b.get(tl);
            f.b.load(Mem::I32, asyn::T_STATUS);
            f.b.i32(2);
            f.b.op(Op::I32Eq);
            f.b.set(failed);
            f.b.get(failed);
            f.b.open();
            f.b.i32(1);
            f.b.set(tag);
            f.b.get(tl);
            f.b.load(Mem::I32, asyn::T_ERROR);
            f.b.call(err_enc);
            f.b.set(body);
            let then = f.b.close();
            f.b.open();
            f.b.i32(0);
            f.b.set(tag);
            let rr = this.repr(ret);
            if rr != Repr::Void {
                f.b.get(tl);
                f.b.load(Mem::I64, asyn::T_RESULT);
                match rr {
                    Repr::I64 => {}
                    Repr::F64 => f.b.op(Op::F64ReinterpretI64),
                    _ => f.b.op(Op::I32WrapI64),
                }
            }
            f.b.call(enc_ret);
            f.b.set(body);
            let els = f.b.close();
            f.b.emit(Instr::If(BlockType::Empty, then, els));
            let head = f.b.local(I32);
            f.b.i32(1);
            f.b.call(this.rt.str_new);
            f.b.tee(head);
            f.b.get(tag);
            f.b.store(Mem::I32Store8, STR_BYTES);
            f.b.get(head);
            f.b.get(body);
            f.b.call(this.rt.str_concat);
            let whole = f.b.local(I32);
            f.b.set(whole);
            f.b.get(gate);
            f.b.get(request);
            f.b.i32(0);
            f.b.get(whole);
            f.b.i32(STR_BYTES as i32);
            f.b.op(Op::I32Add);
            f.b.get(whole);
            f.b.load(Mem::I32, STR_LEN);
            f.b.emit(Instr::CallImport(reply_fn));
            for l in [whole, head, body, tl, payload] {
                f.b.get(l);
                f.b.call(this.rt.release);
            }
            f.b.get(svc);
            f.b.call(this.rt.release);
            // Next request.
            f.b.i32(0);
            f.b.global_set(busy);
            f.b.call(pump);
            this.async_exit(f, Repr::Void, false, None);
        })
    }

    /// Builds the exports of a service module: `start`, `gate_message`,
    /// `alloc`, `resume`.
    pub(super) fn service_entry(&mut self, decl: DeclId) -> Result<(), Diagnostic> {
        let ty = self.env.types.intern(Ty::Named(decl, vec![]));
        let art = self.async_rt();
        let int = |name: &str| crate::ir::Global {
            name: name.into(),
            ty: I32,
            mutable: true,
            init: Instr::I32Const(0),
        };
        let svc = self.m.add_global(int("service"));
        let busy = self.m.add_global(int("busy"));
        let mailbox = self.m.add_global(int("mailbox"));
        let ptr_drop = self.m.table_index(self.rt.arr_ptr_drop) as i32;
        let pump = self.m.add_func(Func {
            name: "pump".into(),
            params: vec![],
            results: vec![],
            locals: vec![],
            body: vec![],
            export: None,
        });
        let messages = self.messages_of(decl);
        let serves: Vec<FuncId> = messages
            .iter()
            .map(|m| self.serve_fn(*m, (busy, pump)))
            .collect();

        // pump(): start the next request if none is being served.
        let mut b = FuncBuilder::new(&[], &[]);
        let (q, n, t) = (b.local(I32), b.local(I32), b.local(I32));
        b.global_get(busy);
        b.if_(|b| b.emit(Instr::Return));
        b.global_get(mailbox);
        b.tee(q);
        b.op(Op::I32Eqz);
        b.if_(|b| b.emit(Instr::Return));
        b.get(q);
        b.load(Mem::I32, varde_rt::layout::ARR_LEN);
        b.tee(n);
        b.op(Op::I32Eqz);
        b.if_(|b| b.emit(Instr::Return));
        b.get(q);
        b.load(Mem::I32, varde_rt::layout::ARR_ELEMS);
        b.set(t);
        b.get(q);
        b.i32(varde_rt::layout::ARR_ELEMS as i32);
        b.op(Op::I32Add);
        b.get(q);
        b.i32(varde_rt::layout::ARR_ELEMS as i32 + 8);
        b.op(Op::I32Add);
        b.get(n);
        b.i32(1);
        b.op(Op::I32Sub);
        b.i32(8);
        b.op(Op::I32Mul);
        b.emit(Instr::MemoryCopy);
        b.get(q);
        b.get(n);
        b.i32(1);
        b.op(Op::I32Sub);
        b.store(Mem::I32, varde_rt::layout::ARR_LEN);
        b.i32(1);
        b.global_set(busy);
        b.get(t);
        b.call(art.enqueue_root);
        b.get(t);
        b.call(self.rt.release);
        *self.m.func_mut(pump) = b.finish("pump", None);

        // start(): make the service.
        let mut f = Self::scratch(&[], &[]);
        f.owner = Some(decl);
        let inst = self.unit_instance(&mut f, ty, 2);
        f.b.get(inst);
        f.b.global_set(svc);
        f.b.call(art.run);
        self.m.add_func(f.b.finish("start", Some("start")));

        // alloc(len) and resume(op, status, value), as in an app.
        let mut b = FuncBuilder::new(&[I32], &[I32]);
        b.get(0);
        b.i32(-1);
        b.call(self.rt.alloc);
        b.i32(HEADER as i32);
        b.op(Op::I32Add);
        self.m.add_func(b.finish("alloc", Some("alloc")));
        let mut b = FuncBuilder::new(&[I32, I32, ValType::I64], &[]);
        b.get(0);
        b.get(1);
        b.get(2);
        b.call(art.complete_op);
        b.call(art.run);
        self.m.add_func(b.finish("resume", Some("resume")));

        // gate_message(gate, request, ptr, len): a request arrives.
        let mut b = FuncBuilder::new(&[I32, I32, I32, I32], &[]);
        let (payload, msg, t, q, n) = (
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
        );
        b.get(3);
        b.call(self.rt.str_new);
        b.tee(payload);
        b.i32(STR_BYTES as i32);
        b.op(Op::I32Add);
        b.get(2);
        b.get(3);
        b.emit(Instr::MemoryCopy);
        // The buffer the host got from `alloc` is ours to free.
        b.get(2);
        b.i32(HEADER as i32);
        b.op(Op::I32Sub);
        b.call(self.rt.release);
        // A request shorter than a message number is nonsense.
        b.get(3);
        b.i32(4);
        b.op(Op::I32LtU);
        b.if_(|b| b.trap());
        b.get(payload);
        b.load(Mem::I32, STR_BYTES);
        b.set(msg);
        let reply_fn = self.host("gate_reply");
        for (i, serve) in serves.iter().enumerate() {
            b.get(msg);
            b.i32(i as i32);
            b.op(Op::I32Eq);
            b.if_(|b| {
                b.global_get(svc);
                b.call(self.rt.retain);
                b.global_get(svc);
                b.get(0);
                b.get(1);
                b.get(payload);
                b.call(*serve);
                b.set(t);
            });
        }
        // Unknown message: answer with an error and stop.
        b.get(t);
        b.op(Op::I32Eqz);
        b.if_(|b| {
            b.get(0);
            b.get(1);
            b.i32(3);
            b.i32(0);
            b.i32(0);
            b.emit(Instr::CallImport(reply_fn));
            b.get(payload);
            b.call(self.rt.release);
            b.emit(Instr::Return);
        });
        // Queue it; `pump` starts it when the one before is done.
        b.global_get(mailbox);
        b.tee(q);
        b.op(Op::I32Eqz);
        b.if_(|b| {
            b.i32(4);
            b.i32(ptr_drop);
            b.call(self.rt.arr_alloc);
            b.set(q);
        });
        b.get(q);
        b.get(q);
        b.load(Mem::I32, varde_rt::layout::ARR_LEN);
        b.i32(1);
        b.op(Op::I32Add);
        b.i32(1);
        b.call(self.rt.arr_reserve);
        b.set(q);
        b.get(q);
        b.load(Mem::I32, varde_rt::layout::ARR_LEN);
        b.set(n);
        b.get(q);
        b.get(n);
        b.i32(8);
        b.op(Op::I32Mul);
        b.op(Op::I32Add);
        b.get(t);
        b.store(Mem::I32, varde_rt::layout::ARR_ELEMS);
        b.get(q);
        b.get(n);
        b.i32(1);
        b.op(Op::I32Add);
        b.store(Mem::I32, varde_rt::layout::ARR_LEN);
        b.get(q);
        b.global_set(mailbox);
        b.call(pump);
        b.call(art.run);
        self.m
            .add_func(b.finish("gate_message", Some("gate_message")));
        let _ = svc;
        Ok(())
    }
}
