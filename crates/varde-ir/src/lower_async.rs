// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! `async` (D31): tasks, the scheduler, `await`, and async functions as
//! state machines whose locals live in a frame on the heap.
//!
//! An `async fn` becomes two functions. The *step* function takes the task
//! and does the work; where it must wait it records which `await` it is at
//! and returns. When the awaited task is done the scheduler calls the step
//! function again, which skips everything before that `await` (statements
//! are guarded by the saved state) and goes on. The *start* function, which
//! is what callers call, only allocates the frame and the task.

use super::*;
use std::collections::BTreeMap;
use varde_rt::layout::{ARR_ELEMS, ARR_LEN, HEADER};
use varde_syntax::Stmt;

use ValType::{F64, I32, I64};

// Layout of a task: eight 8-byte slots after the header.
pub(super) const T_BODY: u32 = HEADER;
pub(super) const T_FRAME: u32 = HEADER + 8;
pub(super) const T_STATUS: u32 = HEADER + 16;
pub(super) const T_RESULT: u32 = HEADER + 24;
pub(super) const T_ERROR: u32 = HEADER + 32;
pub(super) const T_WAITERS: u32 = HEADER + 40;
pub(super) const T_FLAGS: u32 = HEADER + 48;
pub(super) const T_OP: u32 = HEADER + 56;
/// The tasks this one waits for (at most two: `første`), so it can leave
/// their lists of waiters when it is cancelled or done (D164).
pub(super) const T_WAIT_A: u32 = HEADER + 64;
pub(super) const T_WAIT_B: u32 = HEADER + 72;
const TASK_SIZE: i32 = 80;

/// Task flags.
const QUEUED: i32 = 1;
const STARTED: i32 = 2;
const PTR_RESULT: i32 = 4;
/// Set on tasks the host completes.
const HOST_OP: i32 = 8;
/// Set when nobody refers to the task any more: it stops at its next `await`.
pub(super) const CANCELLED: i32 = 16;
/// Set on a task the runtime keeps alive until it is done (an event handler,
/// a served message): it holds one reference of its own.
const DETACHED: i32 = 32;

/// What an async function body knows about itself.
#[derive(Debug, Clone)]
pub(super) struct AsyncCtx {
    /// The local holding this function's own task.
    pub task: u32,
    /// The local holding the saved state (0 = running, k = resuming at
    /// `await` number k); it lives in the frame like every local.
    pub state: u32,
    /// `await` expression (by span) to its number, 1-based.
    pub numbers: BTreeMap<(usize, usize), u32>,
    /// Locals holding references the start function took for the frame
    /// (a method's `self`, a closure's environment): released at the end.
    pub release_on_exit: Vec<u32>,
}

/// The runtime functions every async program shares, made on first use.
#[derive(Debug, Clone, Copy)]
pub(super) struct AsyncRt {
    pub task_new: FuncId,
    pub enqueue: FuncId,
    pub poll: FuncId,
    pub finish_ok: FuncId,
    pub finish_err: FuncId,
    pub run: FuncId,
    pub op_register: FuncId,
    pub complete_op: FuncId,
    pub unwait: FuncId,
    pub enqueue_root: FuncId,
}

impl<'a> Lowerer<'_, 'a> {
    /// The shared async runtime (D31), built the first time it is needed.
    pub(super) fn async_rt(&mut self) -> AsyncRt {
        if let Some(r) = self.arts {
            return r;
        }
        let int = |name: &str| crate::ir::Global {
            name: name.into(),
            ty: I32,
            mutable: true,
            init: Instr::I32Const(0),
        };
        let queue = self.m.add_global(int("task_queue"));
        let ops = self.m.add_global(int("host_ops"));
        let placeholder = |this: &mut Self, name: &str, p: &[ValType], r: &[ValType]| {
            this.m.add_func(Func {
                name: name.into(),
                params: p.to_vec(),
                results: r.to_vec(),
                locals: vec![],
                body: vec![],
                export: None,
            })
        };
        let task_drop = placeholder(self, "task_drop", &[I32], &[]);
        let task_new = placeholder(self, "task_new", &[I32, I32], &[I32]);
        let enqueue = placeholder(self, "enqueue", &[I32], &[]);
        let wake = placeholder(self, "wake", &[I32], &[]);
        let poll = placeholder(self, "poll", &[I32, I32], &[I32]);
        let finish_ok = placeholder(self, "finish_ok", &[I32, I64, I32], &[]);
        let finish_err = placeholder(self, "finish_err", &[I32, I32], &[]);
        let step = placeholder(self, "step", &[I32], &[]);
        let run = placeholder(self, "run", &[], &[]);
        let op_register = placeholder(self, "op_register", &[I32, I32], &[]);
        let complete_op = placeholder(self, "complete_op", &[I32, I32, I64], &[]);
        let unwait = placeholder(self, "unwait", &[I32], &[]);
        let enqueue_root = placeholder(self, "enqueue_root", &[I32], &[]);
        let r = AsyncRt {
            task_new,
            enqueue,
            poll,
            finish_ok,
            finish_err,
            run,
            op_register,
            complete_op,
            unwait,
            enqueue_root,
        };
        self.arts = Some(r);
        let rt = self.rt.clone();
        let drop_index = self.m.table_index(task_drop) as i32;
        // Arrays of tasks release their elements when freed.
        let ptr_drop = self.m.table_index(rt.arr_ptr_drop) as i32;

        // task_drop(t): a task that was started and is still waiting is
        // cancelled first: it runs on from its `await` as if that threw
        // `Avbrutt`, so its `defer` blocks run (D164).
        // The error being thrown (if the drop comes from the clean-up of one)
        // is kept across the step: the cancelled task ends by clearing it.
        let mut b = FuncBuilder::new(&[I32], &[]);
        let saved_err = b.local(I32);
        b.get(0);
        b.load(Mem::I32, T_FLAGS);
        b.i32(STARTED | CANCELLED);
        b.op(Op::I32And);
        b.i32(STARTED);
        b.op(Op::I32Eq);
        b.get(0);
        b.load(Mem::I32, T_STATUS);
        b.op(Op::I32Eqz);
        b.op(Op::I32And);
        b.get(0);
        b.load(Mem::I32, T_BODY);
        b.i32(0);
        b.op(Op::I32GeS);
        b.op(Op::I32And);
        let err = self.err;
        b.if_(|b| {
            b.global_get(err);
            b.set(saved_err);
            b.get(0);
            b.get(0);
            b.load(Mem::I32, T_FLAGS);
            b.i32(CANCELLED);
            b.op(Op::I32Or);
            b.store(Mem::I32, T_FLAGS);
            b.get(0);
            b.call(unwait);
            b.get(0);
            b.call(step);
            b.get(0);
            b.call(unwait);
            b.get(saved_err);
            b.global_set(err);
        });
        for off in [T_FRAME, T_ERROR, T_WAITERS] {
            b.get(0);
            b.load(Mem::I32, off);
            b.call(rt.release);
        }
        b.get(0);
        b.load(Mem::I32, T_FLAGS);
        b.i32(PTR_RESULT);
        b.op(Op::I32And);
        b.if_(|b| {
            b.get(0);
            b.load(Mem::I32, T_RESULT);
            b.call(rt.release);
        });
        *self.m.func_mut(task_drop) = b.finish("task_drop", None);

        // task_new(body, frame) -> task
        let mut b = FuncBuilder::new(&[I32, I32], &[I32]);
        let t = b.local(I32);
        b.i32(TASK_SIZE - HEADER as i32 + HEADER as i32);
        b.i32(drop_index);
        b.call(rt.alloc);
        b.set(t);
        b.get(t);
        b.get(0);
        b.store(Mem::I32, T_BODY);
        b.get(t);
        b.get(1);
        b.store(Mem::I32, T_FRAME);
        b.get(t);
        *self.m.func_mut(task_new) = b.finish("task_new", None);

        // enqueue(t): once, however often it is woken
        let mut b = FuncBuilder::new(&[I32], &[]);
        let (q, n) = (b.local(I32), b.local(I32));
        b.get(0);
        b.load(Mem::I32, T_FLAGS);
        b.i32(QUEUED);
        b.op(Op::I32And);
        b.if_(|b| b.emit(Instr::Return));
        b.get(0);
        b.get(0);
        b.load(Mem::I32, T_FLAGS);
        b.i32(QUEUED);
        b.op(Op::I32Or);
        b.store(Mem::I32, T_FLAGS);
        b.get(0);
        b.call(rt.retain);
        push_task(&mut b, &rt, queue, q, n, 0, ptr_drop);
        *self.m.func_mut(enqueue) = b.finish("enqueue", None);

        // wake(t): everything waiting for it can run again
        let mut b = FuncBuilder::new(&[I32], &[]);
        let (w, i) = (b.local(I32), b.local(I32));
        b.get(0);
        b.load(Mem::I32, T_WAITERS);
        b.tee(w);
        b.if_(|b| {
            b.while_(
                |b| {
                    b.get(i);
                    b.get(w);
                    b.load(Mem::I32, ARR_LEN);
                    b.op(Op::I32LtU);
                },
                |b, _, _| {
                    b.get(w);
                    b.get(i);
                    b.i32(8);
                    b.op(Op::I32Mul);
                    b.op(Op::I32Add);
                    b.load(Mem::I32, ARR_ELEMS);
                    b.call(enqueue);
                    b.get(i);
                    b.i32(1);
                    b.op(Op::I32Add);
                    b.set(i);
                },
            );
            b.get(w);
            b.call(rt.release);
            b.get(0);
            b.i32(0);
            b.store(Mem::I32, T_WAITERS);
        });
        *self.m.func_mut(wake) = b.finish("wake", None);

        // finish_ok(t, bits, is_ptr)
        let mut b = FuncBuilder::new(&[I32, I64, I32], &[]);
        b.get(0);
        b.get(1);
        b.store(Mem::I64, T_RESULT);
        b.get(2);
        b.if_(|b| {
            b.get(0);
            b.get(0);
            b.load(Mem::I32, T_FLAGS);
            b.i32(PTR_RESULT);
            b.op(Op::I32Or);
            b.store(Mem::I32, T_FLAGS);
        });
        b.get(0);
        b.i32(1);
        b.store(Mem::I32, T_STATUS);
        b.get(0);
        b.call(unwait);
        b.get(0);
        b.call(wake);
        detached_release(&mut b, rt.release);
        *self.m.func_mut(finish_ok) = b.finish("finish_ok", None);

        // finish_err(t, error)
        let mut b = FuncBuilder::new(&[I32, I32], &[]);
        b.get(0);
        b.get(1);
        b.store(Mem::I32, T_ERROR);
        b.get(0);
        b.i32(2);
        b.store(Mem::I32, T_STATUS);
        b.get(0);
        b.call(unwait);
        b.get(0);
        b.call(wake);
        detached_release(&mut b, rt.release);
        *self.m.func_mut(finish_err) = b.finish("finish_err", None);

        // step(t): run a task once (a host operation has nothing to run)
        let mut b = FuncBuilder::new(&[I32], &[]);
        let idx = b.local(I32);
        b.get(0);
        b.load(Mem::I32, T_STATUS);
        b.if_(|b| b.emit(Instr::Return));
        b.get(0);
        b.get(0);
        b.load(Mem::I32, T_FLAGS);
        b.i32(STARTED);
        b.op(Op::I32Or);
        b.store(Mem::I32, T_FLAGS);
        b.get(0);
        b.load(Mem::I32, T_BODY);
        b.tee(idx);
        b.i32(0);
        b.op(Op::I32GeS);
        b.if_(|b| {
            b.get(0);
            b.get(idx);
            b.emit(Instr::CallIndirect {
                params: vec![I32],
                results: vec![],
            });
        });
        *self.m.func_mut(step) = b.finish("step", None);

        // poll(t, me) -> done: start t if it never ran; if it is still
        // not done, `me` waits for it
        let mut b = FuncBuilder::new(&[I32, I32], &[I32]);
        let (w, n) = (b.local(I32), b.local(I32));
        b.get(0);
        b.load(Mem::I32, T_STATUS);
        b.if_(|b| {
            b.i32(1);
            b.emit(Instr::Return);
        });
        b.get(0);
        b.load(Mem::I32, T_FLAGS);
        b.i32(STARTED);
        b.op(Op::I32And);
        b.op(Op::I32Eqz);
        b.if_(|b| {
            b.get(0);
            b.call(step);
        });
        b.get(0);
        b.load(Mem::I32, T_STATUS);
        b.if_(|b| {
            b.i32(1);
            b.emit(Instr::Return);
        });
        // Already in its list? Then it stays there. The list does not own
        // its waiters: a waiter that goes away leaves it first (`unwait`).
        b.get(1);
        b.load(Mem::I32, T_WAIT_A);
        b.get(0);
        b.op(Op::I32Eq);
        b.get(1);
        b.load(Mem::I32, T_WAIT_B);
        b.get(0);
        b.op(Op::I32Eq);
        b.op(Op::I32Or);
        b.if_(|b| {
            b.i32(0);
            b.emit(Instr::Return);
        });
        b.get(1);
        b.load(Mem::I32, T_WAIT_A);
        b.op(Op::I32Eqz);
        b.if_else(
            BlockType::Empty,
            |b| {
                b.get(1);
                b.get(0);
                b.store(Mem::I32, T_WAIT_A);
            },
            |b| {
                b.get(1);
                b.get(0);
                b.store(Mem::I32, T_WAIT_B);
            },
        );
        // t.waiters += me
        b.get(0);
        b.load(Mem::I32, T_WAITERS);
        b.tee(w);
        b.op(Op::I32Eqz);
        b.if_(|b| {
            b.i32(2);
            b.i32(-1);
            b.call(rt.arr_alloc);
            b.set(w);
        });
        b.get(w);
        b.get(w);
        b.load(Mem::I32, ARR_LEN);
        b.i32(1);
        b.op(Op::I32Add);
        b.i32(0);
        b.call(rt.arr_reserve);
        b.set(w);
        b.get(w);
        b.load(Mem::I32, ARR_LEN);
        b.set(n);
        b.get(w);
        b.get(n);
        b.i32(8);
        b.op(Op::I32Mul);
        b.op(Op::I32Add);
        b.get(1);
        b.store(Mem::I32, ARR_ELEMS);
        b.get(w);
        b.get(n);
        b.i32(1);
        b.op(Op::I32Add);
        b.store(Mem::I32, ARR_LEN);
        b.get(0);
        b.get(w);
        b.store(Mem::I32, T_WAITERS);
        b.i32(0);
        *self.m.func_mut(poll) = b.finish("poll", None);

        // run(): until nothing is ready
        let mut b = FuncBuilder::new(&[], &[]);
        let (q, len, t) = (b.local(I32), b.local(I32), b.local(I32));
        b.block(BlockType::Empty, |b, done| {
            b.loop_(BlockType::Empty, |b, again| {
                b.global_get(queue);
                b.tee(q);
                b.op(Op::I32Eqz);
                b.br_if(done);
                b.get(q);
                b.load(Mem::I32, ARR_LEN);
                b.tee(len);
                b.op(Op::I32Eqz);
                b.br_if(done);
                // t = q[0]; the others move up
                b.get(q);
                b.load(Mem::I32, ARR_ELEMS);
                b.set(t);
                b.get(q);
                b.i32(ARR_ELEMS as i32);
                b.op(Op::I32Add);
                b.get(q);
                b.i32(ARR_ELEMS as i32 + 8);
                b.op(Op::I32Add);
                b.get(len);
                b.i32(1);
                b.op(Op::I32Sub);
                b.i32(8);
                b.op(Op::I32Mul);
                b.emit(Instr::MemoryCopy);
                b.get(q);
                b.get(len);
                b.i32(1);
                b.op(Op::I32Sub);
                b.store(Mem::I32, ARR_LEN);
                b.get(t);
                b.get(t);
                b.load(Mem::I32, T_FLAGS);
                b.i32(!QUEUED);
                b.op(Op::I32And);
                b.store(Mem::I32, T_FLAGS);
                b.get(t);
                b.call(step);
                b.get(t);
                b.call(rt.release);
                b.br(again);
            });
        });
        *self.m.func_mut(run) = b.finish("run", None);

        // op_register(t, op): the host will `resume` this operation
        let mut b = FuncBuilder::new(&[I32, I32], &[]);
        let (q, n) = (b.local(I32), b.local(I32));
        b.get(0);
        b.get(1);
        b.store(Mem::I32, T_OP);
        b.get(0);
        b.get(0);
        b.load(Mem::I32, T_FLAGS);
        b.i32(HOST_OP);
        b.op(Op::I32Or);
        b.store(Mem::I32, T_FLAGS);
        b.get(0);
        b.call(rt.retain);
        push_task(&mut b, &rt, ops, q, n, 0, ptr_drop);
        *self.m.func_mut(op_register) = b.finish("op_register", None);

        // complete_op(op, status, value): the host's answer
        let host_error = self.host_error_fn();
        let mut b = FuncBuilder::new(&[I32, I32, I64], &[]);
        let (q, len, i, t) = (b.local(I32), b.local(I32), b.local(I32), b.local(I32));
        b.global_get(ops);
        b.tee(q);
        b.op(Op::I32Eqz);
        b.if_(|b| b.emit(Instr::Return));
        b.get(q);
        b.load(Mem::I32, ARR_LEN);
        b.set(len);
        b.block(BlockType::Empty, |b, found| {
            b.while_(
                |b| {
                    b.get(i);
                    b.get(len);
                    b.op(Op::I32LtU);
                },
                |b, _, _| {
                    b.get(q);
                    b.get(i);
                    b.i32(8);
                    b.op(Op::I32Mul);
                    b.op(Op::I32Add);
                    b.load(Mem::I32, ARR_ELEMS);
                    b.tee(t);
                    b.load(Mem::I32, T_OP);
                    b.get(0);
                    b.op(Op::I32Eq);
                    b.br_if(found);
                    b.get(i);
                    b.i32(1);
                    b.op(Op::I32Add);
                    b.set(i);
                },
            );
            // Unknown operation: nothing waits for it.
            b.emit(Instr::Return);
        });
        // Take it out of the table (its reference becomes ours).
        b.get(q);
        b.get(i);
        b.i32(8);
        b.op(Op::I32Mul);
        b.op(Op::I32Add);
        b.i32(ARR_ELEMS as i32);
        b.op(Op::I32Add);
        b.get(q);
        b.get(i);
        b.i32(8);
        b.op(Op::I32Mul);
        b.op(Op::I32Add);
        b.i32(ARR_ELEMS as i32 + 8);
        b.op(Op::I32Add);
        b.get(len);
        b.get(i);
        b.op(Op::I32Sub);
        b.i32(1);
        b.op(Op::I32Sub);
        b.i32(8);
        b.op(Op::I32Mul);
        b.emit(Instr::MemoryCopy);
        b.get(q);
        b.get(len);
        b.i32(1);
        b.op(Op::I32Sub);
        b.store(Mem::I32, ARR_LEN);
        b.get(1);
        b.if_else(
            BlockType::Empty,
            |b| {
                b.get(t);
                b.get(1);
                b.call(host_error);
                b.call(finish_err);
            },
            |b| {
                b.get(t);
                b.get(2);
                b.i32(0);
                b.call(finish_ok);
            },
        );
        b.get(t);
        b.call(rt.release);
        *self.m.func_mut(complete_op) = b.finish("complete_op", None);

        // unwait(me): `me` leaves the lists of the tasks it waits for
        let mut b = FuncBuilder::new(&[I32], &[]);
        let (w, arr, len, i) = (b.local(I32), b.local(I32), b.local(I32), b.local(I32));
        for off in [T_WAIT_A, T_WAIT_B] {
            b.get(0);
            b.load(Mem::I32, off);
            b.tee(w);
            b.if_(|b| {
                b.get(0);
                b.i32(0);
                b.store(Mem::I32, off);
                b.get(w);
                b.load(Mem::I32, T_WAITERS);
                b.tee(arr);
                b.if_(|b| {
                    b.i32(0);
                    b.set(i);
                    b.get(arr);
                    b.load(Mem::I32, ARR_LEN);
                    b.set(len);
                    b.while_(
                        |b| {
                            b.get(i);
                            b.get(len);
                            b.op(Op::I32LtU);
                        },
                        |b, _, _| {
                            b.get(arr);
                            b.get(i);
                            b.i32(8);
                            b.op(Op::I32Mul);
                            b.op(Op::I32Add);
                            b.load(Mem::I32, ARR_ELEMS);
                            b.get(0);
                            b.op(Op::I32Eq);
                            b.if_else(
                                BlockType::Empty,
                                |b| {
                                    // The ones after it move down by one.
                                    b.get(arr);
                                    b.get(i);
                                    b.i32(8);
                                    b.op(Op::I32Mul);
                                    b.op(Op::I32Add);
                                    b.i32(ARR_ELEMS as i32);
                                    b.op(Op::I32Add);
                                    b.get(arr);
                                    b.get(i);
                                    b.i32(8);
                                    b.op(Op::I32Mul);
                                    b.op(Op::I32Add);
                                    b.i32(ARR_ELEMS as i32 + 8);
                                    b.op(Op::I32Add);
                                    b.get(len);
                                    b.get(i);
                                    b.op(Op::I32Sub);
                                    b.i32(1);
                                    b.op(Op::I32Sub);
                                    b.i32(8);
                                    b.op(Op::I32Mul);
                                    b.emit(Instr::MemoryCopy);
                                    b.get(len);
                                    b.i32(1);
                                    b.op(Op::I32Sub);
                                    b.set(len);
                                    b.get(arr);
                                    b.get(len);
                                    b.store(Mem::I32, ARR_LEN);
                                },
                                |b| {
                                    b.get(i);
                                    b.i32(1);
                                    b.op(Op::I32Add);
                                    b.set(i);
                                },
                            );
                        },
                    );
                });
            });
        }
        *self.m.func_mut(unwait) = b.finish("unwait", None);

        // enqueue_root(t): the runtime keeps `t` alive until it is done
        let mut b = FuncBuilder::new(&[I32], &[]);
        b.get(0);
        b.get(0);
        b.load(Mem::I32, T_FLAGS);
        b.i32(DETACHED);
        b.op(Op::I32Or);
        b.store(Mem::I32, T_FLAGS);
        b.get(0);
        b.call(rt.retain);
        b.get(0);
        b.call(enqueue);
        *self.m.func_mut(enqueue_root) = b.finish("enqueue_root", None);
        r
    }

    /// `host_error(status) -> error box`: the error a failed host
    /// operation throws (`VertsFeil`, one case per status code).
    pub(super) fn host_error_fn(&mut self) -> FuncId {
        let id = self.m.add_func(Func {
            name: "host_error".into(),
            params: vec![I32],
            results: vec![I32],
            locals: vec![],
            body: vec![],
            export: None,
        });
        let ty = self.verts_feil_ty();
        let tjeneste = {
            let d = *self
                .env
                .globals
                .get("TjenesteFeil")
                .expect("in the prelude");
            self.env.types.intern(Ty::Named(d, vec![]))
        };
        let mut f = Self::scratch(&[I32], &[I32]);
        // Status 7 is a crashed service: what the spec promises its callers.
        f.b.get(0);
        f.b.i32(7);
        f.b.op(Op::I32Eq);
        f.b.open();
        f.b.i32(0);
        self.box_proto(&mut f, tjeneste);
        let then = f.b.close();
        f.b.open();
        // Status 1, 2, ... are the cases 0, 1, ... of `VertsFeil`.
        f.b.get(0);
        f.b.i32(1);
        f.b.op(Op::I32Sub);
        self.box_proto(&mut f, ty);
        let els = f.b.close();
        f.b.emit(Instr::If(BlockType::Value(I32), then, els));
        *self.m.func_mut(id) = f.b.finish("host_error", None);
        id
    }

    fn verts_feil_ty(&mut self) -> TyId {
        let d = self
            .env
            .globals
            .get("VertsFeil")
            .copied()
            .expect("VertsFeil is declared in std/tindr.varde");
        self.env.types.intern(Ty::Named(d, vec![]))
    }

    /// The error a cancelled task throws at its `await`: `Avbrutt`.
    pub(super) fn cancelled_error(&mut self, f: &mut Fx<'a>) {
        let d = *self.env.globals.get("Avbrutt").expect("in the prelude");
        let ty = self.env.types.intern(Ty::Named(d, vec![]));
        f.b.i32(0);
        self.box_proto(f, ty);
    }

    /// At an `await` being resumed: when the task was cancelled, the awaited
    /// tasks in `held` are released and the `await` throws `Avbrutt`.
    fn cancel_check(&mut self, f: &mut Fx<'a>, ctx: &AsyncCtx, held: &[u32]) {
        f.b.get(ctx.task);
        f.b.load(Mem::I32, T_FLAGS);
        f.b.i32(CANCELLED);
        f.b.op(Op::I32And);
        f.b.open();
        f.b.i32(0);
        f.b.set(ctx.state);
        for l in held {
            f.b.get(*l);
            f.b.call(self.rt.release);
        }
        self.cancelled_error(f);
        f.b.global_set(self.err);
        self.propagate(f);
        let then = f.b.close();
        f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
    }

    /// The type of a task for `T` (`Task<T>`).
    pub(super) fn task_ty(&mut self, value: TyId) -> TyId {
        let d = *self.env.known.get("Task").expect("Task is in the prelude");
        self.env.types.intern(Ty::Named(d, vec![value]))
    }

    // ----- async functions -----

    /// Fills `id` (the start function) and makes the step function for an
    /// `async fn`.
    pub(super) fn async_function(
        &mut self,
        id: FuncId,
        decl: DeclId,
        subst: HashMap<DeclId, TyId>,
    ) {
        let info = self.env.fn_info(decl).cloned().expect("function");
        let ret = self.concrete(info.ret, &subst);
        let _ = self.async_rt();
        let start_params = self.m.func(id).params.clone();
        let mut f = Fx {
            b: FuncBuilder::new(&[I32], &[]),
            subst,
            scopes: vec![Scope::default()],
            loops: Vec::new(),
            ret,
            file: info.file,
            self_var: None,
            cells: HashSet::new(),
            borrowed: HashSet::new(),
            captured: HashSet::new(),
            trailing: None,
            handlers: Vec::new(),
            receiver: None,
            temps: Vec::new(),
            try_depth: 0,
            view: None,
            async_ctx: None,
            mut_self: false,
            owner: info.owner,
        };
        let Some(body) = info.body else {
            self.not_yet(&f, info.span);
            return;
        };
        if info.mutating {
            self.not_yet(&f, info.span);
            return;
        }
        f.captured = captured_names(body);
        // The parameters are locals like any other (and so live in the frame).
        let st = match self.overrides.get(&id) {
            Some(t) => Some(*t),
            None => self.self_ty(&info, &f.subst),
        };
        if let Some(t) = st {
            let repr = self.repr(t);
            if let Some(vt) = repr.val() {
                f.self_var = Some(Var {
                    local: f.b.local(vt),
                    ty: t,
                    repr,
                });
            }
        }
        for p in &info.params {
            let t = self.concrete(p.ty, &f.subst);
            let repr = self.repr(t);
            if let Some(vt) = repr.val() {
                let local = f.b.local(vt);
                f.bind(&p.name, Var { local, ty: t, repr });
            }
        }
        let state = f.b.local(I32);
        f.async_ctx = Some(AsyncCtx {
            task: 0,
            state,
            numbers: number_awaits(body),
            release_on_exit: f
                .self_var
                .filter(|s| s.repr == Repr::Ptr)
                .map(|s| s.local)
                .into_iter()
                .collect(),
        });
        let value = self.block_value(&mut f, body, Some(ret));
        if value != Types::NEVER {
            let repr = self.repr(ret);
            self.return_from(&mut f, repr);
        }
        let step = to_frame(f.b.finish("step", None));
        let slots = step.1;
        let step_id = self.m.add_func(step.0);
        let body_index = self.m.table_index(step_id) as i32;

        // `self` is borrowed from the caller: the frame keeps its own reference.
        let retain: Vec<usize> = if st.is_some_and(|t| self.repr(t) == Repr::Ptr) {
            vec![0]
        } else {
            vec![]
        };
        let name = format!("{}#{}", info.name, id.0);
        *self.m.func_mut(id) = self.async_start(&name, &start_params, slots, body_index, &retain);
    }

    /// The function callers call for an async function: makes the frame
    /// (the arguments in its first slots) and the task, and returns the task.
    /// The parameters listed in `retain` are borrowed from the caller, so
    /// the frame takes its own reference to them.
    pub(super) fn async_start(
        &mut self,
        name: &str,
        params: &[ValType],
        slots: u32,
        body_index: i32,
        retain: &[usize],
    ) -> Func {
        let rt = self.async_rt();
        let mut b = FuncBuilder::new(params, &[I32]);
        let (frame, task) = (b.local(I32), b.local(I32));
        b.i32(8 * slots as i32);
        b.i32(-1);
        b.call(self.rt.alloc);
        b.set(frame);
        for (j, vt) in params.iter().enumerate() {
            b.get(frame);
            b.get(j as u32);
            b.store(
                match vt {
                    I64 => Mem::I64,
                    F64 => Mem::F64,
                    _ => Mem::I32,
                },
                HEADER + 8 * j as u32,
            );
        }
        for j in retain {
            b.get(*j as u32);
            b.call(self.rt.retain);
        }
        b.i32(body_index);
        b.get(frame);
        b.call(rt.task_new);
        b.set(task);
        b.get(task);
        b.finish(name, None)
    }

    /// Leaves an async function: releases its `self`, stores the result (or
    /// the error) in the task, wakes whoever waits for it.
    pub(super) fn async_exit(
        &mut self,
        f: &mut Fx<'a>,
        repr: Repr,
        failed: bool,
        value: Option<u32>,
    ) {
        let ctx = f.async_ctx.clone().expect("async function");
        let rt = self.async_rt();
        for l in &ctx.release_on_exit {
            f.b.get(*l);
            f.b.call(self.rt.release);
        }
        f.b.get(ctx.task);
        if failed {
            f.b.global_get(self.err);
            f.b.call(rt.finish_err);
            f.b.i32(0);
            f.b.global_set(self.err);
        } else {
            match (repr, value) {
                (Repr::Void, _) | (_, None) => f.b.i64(0),
                (Repr::I64, Some(v)) => f.b.get(v),
                (Repr::F64, Some(v)) => {
                    f.b.get(v);
                    f.b.op(Op::I64ReinterpretF64);
                }
                (_, Some(v)) => {
                    f.b.get(v);
                    f.b.op(Op::I64ExtendI32U);
                }
            }
            f.b.i32(i32::from(repr == Repr::Ptr));
            f.b.call(rt.finish_ok);
        }
        f.b.emit(Instr::Return);
    }

    /// In an async function, starts code that runs only when the function is
    /// running normally (not resuming): pushes `state == 0` and opens a
    /// block. `awaits` says whether the construct has an `await` inside;
    /// without one there is nothing to resume into and no guard is made.
    pub(super) fn rewind_guard_start(&mut self, f: &mut Fx<'a>, awaits: bool) -> bool {
        let Some(ctx) = f.async_ctx.clone().filter(|_| awaits) else {
            return false;
        };
        f.b.get(ctx.state);
        f.b.op(Op::I32Eqz);
        f.b.open();
        true
    }

    pub(super) fn rewind_guard_end(&mut self, f: &mut Fx<'a>, started: bool) {
        if started {
            let body = f.b.close();
            f.b.emit(Instr::If(BlockType::Empty, body, vec![]));
        }
    }

    /// The range of `await` numbers inside a block of this function.
    pub(super) fn awaits_in_block(&self, f: &Fx<'a>, b: &Block) -> Option<(u32, u32)> {
        f.async_ctx
            .as_ref()
            .and_then(|c| await_range_block(&c.numbers, b))
    }

    pub(super) fn awaits_in_expr(&self, f: &Fx<'a>, e: &Expr) -> Option<(u32, u32)> {
        f.async_ctx
            .as_ref()
            .and_then(|c| await_range_expr(&c.numbers, e))
    }

    /// Pushes whether the saved state is inside `range`.
    pub(super) fn state_in(&mut self, f: &mut Fx<'a>, range: Option<(u32, u32)>) {
        let state = f.async_ctx.as_ref().map_or(0, |c| c.state);
        match range {
            Some((lo, hi)) => {
                f.b.get(state);
                f.b.i32(lo as i32);
                f.b.op(Op::I32GeU);
                f.b.get(state);
                f.b.i32(hi as i32);
                f.b.op(Op::I32LeU);
                f.b.op(Op::I32And);
            }
            None => f.b.i32(0),
        }
    }

    /// The conditions of an `if`: tested when running; when resuming,
    /// the branch with the `await` in it is taken without testing.
    pub(super) fn cond_tests_rewind(
        &mut self,
        f: &mut Fx<'a>,
        conds: &'a [Cond],
        fail: Label,
        then: &'a Block,
        els: Option<&'a Expr>,
    ) {
        let (rt, re) = (
            self.awaits_in_block(f, then),
            els.and_then(|e| self.awaits_in_expr(f, e)),
        );
        let Some(ctx) = f.async_ctx.clone().filter(|_| rt.is_some() || re.is_some()) else {
            return self.cond_tests(f, conds, fail);
        };
        f.b.get(ctx.state);
        f.b.op(Op::I32Eqz);
        f.b.open();
        self.cond_tests(f, conds, fail);
        let running = f.b.close();
        f.b.open();
        // Resuming: into the `then` branch if the await is there.
        self.state_in(f, rt);
        f.b.op(Op::I32Eqz);
        f.b.br_if(fail);
        let resuming = f.b.close();
        f.b.emit(Instr::If(BlockType::Empty, running, resuming));
    }

    /// `await e` in an async function.
    pub(super) fn await_expr(
        &mut self,
        f: &mut Fx<'a>,
        whole: Span,
        inner: &'a Expr,
        ty: TyId,
    ) -> TyId {
        let Some(ctx) = f.async_ctx.clone() else {
            // Not in an async function (the checker keeps this out).
            return self.expr(f, inner);
        };
        let Some(&k) = ctx.numbers.get(&(whole.start, whole.end)) else {
            self.not_yet(f, whole);
            self.zero(f, ty);
            return ty;
        };
        if let Some((a, b)) = self.first_call(f, inner) {
            return self.await_first(f, whole, a, b, ty);
        }
        let rt = self.async_rt();
        let tl = f.b.local(I32);
        // First time here: evaluate what is awaited. Resuming: it is in the frame.
        f.b.get(ctx.state);
        f.b.op(Op::I32Eqz);
        f.b.open();
        self.expr(f, inner);
        f.b.set(tl);
        let then = f.b.close();
        f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
        // Cancelled while waiting: this `await` throws `Avbrutt`.
        self.cancel_check(f, &ctx, &[tl]);
        // Not done: wait for it. This function returns; the scheduler calls
        // it again when the task is done.
        f.b.get(tl);
        f.b.get(ctx.task);
        f.b.call(rt.poll);
        f.b.op(Op::I32Eqz);
        f.b.open();
        f.b.i32(k as i32);
        f.b.set(ctx.state);
        f.b.emit(Instr::Return);
        let then = f.b.close();
        f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
        f.b.i32(0);
        f.b.set(ctx.state);
        f.b.get(ctx.task);
        f.b.call(rt.unwait);
        // Done: an error is thrown, a value taken.
        f.b.get(tl);
        f.b.load(Mem::I32, T_STATUS);
        f.b.i32(2);
        f.b.op(Op::I32Eq);
        f.b.open();
        let e = f.b.local(I32);
        f.b.get(tl);
        f.b.load(Mem::I32, T_ERROR);
        f.b.tee(e);
        f.b.call(self.rt.retain);
        f.b.get(e);
        f.b.global_set(self.err);
        f.b.get(tl);
        f.b.call(self.rt.release);
        self.propagate(f);
        let then = f.b.close();
        f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
        let repr = self.repr(ty);
        // A host operation gives a number: a handle for `åpne`, the byte
        // count for a read (the bytes are in the task's buffer).
        let is_handle = matches!(self.env.types.get(ty), Ty::Named(d, _)
            if self.env.ty_info(*d).is_some_and(|i| i.kind == Kind::Handle));
        let is_text = self.prim(ty) == Some(Prim::String);
        // A host read of [UInt8] leaves raw bytes in the task's frame.
        let is_bytes =
            matches!(self.env.types.get(ty), Ty::Array(e) if self.prim(*e) == Some(Prim::UInt8));
        let mut host_branch: Vec<Instr> = Vec::new();
        if repr != Repr::Void {
            if is_handle || is_text || is_bytes {
                f.b.get(tl);
                f.b.load(Mem::I32, T_FLAGS);
                f.b.i32(HOST_OP);
                f.b.op(Op::I32And);
                f.b.open();
                if is_handle {
                    f.b.get(tl);
                    f.b.load(Mem::I64, T_RESULT);
                    f.b.op(Op::I32WrapI64);
                    self.new_handle(f, ty);
                } else if is_text {
                    // The bytes read are in the buffer; its length is now known.
                    let buf = f.b.local(I32);
                    f.b.get(tl);
                    f.b.load(Mem::I32, T_FRAME);
                    f.b.tee(buf);
                    f.b.call(self.rt.retain);
                    f.b.get(buf);
                    f.b.get(tl);
                    f.b.load(Mem::I32, T_RESULT);
                    f.b.store(Mem::I32, varde_rt::layout::STR_LEN);
                    f.b.get(buf);
                } else {
                    // Raw bytes: copy them into an array while the task still
                    // owns the frame. The task frees the frame afterwards.
                    let buf = f.b.local(I32);
                    f.b.get(tl);
                    f.b.load(Mem::I32, T_FRAME);
                    f.b.set(buf);
                    let n = f.b.local(I32);
                    f.b.get(tl);
                    f.b.load(Mem::I64, T_RESULT);
                    f.b.op(Op::I32WrapI64);
                    f.b.set(n);
                    f.b.get(buf);
                    f.b.get(n);
                    f.b.call(self.rt.bytes_unpack);
                }
                host_branch = f.b.close();
                f.b.open();
            }
            f.b.get(tl);
            f.b.load(Mem::I64, T_RESULT);
            match repr {
                Repr::I64 => {}
                Repr::F64 => f.b.op(Op::F64ReinterpretI64),
                _ => f.b.op(Op::I32WrapI64),
            }
            if repr == Repr::Ptr {
                let p = f.b.local(I32);
                f.b.tee(p);
                f.b.get(p);
                f.b.call(self.rt.retain);
            }
            if is_handle || is_text || is_bytes {
                let els = f.b.close();
                f.b.emit(Instr::If(BlockType::Value(I32), host_branch, els));
            }
        }
        f.b.get(tl);
        f.b.call(self.rt.release);
        ty
    }
}

/// Ends `finish_ok` and `finish_err`: a detached task gives up the
/// reference the runtime kept for it (the last thing done with the task).
fn detached_release(b: &mut FuncBuilder, release: FuncId) {
    b.get(0);
    b.load(Mem::I32, T_FLAGS);
    b.i32(DETACHED);
    b.op(Op::I32And);
    b.if_(|b| {
        b.get(0);
        b.get(0);
        b.load(Mem::I32, T_FLAGS);
        b.i32(!DETACHED);
        b.op(Op::I32And);
        b.store(Mem::I32, T_FLAGS);
        b.get(0);
        b.call(release);
    });
}

/// Appends the owned task in local `v` to the array in global `g`.
fn push_task(
    b: &mut FuncBuilder,
    rt: &Rt,
    g: crate::ir::GlobalId,
    a: u32,
    n: u32,
    v: u32,
    drop: i32,
) {
    b.global_get(g);
    b.tee(a);
    b.op(Op::I32Eqz);
    b.if_(|b| {
        b.i32(4);
        b.i32(drop);
        b.call(rt.arr_alloc);
        b.set(a);
    });
    // room for one more (the block may move)
    b.get(a);
    b.get(a);
    b.load(Mem::I32, ARR_LEN);
    b.i32(1);
    b.op(Op::I32Add);
    b.i32(1);
    b.call(rt.arr_reserve);
    b.set(a);
    b.get(a);
    b.load(Mem::I32, ARR_LEN);
    b.set(n);
    b.get(a);
    b.get(n);
    b.i32(8);
    b.op(Op::I32Mul);
    b.op(Op::I32Add);
    b.get(v);
    b.store(Mem::I32, ARR_ELEMS);
    b.get(a);
    b.get(n);
    b.i32(1);
    b.op(Op::I32Add);
    b.store(Mem::I32, ARR_LEN);
    b.get(a);
    b.global_set(g);
}

// ----- numbering the awaits -----

/// Numbers the `await` expressions of a function body in source order
/// (closures are other functions and have their own).
pub(super) fn number_awaits(body: &Block) -> BTreeMap<(usize, usize), u32> {
    let mut out = BTreeMap::new();
    let mut n = 0;
    visit_block(body, &mut |e| {
        if matches!(e.kind, ExprKind::Unary(UnOp::Await, _)) {
            n += 1;
            out.insert((e.span.start, e.span.end), n);
        }
    });
    out
}

/// The first and last `await` number inside a statement, if any.
pub(super) fn await_range(numbers: &BTreeMap<(usize, usize), u32>, s: &Stmt) -> Option<(u32, u32)> {
    let mut range: Option<(u32, u32)> = None;
    visit_stmt(s, &mut |e| {
        if matches!(e.kind, ExprKind::Unary(UnOp::Await, _))
            && let Some(&k) = numbers.get(&(e.span.start, e.span.end))
        {
            range = Some(range.map_or((k, k), |(lo, hi)| (lo.min(k), hi.max(k))));
        }
    });
    range
}

/// The first and last `await` number inside a block, if any.
pub(super) fn await_range_block(
    numbers: &BTreeMap<(usize, usize), u32>,
    b: &Block,
) -> Option<(u32, u32)> {
    let mut range: Option<(u32, u32)> = None;
    visit_block(b, &mut |e| note_await(numbers, e, &mut range));
    range
}

/// The first and last `await` number inside an expression, if any.
pub(super) fn await_range_expr(
    numbers: &BTreeMap<(usize, usize), u32>,
    e: &Expr,
) -> Option<(u32, u32)> {
    let mut range: Option<(u32, u32)> = None;
    visit_expr(e, &mut |x| note_await(numbers, x, &mut range));
    range
}

fn note_await(numbers: &BTreeMap<(usize, usize), u32>, e: &Expr, range: &mut Option<(u32, u32)>) {
    if matches!(e.kind, ExprKind::Unary(UnOp::Await, _))
        && let Some(&k) = numbers.get(&(e.span.start, e.span.end))
    {
        *range = Some(range.map_or((k, k), |(lo, hi)| (lo.min(k), hi.max(k))));
    }
}

/// Calls `f` on every expression in the block, outer before inner, but
/// not inside closures.
pub(super) fn visit_block(b: &Block, f: &mut dyn FnMut(&Expr)) {
    for s in &b.stmts {
        visit_stmt(s, f);
    }
}

pub(super) fn visit_stmt(s: &Stmt, f: &mut dyn FnMut(&Expr)) {
    match s {
        Stmt::Let { pattern, init, .. } => {
            visit_pattern(pattern, f);
            if let Some(e) = init {
                visit_expr(e, f);
            }
        }
        Stmt::Return(e, _) => {
            if let Some(e) = e {
                visit_expr(e, f);
            }
        }
        Stmt::Break(_) | Stmt::Continue(_) => {}
        Stmt::Throw(e) | Stmt::Expr(e) => visit_expr(e, f),
        Stmt::While { conds, body } | Stmt::Guard { conds, body } => {
            visit_conds(conds, f);
            visit_block(body, f);
        }
        Stmt::For { pattern, seq, body } => {
            visit_pattern(pattern, f);
            visit_expr(seq, f);
            visit_block(body, f);
        }
        Stmt::Defer(b) => visit_block(b, f),
        Stmt::Assign { target, value, .. } => {
            visit_expr(target, f);
            visit_expr(value, f);
        }
    }
}

fn visit_conds(conds: &[Cond], f: &mut dyn FnMut(&Expr)) {
    for c in conds {
        match c {
            Cond::Expr(e) => visit_expr(e, f),
            Cond::Let(p, e) => {
                visit_pattern(p, f);
                visit_expr(e, f);
            }
        }
    }
}

fn visit_pattern(p: &Pattern, f: &mut dyn FnMut(&Expr)) {
    match &p.kind {
        PatternKind::Literal(e) => visit_expr(e, f),
        PatternKind::Range { low, high, .. } => {
            visit_expr(low, f);
            visit_expr(high, f);
        }
        PatternKind::Tuple(ps) => ps.iter().for_each(|q| visit_pattern(q, f)),
        PatternKind::Case { args, .. } => args.iter().for_each(|a| visit_pattern(&a.pattern, f)),
        _ => {}
    }
}

pub(super) fn visit_expr(e: &Expr, f: &mut dyn FnMut(&Expr)) {
    f(e);
    match &e.kind {
        ExprKind::Str(parts) => {
            for part in parts {
                if let StrPart::Expr(x) = part {
                    visit_expr(x, f);
                }
            }
        }
        ExprKind::Paren(x)
        | ExprKind::Unary(_, x)
        | ExprKind::Force(x)
        | ExprKind::Is(x, _)
        | ExprKind::Member(x, _)
        | ExprKind::OptMember(x, _) => visit_expr(x, f),
        ExprKind::Cast { expr, .. } => visit_expr(expr, f),
        ExprKind::Tuple(xs) | ExprKind::Array(xs) => xs.iter().for_each(|x| visit_expr(x, f)),
        ExprKind::Dict(pairs) => {
            for (k, v) in pairs {
                visit_expr(k, f);
                visit_expr(v, f);
            }
        }
        ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => {
            visit_expr(a, f);
            visit_expr(b, f);
        }
        ExprKind::Call { callee, args, .. } => {
            visit_expr(callee, f);
            for a in args {
                visit_expr(&a.value, f);
            }
            // A trailing closure is its own function.
        }
        ExprKind::If { conds, then, els } => {
            visit_conds(conds, f);
            visit_block(then, f);
            if let Some(x) = els {
                visit_expr(x, f);
            }
        }
        ExprKind::Block(b) => visit_block(b, f),
        ExprKind::Match { subject, arms } => {
            visit_expr(subject, f);
            for arm in arms {
                arm.patterns.iter().for_each(|p| visit_pattern(p, f));
                if let Some(g) = &arm.guard {
                    visit_expr(g, f);
                }
                visit_expr(&arm.body, f);
            }
        }
        ExprKind::Do { body, catches } => {
            visit_block(body, f);
            for (p, b) in catches {
                if let Some(p) = p {
                    visit_pattern(p, f);
                }
                visit_block(b, f);
            }
        }
        _ => {}
    }
}

// ----- keeping locals in the frame -----

/// Moves every local of a step function (except the task, local 0) into
/// the frame: reads and writes become loads and stores. Returns the new
/// function and the number of frame slots.
pub(super) fn to_frame(mut func: Func) -> (Func, u32) {
    let n = func.locals.len() as u32;
    let first_new = 1 + n;
    let (frame, t32, t64, tf) = (first_new, first_new + 1, first_new + 2, first_new + 3);
    let types = std::mem::take(&mut func.locals);
    let mem_of = |t: ValType| match t {
        I64 => Mem::I64,
        F64 => Mem::F64,
        _ => Mem::I32,
    };
    fn rewrite(
        body: Vec<Instr>,
        types: &[ValType],
        regs: (u32, u32, u32, u32),
        mem_of: &dyn Fn(ValType) -> Mem,
    ) -> Vec<Instr> {
        let (frame, t32, t64, tf) = regs;
        let mut out = Vec::with_capacity(body.len());
        for i in body {
            match i {
                Instr::LocalGet(l) if l >= 1 => {
                    let ty = types[(l - 1) as usize];
                    out.push(Instr::LocalGet(frame));
                    out.push(Instr::Load(mem_of(ty), HEADER + 8 * (l - 1)));
                }
                Instr::LocalSet(l) | Instr::LocalTee(l) if l >= 1 => {
                    let tee = matches!(i, Instr::LocalTee(_));
                    let ty = types[(l - 1) as usize];
                    let tmp = match ty {
                        I64 => t64,
                        F64 => tf,
                        _ => t32,
                    };
                    out.push(Instr::LocalSet(tmp));
                    out.push(Instr::LocalGet(frame));
                    out.push(Instr::LocalGet(tmp));
                    out.push(Instr::Store(mem_of(ty), HEADER + 8 * (l - 1)));
                    if tee {
                        out.push(Instr::LocalGet(tmp));
                    }
                }
                Instr::Block(bt, b) => out.push(Instr::Block(bt, rewrite(b, types, regs, mem_of))),
                Instr::Loop(bt, b) => out.push(Instr::Loop(bt, rewrite(b, types, regs, mem_of))),
                Instr::If(bt, t, e) => out.push(Instr::If(
                    bt,
                    rewrite(t, types, regs, mem_of),
                    rewrite(e, types, regs, mem_of),
                )),
                other => out.push(other),
            }
        }
        out
    }
    let mut body = rewrite(
        std::mem::take(&mut func.body),
        &types,
        (frame, t32, t64, tf),
        &mem_of,
    );
    // frame = task.frame
    let mut prologue = vec![
        Instr::LocalGet(0),
        Instr::Load(Mem::I32, T_FRAME),
        Instr::LocalSet(frame),
    ];
    prologue.append(&mut body);
    func.body = prologue;
    // The only wasm locals left: the frame pointer and three scratch ones.
    func.locals = vec![I32, I32, I64, F64];
    // Local indices: task is 0; the old locals 1..=n are gone, so the
    // new ones must start at 1.
    fn renumber(body: &mut [Instr], from: u32, to: u32) {
        for i in body {
            match i {
                Instr::LocalGet(l) | Instr::LocalSet(l) | Instr::LocalTee(l) if *l >= from => {
                    *l = *l - from + to;
                }
                Instr::Block(_, b) | Instr::Loop(_, b) => renumber(b, from, to),
                Instr::If(_, t, e) => {
                    renumber(t, from, to);
                    renumber(e, from, to);
                }
                _ => {}
            }
        }
    }
    renumber(&mut func.body, first_new, 1);
    (func, n)
}

// ----- which awaits are supported where -----

fn has_await(e: &Expr) -> bool {
    let mut found = false;
    visit_expr(e, &mut |x| {
        if matches!(x.kind, ExprKind::Unary(UnOp::Await, _)) {
            found = true;
        }
    });
    found
}

/// Whether `e` can be resumed in the middle of: the `await` is evaluated
/// first (everything to its left is only text or the wrappers around it),
/// so running the statement again from the top on resume repeats nothing
/// that has an effect (D31).
pub(super) fn await_form_ok(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Unary(UnOp::Await, inner) => !has_await(inner),
        ExprKind::Paren(x)
        | ExprKind::Unary(_, x)
        | ExprKind::Force(x)
        | ExprKind::Member(x, _)
        | ExprKind::OptMember(x, _)
        | ExprKind::Is(x, _) => await_form_ok(x),
        ExprKind::Cast { expr, .. } => await_form_ok(expr),
        // The left side first; whatever comes after is evaluated once.
        ExprKind::Binary(_, a, b) => await_form_ok(a) && !has_await(b),
        ExprKind::Str(parts) => {
            let mut seen = false;
            parts.iter().all(|p| match p {
                StrPart::Text(_) => true,
                StrPart::Expr(x) if seen => !has_await(x),
                StrPart::Expr(x) => {
                    let ok = !has_await(x) || await_form_ok(x);
                    if has_await(x) {
                        seen = true;
                    }
                    // Before the await, only text may stand: an expression
                    // there would be evaluated again.
                    ok && (seen || matches!(x.kind, ExprKind::Int(_) | ExprKind::Str(_)))
                }
            })
        }
        _ => !has_await(e),
    }
}

/// Whether a statement with an `await` in it is one this compiler can
/// resume into.
pub(super) fn stmt_await_ok(s: &Stmt) -> bool {
    match s {
        Stmt::Let { init, .. } => init.as_ref().is_none_or(await_form_ok),
        Stmt::Assign { target, value, .. } => !has_await(target) && await_form_ok(value),
        Stmt::Return(e, _) => e.as_ref().is_none_or(await_form_ok),
        Stmt::Throw(e) => await_form_ok(e),
        Stmt::Defer(b) => {
            let mut found = false;
            visit_block(b, &mut |x| {
                found |= matches!(x.kind, ExprKind::Unary(UnOp::Await, _));
            });
            !found
        }
        Stmt::Break(_) | Stmt::Continue(_) => true,
        Stmt::While { conds, .. } => !conds_have_await(conds),
        Stmt::For { seq, .. } => !has_await(seq),
        Stmt::Guard { conds, .. } => !conds_have_await(conds),
        Stmt::Expr(e) => match &e.kind {
            ExprKind::If { conds, .. } => !conds_have_await(conds),
            ExprKind::Match { subject, .. } => await_form_ok(subject),
            ExprKind::Do { .. } | ExprKind::Block(_) => true,
            _ => await_form_ok(e),
        },
    }
}

fn conds_have_await(conds: &[Cond]) -> bool {
    conds.iter().any(|c| match c {
        Cond::Expr(e) | Cond::Let(_, e) => has_await(e),
    })
}

/// A statement whose `await` sits in a condition (`if let x = await f()`)
/// or in the sequence of a `for`: the awaited expression becomes a `let`
/// of its own just before it, and the statement uses the new name. The
/// copies keep their spans, so the checker's types still apply.
pub(super) fn hoist_awaits<'x>(s: &Stmt) -> Option<Vec<&'x Stmt>> {
    let hoist = |e: &Expr| -> (Stmt, Expr) {
        let name = format!("$h{}", e.span.start);
        let lets = Stmt::Let {
            mutable: false,
            pattern: Pattern {
                kind: PatternKind::Bind(name.clone()),
                span: e.span,
            },
            ty: None,
            init: Some(e.clone()),
        };
        let ident = Expr {
            kind: ExprKind::Ident(name),
            span: e.span,
        };
        (lets, ident)
    };
    let leak = |s: Stmt| -> &'x Stmt { Box::leak(Box::new(s)) };
    // Only the first condition can move before the statement: the others
    // are tested only if it holds.
    let first_cond = |conds: &[Cond]| -> Option<(Stmt, Vec<Cond>)> {
        let c = conds.first()?;
        let e = match c {
            Cond::Expr(e) | Cond::Let(_, e) => e,
        };
        if !has_await(e) {
            return None;
        }
        let (lets, ident) = hoist(e);
        let mut new = conds.to_vec();
        new[0] = match c {
            Cond::Expr(_) => Cond::Expr(ident),
            Cond::Let(p, _) => Cond::Let(p.clone(), ident),
        };
        Some((lets, new))
    };
    match s {
        Stmt::Expr(Expr {
            kind: ExprKind::If { conds, then, els },
            span,
        }) => {
            let (lets, conds) = first_cond(conds)?;
            let rewritten = Stmt::Expr(Expr {
                kind: ExprKind::If {
                    conds,
                    then: then.clone(),
                    els: els.clone(),
                },
                span: *span,
            });
            Some(vec![leak(lets), leak(rewritten)])
        }
        Stmt::Guard { conds, body } => {
            let (lets, conds) = first_cond(conds)?;
            let rewritten = Stmt::Guard {
                conds,
                body: body.clone(),
            };
            Some(vec![leak(lets), leak(rewritten)])
        }
        Stmt::For { pattern, seq, body } if has_await(seq) => {
            let (lets, ident) = hoist(seq);
            let rewritten = Stmt::For {
                pattern: pattern.clone(),
                seq: ident,
                body: body.clone(),
            };
            Some(vec![leak(lets), leak(rewritten)])
        }
        _ => None,
    }
}

// ----- functions written by the compiler itself -----

impl<'a> Lowerer<'_, 'a> {
    /// After this, task `tl` is done: if it is not, this function returns
    /// (to be called again when it is) with `k` as its state.
    /// With `release`, the function can be cancelled here: it gives up these
    /// locals and leaves with `Avbrutt`.
    pub(super) fn wait_for(&mut self, f: &mut Fx<'a>, tl: u32, k: u32, release: Option<&[u32]>) {
        let ctx = f.async_ctx.clone().expect("async function");
        let rt = self.async_rt();
        if let Some(locals) = release {
            f.b.get(ctx.task);
            f.b.load(Mem::I32, T_FLAGS);
            f.b.i32(CANCELLED);
            f.b.op(Op::I32And);
            f.b.open();
            f.b.i32(0);
            f.b.set(ctx.state);
            for l in locals {
                f.b.get(*l);
                f.b.call(self.rt.release);
            }
            self.cancelled_error(f);
            f.b.global_set(self.err);
            self.async_exit(f, Repr::Void, true, None);
            let then = f.b.close();
            f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
        }
        f.b.get(tl);
        f.b.get(ctx.task);
        f.b.call(rt.poll);
        f.b.op(Op::I32Eqz);
        f.b.open();
        f.b.i32(k as i32);
        f.b.set(ctx.state);
        f.b.emit(Instr::Return);
        let then = f.b.close();
        f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
        f.b.i32(0);
        f.b.set(ctx.state);
        f.b.get(ctx.task);
        f.b.call(rt.unwait);
    }

    /// An async function the compiler writes by hand (the call of a
    /// message, the serving of one): `body` gets the locals holding the
    /// parameters and must end by leaving through `async_exit`. Returns the
    /// start function: parameters in, task out. The task owns what it was
    /// given.
    pub(super) fn custom_async(
        &mut self,
        name: &str,
        params: &[ValType],
        body: &mut dyn FnMut(&mut Self, &mut Fx<'a>, &[u32]),
    ) -> FuncId {
        let mut f = Self::scratch(&[I32], &[]);
        let locals: Vec<u32> = params.iter().map(|vt| f.b.local(*vt)).collect();
        let state = f.b.local(I32);
        f.async_ctx = Some(AsyncCtx {
            task: 0,
            state,
            numbers: BTreeMap::new(),
            release_on_exit: vec![],
        });
        body(self, &mut f, &locals);
        let (step, slots) = to_frame(f.b.finish(name, None));
        let step_id = self.m.add_func(step);
        let body_index = self.m.table_index(step_id) as i32;
        let start = self.async_start(name, params, slots, body_index, &[]);
        self.m.add_func(start)
    }
}

// ----- spawn and første -----

impl<'a> Lowerer<'_, 'a> {
    /// `spawn { ... }`: the async closure on the stack is started, and the
    /// task it gives is queued; what comes out is that task (a `Task<T>`).
    pub(super) fn spawn_builtin(&mut self, f: &mut Fx<'a>) {
        let rt = self.async_rt();
        let c = f.b.local(I32);
        f.b.set(c);
        let t = f.b.local(I32);
        f.b.get(c);
        f.b.get(c);
        f.b.load(Mem::I32, HEADER);
        f.b.emit(Instr::CallIndirect {
            params: vec![I32],
            results: vec![I32],
        });
        f.b.set(t);
        // The task's frame holds its own reference to the closure.
        f.b.get(c);
        f.b.call(self.rt.release);
        f.b.get(t);
        f.b.call(rt.enqueue);
        f.b.get(t);
    }

    /// The two task arguments if `inner` is a call of `første`.
    fn first_call(&self, f: &Fx<'a>, inner: &'a Expr) -> Option<(&'a Expr, &'a Expr)> {
        let ExprKind::Call { args, .. } = &inner.kind else {
            return None;
        };
        let Some(Res::Fn { id, .. }) =
            self.env
                .resolved
                .get(&(f.file, inner.span.start, inner.span.end))
        else {
            return None;
        };
        let info = self.env.fn_info(*id)?;
        (info.builtin && info.name == "første" && args.len() == 2)
            .then(|| (&args[0].value, &args[1].value))
    }

    /// `await første(a, b)`: whichever task is done first gives its value,
    /// as `.venstre` or `.høyre`.
    fn await_first(
        &mut self,
        f: &mut Fx<'a>,
        whole: Span,
        a: &'a Expr,
        b: &'a Expr,
        ty: TyId,
    ) -> TyId {
        let ctx = f.async_ctx.clone().expect("async");
        let Some(&k) = ctx.numbers.get(&(whole.start, whole.end)) else {
            self.not_yet(f, whole);
            self.zero(f, ty);
            return ty;
        };
        let rt = self.async_rt();
        let (ta, tb) = (f.b.local(I32), f.b.local(I32));
        f.b.get(ctx.state);
        f.b.op(Op::I32Eqz);
        f.b.open();
        self.expr(f, a);
        f.b.set(ta);
        self.expr(f, b);
        f.b.set(tb);
        let then = f.b.close();
        f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
        // Cancelled while waiting: this `await` throws `Avbrutt`.
        self.cancel_check(f, &ctx, &[ta, tb]);
        // Both tasks get a chance to start and to wake this function.
        let (da, db) = (f.b.local(I32), f.b.local(I32));
        f.b.get(ta);
        f.b.get(ctx.task);
        f.b.call(rt.poll);
        f.b.set(da);
        f.b.get(tb);
        f.b.get(ctx.task);
        f.b.call(rt.poll);
        f.b.set(db);
        f.b.get(da);
        f.b.get(db);
        f.b.op(Op::I32Or);
        f.b.op(Op::I32Eqz);
        f.b.open();
        f.b.i32(k as i32);
        f.b.set(ctx.state);
        f.b.emit(Instr::Return);
        let then = f.b.close();
        f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
        f.b.i32(0);
        f.b.set(ctx.state);
        f.b.get(ctx.task);
        f.b.call(rt.unwait);
        // The winner: the first one that is done.
        let (winner, index) = (f.b.local(I32), f.b.local(I32));
        f.b.get(ta);
        f.b.load(Mem::I32, T_STATUS);
        f.b.op(Op::I32Eqz);
        f.b.set(index);
        f.b.get(tb);
        f.b.get(ta);
        f.b.get(index);
        f.b.emit(Instr::Select);
        f.b.set(winner);
        // A winner that failed throws.
        f.b.get(winner);
        f.b.load(Mem::I32, T_STATUS);
        f.b.i32(2);
        f.b.op(Op::I32Eq);
        f.b.open();
        let e = f.b.local(I32);
        f.b.get(winner);
        f.b.load(Mem::I32, T_ERROR);
        f.b.tee(e);
        f.b.call(self.rt.retain);
        f.b.get(e);
        f.b.global_set(self.err);
        self.propagate(f);
        let then = f.b.close();
        f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
        // `.venstre(value)` or `.høyre(value)`.
        let cases = self.enum_cases(ty).unwrap_or_default();
        let width = cases.iter().map(|c| c.1.len()).max().unwrap_or(0);
        let drop = self.enum_drop(ty);
        let p = f.b.local(I32);
        f.b.i32(SLOT as i32 * (width as i32 + 1));
        f.b.i32(drop);
        f.b.call(self.rt.alloc);
        f.b.set(p);
        // index 1 (`ta` not done) means `.høyre`: the tag is `1 - done_a`... ta done = 0.
        f.b.get(p);
        f.b.get(index);
        f.b.store(Mem::I32, HEADER);
        for (case, (_, fields)) in cases.iter().enumerate() {
            let Some((_, ft)) = fields.first() else {
                continue;
            };
            let r = self.repr(*ft);
            f.b.get(index);
            f.b.i32(case as i32);
            f.b.op(Op::I32Eq);
            f.b.open();
            if r != Repr::Void {
                f.b.get(p);
                f.b.get(winner);
                f.b.load(Mem::I64, T_RESULT);
                match r {
                    Repr::I64 => {}
                    Repr::F64 => f.b.op(Op::F64ReinterpretI64),
                    _ => f.b.op(Op::I32WrapI64),
                }
                if r == Repr::Ptr {
                    let q = f.b.local(I32);
                    f.b.tee(q);
                    f.b.get(q);
                    f.b.call(self.rt.retain);
                }
                f.b.store(mem(r), case_offset(0));
            }
            let then = f.b.close();
            f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
        }
        for t in [ta, tb] {
            f.b.get(t);
            f.b.call(self.rt.release);
        }
        f.b.get(p);
        ty
    }
}
