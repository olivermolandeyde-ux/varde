// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Builds one IR function: locals, nested blocks and branch depths.

use crate::ir::{BlockType, Func, FuncId, GlobalId, Instr, Mem, Op, ValType};

pub struct FuncBuilder {
    params: Vec<ValType>,
    results: Vec<ValType>,
    locals: Vec<ValType>,
    /// The instruction list of each open block; the first is the body.
    stack: Vec<Vec<Instr>>,
}

/// A block or loop that `br` can target, by its absolute nesting depth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Label(usize);

impl FuncBuilder {
    pub fn new(params: &[ValType], results: &[ValType]) -> Self {
        FuncBuilder {
            params: params.to_vec(),
            results: results.to_vec(),
            locals: Vec::new(),
            stack: vec![Vec::new()],
        }
    }

    pub fn results(&self) -> &[ValType] {
        &self.results
    }

    /// A new local variable; returns its index.
    pub fn local(&mut self, t: ValType) -> u32 {
        self.locals.push(t);
        (self.params.len() + self.locals.len() - 1) as u32
    }

    /// Parameters and locals so far, in index order.
    pub fn local_types(&self) -> Vec<ValType> {
        self.params.iter().chain(&self.locals).copied().collect()
    }

    pub fn local_type(&self, index: u32) -> ValType {
        let i = index as usize;
        if i < self.params.len() {
            self.params[i]
        } else {
            self.locals[i - self.params.len()]
        }
    }

    pub fn emit(&mut self, i: Instr) {
        if let Some(top) = self.stack.last_mut() {
            top.push(i);
        }
    }

    pub fn emit_all(&mut self, is: impl IntoIterator<Item = Instr>) {
        for i in is {
            self.emit(i);
        }
    }

    // ----- shorthands -----

    pub fn get(&mut self, l: u32) {
        self.emit(Instr::LocalGet(l));
    }
    pub fn set(&mut self, l: u32) {
        self.emit(Instr::LocalSet(l));
    }
    pub fn tee(&mut self, l: u32) {
        self.emit(Instr::LocalTee(l));
    }
    pub fn i32(&mut self, v: i32) {
        self.emit(Instr::I32Const(v));
    }
    pub fn i64(&mut self, v: i64) {
        self.emit(Instr::I64Const(v));
    }
    pub fn f64(&mut self, v: f64) {
        self.emit(Instr::F64Const(v));
    }
    pub fn op(&mut self, o: Op) {
        self.emit(Instr::Op(o));
    }
    pub fn call(&mut self, f: FuncId) {
        self.emit(Instr::Call(f));
    }
    pub fn load(&mut self, m: Mem, offset: u32) {
        self.emit(Instr::Load(m, offset));
    }
    pub fn store(&mut self, m: Mem, offset: u32) {
        self.emit(Instr::Store(m, offset));
    }
    pub fn global_get(&mut self, g: GlobalId) {
        self.emit(Instr::GlobalGet(g));
    }
    pub fn global_set(&mut self, g: GlobalId) {
        self.emit(Instr::GlobalSet(g));
    }
    pub fn drop_value(&mut self) {
        self.emit(Instr::Drop);
    }
    pub fn trap(&mut self) {
        self.emit(Instr::Unreachable);
    }

    // ----- structure -----

    /// The label of the next block or loop opened.
    fn next_label(&self) -> Label {
        Label(self.stack.len())
    }

    /// Branch depth from here to `target`.
    fn depth_to(&self, target: Label) -> u32 {
        (self.stack.len() - 1 - target.0) as u32
    }

    pub fn br(&mut self, target: Label) {
        let d = self.depth_to(target);
        self.emit(Instr::Br(d));
    }

    pub fn br_if(&mut self, target: Label) {
        let d = self.depth_to(target);
        self.emit(Instr::BrIf(d));
    }

    /// Opens a nested instruction list (a block, loop or `if` arm) and
    /// returns its label; `close` returns the list for the caller to wrap.
    pub fn open(&mut self) -> Label {
        let label = self.next_label();
        self.stack.push(Vec::new());
        label
    }

    pub fn close(&mut self) -> Vec<Instr> {
        self.stack.pop().unwrap_or_default()
    }

    pub fn block(&mut self, bt: BlockType, f: impl FnOnce(&mut Self, Label)) {
        let label = self.next_label();
        self.stack.push(Vec::new());
        f(self, label);
        let body = self.stack.pop().unwrap_or_default();
        self.emit(Instr::Block(bt, body));
    }

    pub fn loop_(&mut self, bt: BlockType, f: impl FnOnce(&mut Self, Label)) {
        let label = self.next_label();
        self.stack.push(Vec::new());
        f(self, label);
        let body = self.stack.pop().unwrap_or_default();
        self.emit(Instr::Loop(bt, body));
    }

    /// `if` with the condition already on the stack.
    pub fn if_else(
        &mut self,
        bt: BlockType,
        then: impl FnOnce(&mut Self),
        els: impl FnOnce(&mut Self),
    ) {
        self.stack.push(Vec::new());
        then(self);
        let t = self.stack.pop().unwrap_or_default();
        self.stack.push(Vec::new());
        els(self);
        let e = self.stack.pop().unwrap_or_default();
        self.emit(Instr::If(bt, t, e));
    }

    pub fn if_(&mut self, then: impl FnOnce(&mut Self)) {
        self.if_else(BlockType::Empty, then, |_| {});
    }

    /// A `while` loop: `cond` leaves an i32; `body` runs while it is not 0.
    /// The labels let `body` break out or continue.
    pub fn while_(
        &mut self,
        cond: impl FnOnce(&mut Self),
        body: impl FnOnce(&mut Self, Label, Label),
    ) {
        self.block(BlockType::Empty, |b, exit| {
            b.loop_(BlockType::Empty, |b, again| {
                cond(b);
                b.op(Op::I32Eqz);
                b.br_if(exit);
                body(b, exit, again);
                b.br(again);
            });
        });
    }

    pub fn finish(mut self, name: &str, export: Option<&str>) -> Func {
        let body = self.stack.drain(..).next().unwrap_or_default();
        Func {
            name: name.to_string(),
            params: self.params,
            results: self.results,
            locals: self.locals,
            body,
            export: export.map(str::to_string),
        }
    }
}
