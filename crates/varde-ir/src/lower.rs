// SPDX-License-Identifier: Apache-2.0
//! Lowers a type-checked program to the IR (docs/milestones/v4.md).
//!
//! Ownership follows D22: every expression leaves an owned (+1) value; the
//! receiver of a value (a variable, a callee) owns it. Variables are
//! released when their block ends, parameters when their function returns.
//! Runtime helpers borrow their arguments (D23).

use std::collections::{HashMap, VecDeque};

use varde_syntax::{
    Arg, AssignOp, BinOp, Block, Closure, Cond, Diagnostic, Expr, ExprKind, Pattern, PatternKind,
    Span, Stmt, StrPart, UnOp,
};
use varde_types::body::ExprTypes;
use varde_types::env::{Decl, Env, FileId, ParamInfo, Res};
use varde_types::ty::{DeclId, Prim, Ty, TyId, Types};
use varde_types::{Checked, USER};

use crate::builder::{FuncBuilder, Label};
use crate::ir::{BlockType, Func, FuncId, Instr, Mem, Module, Op, ValType};
use crate::rt::{Rt, static_str};

/// How a value of a type is held in WebAssembly (D21).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repr {
    /// No value (`()`, `Never`).
    Void,
    /// Every integer type.
    I64,
    /// `Float` and `Float32`.
    F64,
    /// `Bool` and `Char`.
    I32,
    /// A reference-counted block, or 0 for nil.
    Ptr,
}

impl Repr {
    pub fn val(self) -> Option<ValType> {
        match self {
            Repr::Void => None,
            Repr::I64 => Some(ValType::I64),
            Repr::F64 => Some(ValType::F64),
            Repr::I32 | Repr::Ptr => Some(ValType::I32),
        }
    }

    fn block(self) -> BlockType {
        self.val().map_or(BlockType::Empty, BlockType::Value)
    }
}

/// Message E0294.
pub const NOT_YET: &str = "this is valid Varde, but the compiler cannot generate code for it yet";

/// Lowers the checked program to an IR module whose export `main` runs it.
pub fn lower(checked: &mut Checked<'_>) -> Result<Module, Diagnostic> {
    let Checked { env, types, .. } = checked;
    let mut m = Module::default();
    let rt = Rt::new(&mut m);
    let mut l = Lowerer {
        env,
        table: types,
        m,
        rt,
        instances: HashMap::new(),
        queue: VecDeque::new(),
        strings: HashMap::new(),
        failed: None,
    };
    let main = l
        .env
        .globals
        .get("main")
        .copied()
        .filter(|id| l.env.fn_info(*id).is_some_and(|f| f.file == USER));
    let Some(main) = main else {
        return Err(Diagnostic::new(
            Span { start: 0, end: 0 },
            "no 'main' function; add: fn main() { }",
        ));
    };
    let main_fn = l.instance(main, HashMap::new());
    while let Some((id, decl, subst)) = l.queue.pop_front() {
        l.function(id, decl, subst);
        if let Some(d) = l.failed.take() {
            return Err(d);
        }
    }
    {
        let f = l.m.func_mut(main_fn);
        if !f.params.is_empty() || !f.results.is_empty() {
            return Err(Diagnostic::new(Span { start: 0, end: 0 }, NOT_YET));
        }
        f.export = Some(varde_rt::ENTRY.to_string());
    }
    l.rt.finish(&mut l.m);
    Ok(l.m)
}

struct Lowerer<'c, 'a> {
    env: &'c mut Env<'a>,
    table: &'c ExprTypes,
    m: Module,
    rt: Rt,
    instances: HashMap<(DeclId, Vec<(DeclId, TyId)>), FuncId>,
    queue: VecDeque<(FuncId, DeclId, HashMap<DeclId, TyId>)>,
    strings: HashMap<String, u32>,
    /// The first construct that cannot be lowered yet.
    failed: Option<Diagnostic>,
}

/// A local variable.
#[derive(Debug, Clone, Copy)]
struct Var {
    local: u32,
    ty: TyId,
    repr: Repr,
}

#[derive(Default)]
struct Scope<'a> {
    vars: Vec<(String, Var)>,
    defers: Vec<&'a Block>,
}

struct LoopCtx {
    exit: Label,
    next: Label,
    /// `break` leaves the scopes from this depth up.
    break_from: usize,
    /// `continue` leaves the scopes from this depth up.
    continue_from: usize,
}

/// One function being lowered.
struct Fx<'a> {
    b: FuncBuilder,
    subst: HashMap<DeclId, TyId>,
    scopes: Vec<Scope<'a>>,
    loops: Vec<LoopCtx>,
    ret: TyId,
    /// The file whose spans the expressions being lowered come from.
    file: FileId,
}

impl Fx<'_> {
    fn lookup(&self, name: &str) -> Option<Var> {
        self.scopes
            .iter()
            .rev()
            .flat_map(|s| s.vars.iter().rev())
            .find(|(n, _)| n == name)
            .map(|(_, v)| *v)
    }

    fn bind(&mut self, name: &str, var: Var) {
        if let Some(s) = self.scopes.last_mut() {
            s.vars.push((name.to_string(), var));
        }
    }

    /// Wraps the instructions since `open` in a block.
    fn close_block(&mut self, bt: BlockType) {
        let body = self.b.close();
        self.b.emit(Instr::Block(bt, body));
    }

    fn close_loop(&mut self) {
        let body = self.b.close();
        self.b.emit(Instr::Loop(BlockType::Empty, body));
    }
}

/// Bits in an integer type.
fn width(p: Prim) -> i64 {
    match p {
        Prim::Int8 | Prim::UInt8 => 8,
        Prim::Int16 | Prim::UInt16 => 16,
        Prim::Int32 | Prim::UInt32 => 32,
        _ => 64,
    }
}

impl<'a> Lowerer<'_, 'a> {
    fn not_yet(&mut self, f: &Fx<'a>, span: Span) {
        if self.failed.is_none() {
            // A span in the library would point into the wrong text.
            let span = if f.file == USER {
                span
            } else {
                Span { start: 0, end: 0 }
            };
            self.failed = Some(Diagnostic::new(span, NOT_YET));
        }
    }

    // ----- types -----

    fn concrete(&mut self, ty: TyId, subst: &HashMap<DeclId, TyId>) -> TyId {
        if subst.is_empty() {
            ty
        } else {
            self.env.types.subst(ty, subst)
        }
    }

    fn repr(&self, ty: TyId) -> Repr {
        match self.env.types.get(ty) {
            Ty::Void | Ty::Never | Ty::Error => Repr::Void,
            Ty::Prim(Prim::Float | Prim::Float32) => Repr::F64,
            Ty::Prim(Prim::Bool | Prim::Char) => Repr::I32,
            Ty::Prim(Prim::String) => Repr::Ptr,
            Ty::Prim(_) => Repr::I64,
            _ => Repr::Ptr,
        }
    }

    fn prim(&self, ty: TyId) -> Option<Prim> {
        match self.env.types.get(ty) {
            Ty::Prim(p) => Some(*p),
            _ => None,
        }
    }

    fn optional_inner(&self, ty: TyId) -> Option<TyId> {
        match self.env.types.get(ty) {
            Ty::Optional(inner) => Some(*inner),
            _ => None,
        }
    }

    /// The type the checker recorded for a span, made concrete.
    fn type_at(&mut self, f: &Fx<'a>, span: Span) -> TyId {
        let t = self
            .table
            .get(&(f.file, span.start, span.end))
            .copied()
            .unwrap_or(Types::ERROR);
        self.concrete(t, &f.subst)
    }

    fn string_literal(&mut self, s: &str) -> u32 {
        if let Some(&a) = self.strings.get(s) {
            return a;
        }
        let a = static_str(&mut self.m, s);
        self.strings.insert(s.to_string(), a);
        a
    }

    // ----- functions -----

    /// The function for `id` with its generic parameters bound by `subst`.
    fn instance(&mut self, id: DeclId, subst: HashMap<DeclId, TyId>) -> FuncId {
        let mut key: Vec<(DeclId, TyId)> = subst.iter().map(|(k, v)| (*k, *v)).collect();
        key.sort();
        if let Some(&f) = self.instances.get(&(id, key.clone())) {
            return f;
        }
        let info = self
            .env
            .fn_info(id)
            .cloned()
            .expect("instance of a function");
        let mut params = Vec::new();
        if info.owner.is_some() && !info.is_static {
            params.push(ValType::I32);
        }
        for p in &info.params {
            let t = self.concrete(p.ty, &subst);
            params.extend(self.repr(t).val());
        }
        let ret = self.concrete(info.ret, &subst);
        let results: Vec<ValType> = self.repr(ret).val().into_iter().collect();
        let f = self.m.add_func(Func {
            name: info.name.clone(),
            params,
            results,
            locals: vec![],
            body: vec![],
            export: None,
        });
        self.instances.insert((id, key), f);
        self.queue.push_back((f, id, subst));
        f
    }

    fn function(&mut self, id: FuncId, decl: DeclId, subst: HashMap<DeclId, TyId>) {
        let info = self.env.fn_info(decl).cloned().expect("function");
        let (params, results) = {
            let func = self.m.func(id);
            (func.params.clone(), func.results.clone())
        };
        let ret = self.concrete(info.ret, &subst);
        let mut f = Fx {
            b: FuncBuilder::new(&params, &results),
            subst,
            scopes: vec![Scope::default()],
            loops: Vec::new(),
            ret,
            file: info.file,
        };
        let Some(body) = info.body.filter(|_| info.owner.is_none() && !info.throws) else {
            // Methods and errors come in a later step (docs/STUBS.md).
            self.not_yet(&f, info.span);
            return;
        };
        let mut index = 0;
        for p in &info.params {
            let t = self.concrete(p.ty, &f.subst);
            let repr = self.repr(t);
            if repr != Repr::Void {
                f.bind(
                    &p.name,
                    Var {
                        local: index,
                        ty: t,
                        repr,
                    },
                );
                index += 1;
            }
        }
        let value = self.block_value(&mut f, body, Some(ret));
        if value != Types::NEVER {
            let repr = self.repr(ret);
            self.return_from(&mut f, repr);
        }
        let name = format!("{}#{}", info.name, id.0);
        *self.m.func_mut(id) = f.b.finish(&name, None);
    }

    /// Leaves the function with the value on the stack (if any): runs every
    /// `defer` and releases every variable, innermost first.
    fn return_from(&mut self, f: &mut Fx<'a>, repr: Repr) {
        let tmp = repr.val().map(|t| {
            let l = f.b.local(t);
            f.b.set(l);
            l
        });
        for depth in (0..f.scopes.len()).rev() {
            self.cleanup_scope(f, depth);
        }
        if let Some(l) = tmp {
            f.b.get(l);
        }
        f.b.emit(Instr::Return);
    }

    /// Runs the defers and releases the variables of scope `depth`. The
    /// scope stays: an early exit may leave the same scope again later.
    fn cleanup_scope(&mut self, f: &mut Fx<'a>, depth: usize) {
        // A defer sees only the names visible where it was written.
        let inner = f.scopes.split_off(depth + 1);
        let loops = std::mem::take(&mut f.loops);
        let defers: Vec<&'a Block> = f.scopes[depth].defers.iter().rev().copied().collect();
        for d in defers {
            self.block_stmts(f, d);
        }
        f.loops = loops;
        let vars: Vec<Var> = f.scopes[depth].vars.iter().map(|(_, v)| *v).collect();
        for v in vars.into_iter().rev() {
            if v.repr == Repr::Ptr {
                f.b.get(v.local);
                f.b.call(self.rt.release);
            }
        }
        f.scopes.extend(inner);
    }

    fn pop_scope(&mut self, f: &mut Fx<'a>) {
        let depth = f.scopes.len() - 1;
        self.cleanup_scope(f, depth);
        f.scopes.pop();
    }

    // ----- blocks and statements -----

    /// A block whose last expression is its value, of type `want`.
    /// Returns `Never` if the block never finishes.
    fn block_value(&mut self, f: &mut Fx<'a>, b: &'a Block, want: Option<TyId>) -> TyId {
        f.scopes.push(Scope::default());
        let want = want.filter(|w| self.repr(*w) != Repr::Void);
        let mut produced = false;
        let n = b.stmts.len();
        for (i, s) in b.stmts.iter().enumerate() {
            let diverged = match (s, want) {
                (Stmt::Expr(e), Some(w)) if i + 1 == n => {
                    let t = self.expr(f, e);
                    self.coerce(f, t, w, e.span);
                    produced = true;
                    t == Types::NEVER
                }
                _ => self.stmt(f, s),
            };
            if diverged {
                // Every exit path already cleaned up; the rest is dead.
                f.scopes.pop();
                return Types::NEVER;
            }
        }
        if let Some(w) = want.filter(|_| !produced) {
            self.zero(f, w);
        }
        let repr = want.map_or(Repr::Void, |w| self.repr(w));
        let tmp = repr.val().map(|t| {
            let l = f.b.local(t);
            f.b.set(l);
            l
        });
        self.pop_scope(f);
        if let Some(l) = tmp {
            f.b.get(l);
        }
        want.unwrap_or(Types::VOID)
    }

    /// A block used as a statement. Returns true if it never finishes.
    fn block_stmts(&mut self, f: &mut Fx<'a>, b: &'a Block) -> bool {
        self.block_value(f, b, None) == Types::NEVER
    }

    /// Drops a value nobody uses.
    fn discard(&mut self, f: &mut Fx<'a>, t: TyId) {
        match self.repr(t) {
            Repr::Void => {}
            Repr::Ptr => f.b.call(self.rt.release),
            _ => f.b.drop_value(),
        }
    }

    /// Returns true if the statement never finishes (return, break, ...).
    fn stmt(&mut self, f: &mut Fx<'a>, s: &'a Stmt) -> bool {
        match s {
            Stmt::Expr(e) => {
                let t = self.expr(f, e);
                self.discard(f, t);
                t == Types::NEVER
            }
            Stmt::Let { pattern, init, .. } => {
                let ty = self.type_at(f, pattern.span);
                match init {
                    Some(e) => {
                        let t = self.expr(f, e);
                        if t == Types::NEVER {
                            return true;
                        }
                        self.coerce(f, t, ty, e.span);
                    }
                    None => self.zero(f, ty),
                }
                self.bind_pattern(f, pattern, ty);
                false
            }
            Stmt::Assign { target, op, value } => {
                self.assign(f, target, *op, value);
                false
            }
            Stmt::Return(value, _) => {
                let ret = f.ret;
                if let Some(e) = value {
                    let t = self.expr(f, e);
                    self.coerce(f, t, ret, e.span);
                }
                let repr = self.repr(ret);
                self.return_from(f, repr);
                true
            }
            Stmt::Break(_) | Stmt::Continue(_) => {
                let Some(lp) = f.loops.last() else {
                    return true;
                };
                let (target, from) = match s {
                    Stmt::Break(_) => (lp.exit, lp.break_from),
                    _ => (lp.next, lp.continue_from),
                };
                for d in (from..f.scopes.len()).rev() {
                    self.cleanup_scope(f, d);
                }
                f.b.br(target);
                true
            }
            Stmt::While { conds, body } => {
                let depth = f.scopes.len();
                let exit = f.b.open();
                let again = f.b.open();
                self.cond_tests(f, conds, exit);
                f.loops.push(LoopCtx {
                    exit,
                    next: again,
                    break_from: depth,
                    continue_from: depth,
                });
                self.block_stmts(f, body);
                f.loops.pop();
                f.b.br(again);
                f.close_loop();
                f.close_block(BlockType::Empty);
                false
            }
            Stmt::For { pattern, seq, body } => {
                self.for_loop(f, pattern, seq, body);
                false
            }
            Stmt::Guard { conds, body } => {
                let ok = f.b.open();
                let fail = f.b.open();
                self.cond_tests(f, conds, fail);
                f.b.br(ok);
                f.close_block(BlockType::Empty);
                self.block_stmts(f, body);
                f.close_block(BlockType::Empty);
                false
            }
            Stmt::Defer(b) => {
                if let Some(s) = f.scopes.last_mut() {
                    s.defers.push(b);
                }
                false
            }
            Stmt::Throw(e) => {
                self.not_yet(f, e.span);
                true
            }
        }
    }

    /// Branches to `fail` unless every condition holds.
    fn cond_tests(&mut self, f: &mut Fx<'a>, conds: &'a [Cond], fail: Label) {
        for c in conds {
            match c {
                Cond::Expr(e) => {
                    self.expr(f, e);
                    f.b.op(Op::I32Eqz);
                    f.b.br_if(fail);
                }
                Cond::Let(p, _) => self.not_yet(f, p.span),
            }
        }
    }

    fn for_loop(&mut self, f: &mut Fx<'a>, pattern: &'a Pattern, seq: &'a Expr, body: &'a Block) {
        enum Kind {
            Range { i: u32, end: u32, inclusive: bool },
            Text { s: u32, at: u32 },
        }
        let elem = self.type_at(f, pattern.span);
        let seq_ty = self.type_at(f, seq.span);
        // The scope of the loop itself: the sequence and the counters.
        f.scopes.push(Scope::default());
        let outer = f.scopes.len();
        let kind = match &seq.kind {
            ExprKind::Binary(op @ (BinOp::RangeExcl | BinOp::RangeIncl), lo, hi)
                if self.repr(elem) == Repr::I64 =>
            {
                let (i, end) = (f.b.local(ValType::I64), f.b.local(ValType::I64));
                self.expr(f, lo);
                f.b.set(i);
                self.expr(f, hi);
                f.b.set(end);
                Kind::Range {
                    i,
                    end,
                    inclusive: *op == BinOp::RangeIncl,
                }
            }
            _ if self.prim(seq_ty) == Some(Prim::String) => {
                let s = f.b.local(ValType::I32);
                self.expr(f, seq);
                f.b.set(s);
                // Released with the loop's scope, also on `return`.
                f.bind(
                    "",
                    Var {
                        local: s,
                        ty: seq_ty,
                        repr: Repr::Ptr,
                    },
                );
                let at = f.b.local(ValType::I32);
                Kind::Text { s, at }
            }
            _ => {
                self.not_yet(f, seq.span);
                f.scopes.pop();
                return;
            }
        };
        let unsigned = self.prim(elem) == Some(Prim::UInt64);
        let exit = f.b.open();
        let again = f.b.open();
        // Test, then put the next element on the stack.
        match kind {
            Kind::Range { i, end, inclusive } => {
                f.b.get(i);
                f.b.get(end);
                f.b.op(match (inclusive, unsigned) {
                    (true, false) => Op::I64GtS,
                    (true, true) => Op::I64GtU,
                    (false, false) => Op::I64GeS,
                    (false, true) => Op::I64GeU,
                });
                f.b.br_if(exit);
                f.b.get(i);
            }
            Kind::Text { s, at } => {
                f.b.get(at);
                f.b.get(s);
                f.b.load(Mem::I32, varde_rt::layout::STR_LEN);
                f.b.op(Op::I32GeU);
                f.b.br_if(exit);
                let v = f.b.local(ValType::I64);
                f.b.get(s);
                f.b.get(at);
                f.b.call(self.rt.str_next);
                f.b.tee(v);
                f.b.op(Op::I32WrapI64);
                f.b.set(at);
                f.b.get(v);
                f.b.i64(32);
                f.b.op(Op::I64ShrU);
                f.b.op(Op::I32WrapI64);
            }
        }
        f.scopes.push(Scope::default());
        self.bind_pattern(f, pattern, elem);
        let next = f.b.open();
        f.loops.push(LoopCtx {
            exit,
            next,
            break_from: outer,
            continue_from: outer + 1,
        });
        self.block_stmts(f, body);
        f.loops.pop();
        f.close_block(BlockType::Empty);
        self.pop_scope(f);
        if let Kind::Range { i, end, inclusive } = kind {
            if inclusive {
                // Stop before stepping past the end, which may be Int.max.
                f.b.get(i);
                f.b.get(end);
                f.b.op(Op::I64Eq);
                f.b.br_if(exit);
            }
            f.b.get(i);
            f.b.i64(1);
            f.b.op(Op::I64Add);
            f.b.set(i);
        }
        f.b.br(again);
        f.close_loop();
        f.close_block(BlockType::Empty);
        self.pop_scope(f);
    }

    /// Takes the value on the stack into the pattern's variables.
    fn bind_pattern(&mut self, f: &mut Fx<'a>, p: &'a Pattern, ty: TyId) {
        match &p.kind {
            PatternKind::Bind(name) => {
                let repr = self.repr(ty);
                if let Some(t) = repr.val() {
                    let local = f.b.local(t);
                    f.b.set(local);
                    f.bind(name, Var { local, ty, repr });
                }
            }
            PatternKind::Wildcard => self.discard(f, ty),
            _ => {
                self.discard(f, ty);
                self.not_yet(f, p.span);
            }
        }
    }

    fn zero(&mut self, f: &mut Fx<'a>, ty: TyId) {
        match self.repr(ty) {
            Repr::Void => {}
            Repr::I64 => f.b.i64(0),
            Repr::F64 => f.b.f64(0.0),
            Repr::I32 | Repr::Ptr => f.b.i32(0),
        }
    }

    fn assign(&mut self, f: &mut Fx<'a>, target: &'a Expr, op: AssignOp, value: &'a Expr) {
        let var = match &target.kind {
            ExprKind::Ident(name) => f.lookup(name),
            _ => None,
        };
        let Some(var) = var else {
            self.not_yet(f, target.span);
            return;
        };
        let bin = match op {
            AssignOp::Set => None,
            AssignOp::Add => Some(BinOp::Add),
            AssignOp::Sub => Some(BinOp::Sub),
            AssignOp::Mul => Some(BinOp::Mul),
            AssignOp::Div => Some(BinOp::Div),
            AssignOp::Rem => Some(BinOp::Rem),
        };
        if bin.is_some() {
            self.read_var(f, var);
        }
        let t = self.expr(f, value);
        self.coerce(f, t, var.ty, value.span);
        if let Some(bin) = bin {
            self.arith(f, bin, var.ty, target.span);
        }
        if var.repr == Repr::Ptr {
            // The old value goes after the new one exists: `s = s + "x"`.
            f.b.get(var.local);
            f.b.call(self.rt.release);
        }
        f.b.set(var.local);
    }

    fn read_var(&mut self, f: &mut Fx<'a>, var: Var) {
        f.b.get(var.local);
        if var.repr == Repr::Ptr {
            f.b.get(var.local);
            f.b.call(self.rt.retain);
        }
    }

    /// Converts the value on the stack from `from` to `to` where the checker
    /// allowed it: `T` into `T?` boxes scalars (D21).
    fn coerce(&mut self, f: &mut Fx<'a>, from: TyId, to: TyId, span: Span) {
        if from == to || from == Types::NEVER || from == Types::ERROR {
            return;
        }
        let Some(inner) = self.optional_inner(to) else {
            return;
        };
        if self.optional_inner(from).is_some() || self.repr(from) == Repr::Void {
            return;
        }
        match self.repr(inner) {
            Repr::Ptr if self.optional_inner(inner).is_none() => {}
            Repr::Ptr => self.not_yet(f, span),
            repr => self.box_scalar(f, repr),
        }
    }

    /// Puts the scalar on the stack in a one-slot block.
    fn box_scalar(&mut self, f: &mut Fx<'a>, repr: Repr) {
        let Some(t) = repr.val() else { return };
        let v = f.b.local(t);
        f.b.set(v);
        f.b.i32(8);
        f.b.i32(-1);
        f.b.call(self.rt.alloc);
        let p = f.b.local(ValType::I32);
        f.b.tee(p);
        f.b.get(v);
        f.b.store(
            match repr {
                Repr::I64 => Mem::I64,
                Repr::F64 => Mem::F64,
                _ => Mem::I32,
            },
            varde_rt::layout::HEADER,
        );
        f.b.get(p);
    }

    // ----- expressions -----

    /// Lowers `e`, leaving an owned value. Returns its (concrete) type.
    fn expr(&mut self, f: &mut Fx<'a>, e: &'a Expr) -> TyId {
        let ty = self.type_at(f, e.span);
        match &e.kind {
            ExprKind::Int(_) | ExprKind::Float(_) => {
                // A literal where `T?` is expected is a `T`, then boxed.
                let scalar = self.optional_inner(ty).unwrap_or(ty);
                match (&e.kind, self.repr(scalar)) {
                    (ExprKind::Int(v), Repr::F64) => f.b.f64(*v as f64),
                    (ExprKind::Int(v), _) => f.b.i64(*v as i64),
                    (ExprKind::Float(v), _) => f.b.f64(*v),
                    _ => {}
                }
                scalar
            }
            ExprKind::Bool(v) => {
                f.b.i32(i32::from(*v));
                Types::prim(Prim::Bool)
            }
            ExprKind::Nil => {
                f.b.i32(0);
                ty
            }
            ExprKind::Str(parts) => {
                self.string(f, parts);
                Types::prim(Prim::String)
            }
            ExprKind::Paren(inner) => self.expr(f, inner),
            ExprKind::Ident(name) => self.ident(f, name, e.span, ty),
            ExprKind::Unary(op, inner) => self.unary(f, *op, inner, ty, e.span),
            ExprKind::Binary(op, a, b) => self.binary(f, *op, a, b, ty, e.span),
            ExprKind::Cast {
                expr,
                optional: false,
                ..
            } => {
                let from = self.expr(f, expr);
                self.convert(f, from, ty, e.span);
                ty
            }
            ExprKind::Call {
                callee,
                args,
                trailing,
            } => self.call(f, e, callee, args, trailing.as_deref()),
            ExprKind::If { conds, then, els } => self.if_expr(f, conds, then, els.as_deref(), ty),
            ExprKind::Block(b) => self.block_value(f, b, Some(ty)),
            _ => {
                self.not_yet(f, e.span);
                self.zero(f, ty);
                ty
            }
        }
    }

    fn ident(&mut self, f: &mut Fx<'a>, name: &str, span: Span, ty: TyId) -> TyId {
        if let Some(var) = f.lookup(name) {
            self.read_var(f, var);
            return var.ty;
        }
        let constant = self
            .env
            .globals
            .get(name)
            .and_then(|id| match self.env.decl(*id) {
                Decl::Const(c) => Some((c.file, c.value)),
                _ => None,
            });
        match constant {
            // A constant's value is computed where it is used.
            Some((file, value)) => {
                let t = self.foreign(f, file, HashMap::new(), value);
                self.coerce(f, t, ty, span);
                ty
            }
            None => {
                self.not_yet(f, span);
                self.zero(f, ty);
                ty
            }
        }
    }

    /// Lowers an expression from another declaration (a constant's value,
    /// a parameter default), where only that declaration's names count.
    fn foreign(
        &mut self,
        f: &mut Fx<'a>,
        file: FileId,
        subst: HashMap<DeclId, TyId>,
        e: &'a Expr,
    ) -> TyId {
        let scopes = std::mem::replace(&mut f.scopes, vec![Scope::default()]);
        let loops = std::mem::take(&mut f.loops);
        let subst = std::mem::replace(&mut f.subst, subst);
        let file = std::mem::replace(&mut f.file, file);
        let t = self.expr(f, e);
        f.file = file;
        f.subst = subst;
        f.loops = loops;
        f.scopes = scopes;
        t
    }

    /// Builds a string from literal text and interpolated values.
    fn string(&mut self, f: &mut Fx<'a>, parts: &'a [StrPart]) {
        let acc = f.b.local(ValType::I32);
        let mut first = true;
        for part in parts {
            match part {
                StrPart::Text(t) => {
                    let a = self.string_literal(t);
                    f.b.i32(a as i32);
                }
                StrPart::Expr(x) => {
                    let t = self.expr(f, x);
                    self.text_of(f, t, x.span);
                }
            }
            if first {
                f.b.set(acc);
                first = false;
            } else {
                self.concat_into(f, acc);
            }
        }
        if first {
            let a = self.string_literal("");
            f.b.i32(a as i32);
        } else {
            f.b.get(acc);
        }
    }

    /// `acc = acc + top`, releasing both old strings.
    fn concat_into(&mut self, f: &mut Fx<'a>, acc: u32) {
        let piece = f.b.local(ValType::I32);
        f.b.set(piece);
        f.b.get(acc);
        f.b.get(piece);
        f.b.call(self.rt.str_concat);
        f.b.get(acc);
        f.b.call(self.rt.release);
        f.b.get(piece);
        f.b.call(self.rt.release);
        f.b.set(acc);
    }

    /// Replaces the owned value on the stack by its text form (D24).
    fn text_of(&mut self, f: &mut Fx<'a>, t: TyId, span: Span) {
        match self.prim(t) {
            Some(Prim::String) => {}
            Some(Prim::Bool) => f.b.call(self.rt.bool_to_str),
            Some(Prim::Char) => f.b.call(self.rt.char_to_str),
            Some(Prim::Float | Prim::Float32) => f.b.call(self.rt.float_to_str),
            Some(Prim::UInt64) => f.b.call(self.rt.uint_to_str),
            Some(_) => f.b.call(self.rt.int_to_str),
            None => {
                self.not_yet(f, span);
                self.discard(f, t);
                f.b.i32(0);
            }
        }
    }

    fn unary(&mut self, f: &mut Fx<'a>, op: UnOp, inner: &'a Expr, ty: TyId, span: Span) -> TyId {
        match op {
            UnOp::Neg => match (&inner.kind, self.repr(ty)) {
                (ExprKind::Int(v), Repr::F64) => {
                    f.b.f64(-(*v as f64));
                    ty
                }
                (ExprKind::Int(v), _) => {
                    // `-9223372036854775808` is a literal, not 0 - overflow.
                    f.b.i64((*v as i64).wrapping_neg());
                    self.check_range(f, ty);
                    ty
                }
                (_, Repr::F64) => {
                    self.expr(f, inner);
                    f.b.op(Op::F64Neg);
                    ty
                }
                _ => {
                    f.b.i64(0);
                    self.expr(f, inner);
                    self.arith(f, BinOp::Sub, ty, span);
                    ty
                }
            },
            UnOp::Not => {
                self.expr(f, inner);
                f.b.op(Op::I32Eqz);
                ty
            }
            UnOp::BitNot => {
                self.expr(f, inner);
                f.b.i64(-1);
                f.b.op(Op::I64Xor);
                self.wrap_range(f, ty);
                ty
            }
            // Async code runs to completion until V5 connects the host, and
            // comptime values are computed when used (docs/STUBS.md).
            UnOp::Await | UnOp::Comptime => self.expr(f, inner),
            UnOp::Try | UnOp::TryOpt | UnOp::TryForce => {
                self.not_yet(f, span);
                self.zero(f, ty);
                ty
            }
        }
    }

    /// Traps if the i64 on the stack does not fit the small integer type.
    fn check_range(&mut self, f: &mut Fx<'a>, ty: TyId) {
        let Some(p) = self.prim(ty) else { return };
        if width(p) == 64 {
            return;
        }
        let v = f.b.local(ValType::I64);
        f.b.tee(v);
        if matches!(p, Prim::Int8 | Prim::Int16 | Prim::Int32) {
            self.wrap_range(f, ty);
            f.b.get(v);
            f.b.op(Op::I64Ne);
        } else {
            f.b.i64((1i64 << width(p)) - 1);
            f.b.op(Op::I64GtU);
        }
        f.b.if_(|b| b.trap());
        f.b.get(v);
    }

    /// Keeps the low bits of the i64 on the stack, as `~` and `<<` do.
    fn wrap_range(&mut self, f: &mut Fx<'a>, ty: TyId) {
        match self.prim(ty) {
            Some(Prim::Int8) => f.b.op(Op::I64Extend8S),
            Some(Prim::Int16) => f.b.op(Op::I64Extend16S),
            Some(Prim::Int32) => f.b.op(Op::I64Extend32S),
            Some(p @ (Prim::UInt8 | Prim::UInt16 | Prim::UInt32)) => {
                f.b.i64((1i64 << width(p)) - 1);
                f.b.op(Op::I64And);
            }
            _ => {}
        }
    }

    /// Arithmetic on the two values of type `ty` on the stack.
    fn arith(&mut self, f: &mut Fx<'a>, op: BinOp, ty: TyId, span: Span) {
        match self.repr(ty) {
            Repr::F64 => {
                // `%` on floats is a type error (spec §4).
                f.b.op(match op {
                    BinOp::Add => Op::F64Add,
                    BinOp::Sub => Op::F64Sub,
                    BinOp::Mul => Op::F64Mul,
                    _ => Op::F64Div,
                });
                if self.prim(ty) == Some(Prim::Float32) {
                    f.b.op(Op::F32DemoteF64);
                    f.b.op(Op::F64PromoteF32);
                }
            }
            Repr::I64 if self.prim(ty) == Some(Prim::UInt64) => self.arith_u64(f, op),
            Repr::I64 => {
                match op {
                    BinOp::Add => f.b.call(self.rt.add_ovf),
                    BinOp::Sub => f.b.call(self.rt.sub_ovf),
                    BinOp::Mul => f.b.call(self.rt.mul_ovf),
                    // WebAssembly traps on division by zero and MIN / -1.
                    BinOp::Div => f.b.op(Op::I64DivS),
                    _ => f.b.op(Op::I64RemS),
                }
                self.check_range(f, ty);
            }
            Repr::Ptr if op == BinOp::Add && self.prim(ty) == Some(Prim::String) => {
                let acc = f.b.local(ValType::I32);
                let piece = f.b.local(ValType::I32);
                f.b.set(piece);
                f.b.set(acc);
                f.b.get(piece);
                self.concat_into(f, acc);
                f.b.get(acc);
            }
            _ => self.not_yet(f, span),
        }
    }

    /// UInt64 arithmetic: the values are the bits of a u64.
    fn arith_u64(&mut self, f: &mut Fx<'a>, op: BinOp) {
        let (x, y, r) = (
            f.b.local(ValType::I64),
            f.b.local(ValType::I64),
            f.b.local(ValType::I64),
        );
        f.b.set(y);
        f.b.set(x);
        let trap_if = |f: &mut Fx<'a>| f.b.if_(|b| b.trap());
        match op {
            BinOp::Add => {
                f.b.get(x);
                f.b.get(y);
                f.b.op(Op::I64Add);
                f.b.tee(r);
                f.b.get(x);
                f.b.op(Op::I64LtU);
                trap_if(f);
            }
            BinOp::Sub => {
                f.b.get(x);
                f.b.get(y);
                f.b.op(Op::I64LtU);
                trap_if(f);
                f.b.get(x);
                f.b.get(y);
                f.b.op(Op::I64Sub);
                f.b.set(r);
            }
            BinOp::Mul => {
                f.b.get(x);
                f.b.get(y);
                f.b.op(Op::I64Mul);
                f.b.set(r);
                // Overflowed if x != 0 and r / x != y.
                f.b.get(x);
                f.b.op(Op::I64Eqz);
                f.b.op(Op::I32Eqz);
                f.b.get(r);
                f.b.i64(1);
                f.b.get(x);
                f.b.get(x);
                f.b.op(Op::I64Eqz);
                f.b.emit(Instr::Select);
                f.b.op(Op::I64DivU);
                f.b.get(y);
                f.b.op(Op::I64Ne);
                f.b.op(Op::I32And);
                trap_if(f);
            }
            _ => {
                f.b.get(x);
                f.b.get(y);
                f.b.op(if op == BinOp::Div {
                    Op::I64DivU
                } else {
                    Op::I64RemU
                });
                f.b.set(r);
            }
        }
        f.b.get(r);
    }

    fn binary(
        &mut self,
        f: &mut Fx<'a>,
        op: BinOp,
        a: &'a Expr,
        b: &'a Expr,
        ty: TyId,
        span: Span,
    ) -> TyId {
        match op {
            BinOp::And | BinOp::Or => {
                self.expr(f, a);
                f.b.open();
                if op == BinOp::Or {
                    f.b.i32(1);
                } else {
                    self.expr(f, b);
                }
                let then = f.b.close();
                f.b.open();
                if op == BinOp::Or {
                    self.expr(f, b);
                } else {
                    f.b.i32(0);
                }
                let els = f.b.close();
                f.b.emit(Instr::If(BlockType::Value(ValType::I32), then, els));
                ty
            }
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
                for x in [a, b] {
                    let t = self.expr(f, x);
                    self.coerce(f, t, ty, x.span);
                }
                self.arith(f, op, ty, span);
                ty
            }
            BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor => {
                self.expr(f, a);
                self.expr(f, b);
                f.b.op(match op {
                    BinOp::BitAnd => Op::I64And,
                    BinOp::BitOr => Op::I64Or,
                    _ => Op::I64Xor,
                });
                ty
            }
            BinOp::Shl | BinOp::Shr => {
                // D25: a shift by a negative amount or by the width or more
                // traps; bits shifted out are dropped.
                let Some(p) = self.prim(ty) else {
                    self.not_yet(f, span);
                    return ty;
                };
                self.expr(f, a);
                self.expr(f, b);
                let n = f.b.local(ValType::I64);
                f.b.tee(n);
                f.b.i64(width(p));
                f.b.op(Op::I64GeU);
                f.b.if_(|b| b.trap());
                f.b.get(n);
                if op == BinOp::Shl {
                    f.b.op(Op::I64Shl);
                    self.wrap_range(f, ty);
                } else if p == Prim::UInt64 {
                    f.b.op(Op::I64ShrU);
                } else {
                    f.b.op(Op::I64ShrS);
                }
                ty
            }
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                let operand = self.type_at(f, a.span);
                let other = self.type_at(f, b.span);
                if self.optional_inner(operand).is_some() || self.optional_inner(other).is_some() {
                    self.not_yet(f, span);
                    f.b.i32(0);
                    return ty;
                }
                for x in [a, b] {
                    let t = self.expr(f, x);
                    self.coerce(f, t, operand, x.span);
                }
                self.compare(f, op, operand, span);
                ty
            }
            _ => {
                self.not_yet(f, span);
                self.zero(f, ty);
                ty
            }
        }
    }

    /// Compares the two values of type `t` on the stack, leaving a Bool.
    fn compare(&mut self, f: &mut Fx<'a>, op: BinOp, t: TyId, span: Span) {
        let pick = |ops: [Op; 6]| match op {
            BinOp::Eq => ops[0],
            BinOp::Ne => ops[1],
            BinOp::Lt => ops[2],
            BinOp::Le => ops[3],
            BinOp::Gt => ops[4],
            _ => ops[5],
        };
        match self.repr(t) {
            Repr::I64 if self.prim(t) == Some(Prim::UInt64) => f.b.op(pick([
                Op::I64Eq,
                Op::I64Ne,
                Op::I64LtU,
                Op::I64LeU,
                Op::I64GtU,
                Op::I64GeU,
            ])),
            Repr::I64 => f.b.op(pick([
                Op::I64Eq,
                Op::I64Ne,
                Op::I64LtS,
                Op::I64LeS,
                Op::I64GtS,
                Op::I64GeS,
            ])),
            Repr::F64 => f.b.op(pick([
                Op::F64Eq,
                Op::F64Ne,
                Op::F64Lt,
                Op::F64Le,
                Op::F64Gt,
                Op::F64Ge,
            ])),
            Repr::I32 => f.b.op(pick([
                Op::I32Eq,
                Op::I32Ne,
                Op::I32LtU,
                Op::I32LeU,
                Op::I32GtU,
                Op::I32GeU,
            ])),
            Repr::Ptr if self.prim(t) == Some(Prim::String) => {
                let (x, y) = (f.b.local(ValType::I32), f.b.local(ValType::I32));
                f.b.set(y);
                f.b.set(x);
                f.b.get(x);
                f.b.get(y);
                f.b.call(self.rt.str_cmp);
                for l in [x, y] {
                    f.b.get(l);
                    f.b.call(self.rt.release);
                }
                f.b.i32(0);
                f.b.op(pick([
                    Op::I32Eq,
                    Op::I32Ne,
                    Op::I32LtS,
                    Op::I32LeS,
                    Op::I32GtS,
                    Op::I32GeS,
                ]));
            }
            _ => {
                self.not_yet(f, span);
                f.b.drop_value();
                f.b.drop_value();
                f.b.i32(0);
            }
        }
    }

    /// `as` and `Int(x)` between number types; narrowing traps if the
    /// value does not fit (spec §4).
    fn convert(&mut self, f: &mut Fx<'a>, from: TyId, to: TyId, span: Span) {
        let (pf, pt) = (self.prim(from), self.prim(to));
        let trap_negative = |f: &mut Fx<'a>| {
            let v = f.b.local(ValType::I64);
            f.b.tee(v);
            f.b.i64(0);
            f.b.op(Op::I64LtS);
            f.b.if_(|b| b.trap());
            f.b.get(v);
        };
        match (self.repr(from), self.repr(to)) {
            (Repr::I64, Repr::I64) => {
                // Between the signed and the u64 world, negative bits trap.
                if (pf == Some(Prim::UInt64)) != (pt == Some(Prim::UInt64)) {
                    trap_negative(f);
                }
                self.check_range(f, to);
            }
            (Repr::F64, Repr::F64) => {
                if pt == Some(Prim::Float32) {
                    f.b.op(Op::F32DemoteF64);
                    f.b.op(Op::F64PromoteF32);
                }
            }
            (Repr::I64, Repr::F64) => {
                f.b.op(if pf == Some(Prim::UInt64) {
                    Op::F64ConvertI64U
                } else {
                    Op::F64ConvertI64S
                });
                if pt == Some(Prim::Float32) {
                    f.b.op(Op::F32DemoteF64);
                    f.b.op(Op::F64PromoteF32);
                }
            }
            (Repr::F64, Repr::I64) => {
                // Truncates toward zero; NaN and out-of-range trap. UInt64
                // values of 2^63 and above trap too (docs/STUBS.md).
                f.b.op(Op::I64TruncF64S);
                if pt == Some(Prim::UInt64) {
                    trap_negative(f);
                }
                self.check_range(f, to);
            }
            (Repr::I32, Repr::I64) => f.b.op(Op::I64ExtendI32U),
            _ if from == to => {}
            _ => self.not_yet(f, span),
        }
    }

    fn if_expr(
        &mut self,
        f: &mut Fx<'a>,
        conds: &'a [Cond],
        then: &'a Block,
        els: Option<&'a Expr>,
        ty: TyId,
    ) -> TyId {
        let repr = self.repr(ty);
        let want = (repr != Repr::Void).then_some(ty);
        let end = f.b.open();
        let fail = f.b.open();
        self.cond_tests(f, conds, fail);
        let then_never = self.block_value(f, then, want) == Types::NEVER;
        f.b.br(end);
        f.close_block(BlockType::Empty);
        let else_never = match els {
            Some(e) => {
                let t = self.expr(f, e);
                match want {
                    Some(w) => self.coerce(f, t, w, e.span),
                    None => self.discard(f, t),
                }
                t == Types::NEVER
            }
            None => {
                if let Some(w) = want {
                    self.zero(f, w);
                }
                false
            }
        };
        f.close_block(repr.block());
        if then_never && else_never {
            Types::NEVER
        } else {
            want.unwrap_or(Types::VOID)
        }
    }

    fn call(
        &mut self,
        f: &mut Fx<'a>,
        e: &'a Expr,
        callee: &'a Expr,
        args: &'a [Arg],
        trailing: Option<&'a Closure>,
    ) -> TyId {
        let res = self
            .env
            .resolved
            .get(&(f.file, e.span.start, e.span.end))
            .cloned();
        let ty = self.type_at(f, e.span);
        match res {
            Some(Res::Fn { id, subst }) => {
                let info = self.env.fn_info(id).cloned().expect("resolved function");
                if info.owner.is_some() || info.throws || trailing.is_some() {
                    self.not_yet(f, e.span);
                    self.zero(f, ty);
                    return ty;
                }
                let subst: HashMap<DeclId, TyId> = subst
                    .into_iter()
                    .map(|(k, v)| (k, self.concrete(v, &f.subst)))
                    .collect();
                let ret = self.concrete(info.ret, &subst);
                self.arguments(f, &info.params, info.file, &subst, args);
                if info.builtin {
                    self.builtin(f, &info.name, &info.params, &subst, callee.span);
                } else {
                    let fid = self.instance(id, subst);
                    f.b.call(fid);
                }
                if ret == Types::NEVER {
                    f.b.trap();
                }
                ret
            }
            Some(Res::Convert(to)) if args.len() == 1 => {
                let to = self.concrete(to, &f.subst);
                let from = self.expr(f, &args[0].value);
                if self.prim(from).is_some_and(Prim::is_number) && self.prim(to).is_some() {
                    self.convert(f, from, to, e.span);
                    to
                } else {
                    self.not_yet(f, e.span);
                    self.discard(f, from);
                    self.zero(f, ty);
                    ty
                }
            }
            _ => {
                self.not_yet(f, e.span);
                self.zero(f, ty);
                ty
            }
        }
    }

    /// Evaluates the arguments in parameter order, filling in defaults at
    /// the caller (D20).
    fn arguments(
        &mut self,
        f: &mut Fx<'a>,
        params: &[ParamInfo<'a>],
        file: FileId,
        subst: &HashMap<DeclId, TyId>,
        args: &'a [Arg],
    ) {
        let default = |this: &mut Self, f: &mut Fx<'a>, j: usize| {
            let pty = this.concrete(params[j].ty, subst);
            match params[j].default {
                Some(d) => {
                    let t = this.foreign(f, file, subst.clone(), d);
                    this.coerce(f, t, pty, d.span);
                }
                None => this.zero(f, pty),
            }
        };
        let mut next = 0;
        for arg in args {
            let at = match &arg.name {
                None => next,
                Some(label) => (next..params.len())
                    .find(|&i| params[i].name == label.name)
                    .unwrap_or(next),
            };
            for j in next..at {
                default(self, f, j);
            }
            let Some(p) = params.get(at) else { break };
            let pty = self.concrete(p.ty, subst);
            let t = self.expr(f, &arg.value);
            self.coerce(f, t, pty, arg.value.span);
            next = at + 1;
        }
        for j in next..params.len() {
            default(self, f, j);
        }
    }

    /// A library function the compiler implements; its arguments are on
    /// the stack.
    fn builtin(
        &mut self,
        f: &mut Fx<'a>,
        name: &str,
        params: &[ParamInfo<'a>],
        subst: &HashMap<DeclId, TyId>,
        span: Span,
    ) {
        match name {
            "print" => {
                let s = f.b.local(ValType::I32);
                f.b.tee(s);
                f.b.call(self.rt.print);
                f.b.get(s);
                f.b.call(self.rt.release);
            }
            _ => {
                self.not_yet(f, span);
                for p in params.iter().rev() {
                    let t = self.concrete(p.ty, subst);
                    self.discard(f, t);
                }
            }
        }
    }
}
