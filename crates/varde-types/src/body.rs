// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Checks function bodies, field initialisers, constants and view blocks.
//!
//! Checking is bidirectional: `expr` gets the type the context expects (if
//! any) and returns the type it found. Unknowns (`Ty::Var`) are solved by
//! unification, which is how closure parameters and generic arguments are
//! inferred (docs/spec.md §4).

use std::collections::HashMap;

use varde_syntax::{AssignOp, BinOp, Block, Diagnostic, Expr, ExprKind, Span, Stmt};

use crate::env::{Decl, Env, FileId, Kind};
use crate::expr::Found;
use crate::ty::{DeclId, FnTy, Prim, Ty, TyId, Types};

/// Types of expressions, by file and span. Code generation (V4) reads it.
pub type ExprTypes = HashMap<(FileId, usize, usize), TyId>;

#[derive(Debug, Clone, Copy)]
struct Local {
    ty: TyId,
    mutable: bool,
}

/// What the code being checked may do.
#[derive(Debug, Clone)]
pub struct Ctx {
    pub ret: TyId,
    pub is_async: bool,
    /// Blocking calls are allowed (a `blocking fn`, or service code).
    pub can_block: bool,
    /// Errors may escape (a `throws` function, or a `do` that catches all).
    pub can_throw: bool,
    /// Inside a `vis` block or a view builder: only views, no assignments.
    pub in_view: bool,
    /// The type `self` has, if any.
    pub self_ty: Option<TyId>,
    /// `self` may be changed (a `mut fn`, a class, app or service method).
    pub self_mut: bool,
    pub loops: u32,
    /// Set while checking a closure with no expected blocking colour: a
    /// blocking call then makes the closure blocking instead of an error.
    pub closure_blocks: Option<bool>,
    /// Inside a `defer` block, which may not leave the scope it runs in.
    pub in_defer: bool,
}

impl Ctx {
    pub fn plain(ret: TyId) -> Self {
        Ctx {
            ret,
            is_async: false,
            can_block: false,
            can_throw: false,
            in_view: false,
            self_ty: None,
            self_mut: false,
            loops: 0,
            closure_blocks: None,
            in_defer: false,
        }
    }
}

pub struct Body<'e, 'a> {
    pub env: &'e mut Env<'a>,
    pub table: &'e mut ExprTypes,
    scopes: Vec<Vec<(String, Local)>>,
    pub ctx: Ctx,
    vars: Vec<Option<TyId>>,
    /// The next call is the operand of `await` / inside `try`.
    pub(crate) awaited: bool,
    pub(crate) tries: u32,
    /// Generic parameters visible here (of the function and its type).
    pub generic_scope: Vec<DeclId>,
    /// Something inside the current `try` can throw.
    pub(crate) threw: bool,
    /// A name the last `bind` declared twice, reported by the caller that
    /// knows where it is written.
    pub(crate) pending_duplicate: Option<String>,
    /// The operand of a unary minus is being checked (for literal ranges).
    pub(crate) negating: bool,
    /// Generic bounds to check once a call's arguments are known.
    pub(crate) pending_bounds: Vec<(Vec<DeclId>, HashMap<DeclId, TyId>)>,
    /// Expressions recorded by this body, resolved when it is finished.
    recorded: Vec<(FileId, usize, usize)>,
    resolved_keys: Vec<(FileId, usize, usize)>,
}

impl<'e, 'a> Body<'e, 'a> {
    pub fn new(env: &'e mut Env<'a>, table: &'e mut ExprTypes, ctx: Ctx) -> Self {
        Body {
            env,
            table,
            scopes: vec![Vec::new()],
            ctx,
            vars: Vec::new(),
            awaited: false,
            tries: 0,
            generic_scope: Vec::new(),
            threw: false,
            pending_bounds: Vec::new(),
            pending_duplicate: None,
            negating: false,
            recorded: Vec::new(),
            resolved_keys: Vec::new(),
        }
    }

    // ----- errors -----

    pub(crate) fn error(&mut self, span: Span, message: impl Into<String>) {
        self.env.error(span, message);
    }

    pub(crate) fn show(&mut self, ty: TyId) -> String {
        let ty = self.resolve(ty);
        self.env.show(ty)
    }

    // ----- scopes -----

    /// Declares a name. Declaring it twice in the same block is an error
    /// (a new block, a closure or a `match` arm may reuse it).
    pub fn bind(&mut self, name: &str, ty: TyId, mutable: bool) {
        if name == "_" {
            return;
        }
        if self
            .scopes
            .last()
            .is_some_and(|s| s.iter().any(|(n, _)| n == name))
        {
            self.pending_duplicate = Some(name.to_string());
        }
        self.bind_again(name, ty, mutable);
    }

    pub(crate) fn report_duplicate(&mut self, span: Span) {
        if let Some(name) = self.pending_duplicate.take() {
            self.error(span, format!("'{name}' is already declared in this block"));
        }
    }

    /// Declares a name that may already exist in this block: the narrowed
    /// type of `x` after `x != nil`.
    pub(crate) fn bind_again(&mut self, name: &str, ty: TyId, mutable: bool) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.push((name.to_string(), Local { ty, mutable }));
        }
    }

    fn lookup(&self, name: &str) -> Option<Local> {
        self.scopes
            .iter()
            .rev()
            .flat_map(|s| s.iter().rev())
            .find(|(n, _)| n == name)
            .map(|(_, l)| *l)
    }

    pub(crate) fn lookup_local(&self, name: &str) -> Option<TyId> {
        self.lookup(name).map(|l| l.ty)
    }

    pub(crate) fn lookup_local_full(&self, name: &str) -> Option<(TyId, bool)> {
        self.lookup(name).map(|l| (l.ty, l.mutable))
    }

    pub(crate) fn local_names(&self) -> Vec<String> {
        self.scopes
            .iter()
            .flat_map(|s| s.iter().map(|(n, _)| n.clone()))
            .collect()
    }

    pub(crate) fn push_scope(&mut self) {
        self.scopes.push(Vec::new());
    }

    pub(crate) fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    fn scoped<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        self.scopes.push(Vec::new());
        let result = f(self);
        self.scopes.pop();
        result
    }

    /// Replaces every recorded expression type, and every type in a
    /// recorded resolution, by its final solution.
    pub fn finish(&mut self) {
        for key in std::mem::take(&mut self.resolved_keys) {
            let Some(res) = self.env.resolved.get(&key).cloned() else {
                continue;
            };
            let res = match res {
                crate::env::Res::Fn { id, subst } => {
                    let subst = subst
                        .into_iter()
                        .map(|(g, t)| (g, self.resolve(t)))
                        .collect();
                    crate::env::Res::Fn { id, subst }
                }
                crate::env::Res::Construct(t) => crate::env::Res::Construct(self.resolve(t)),
                crate::env::Res::Case { ty, index } => crate::env::Res::Case {
                    ty: self.resolve(ty),
                    index,
                },
                crate::env::Res::Convert(t) => crate::env::Res::Convert(self.resolve(t)),
                other => other,
            };
            self.env.resolved.insert(key, res);
        }
        for key in std::mem::take(&mut self.recorded) {
            if let Some(&t) = self.table.get(&key) {
                let r = self.resolve(t);
                self.table.insert(key, r);
            }
        }
    }

    pub(crate) fn resolution(&mut self, span: Span, res: crate::env::Res) {
        let key = (self.env.file, span.start, span.end);
        self.env.resolved.insert(key, res);
        self.resolved_keys.push(key);
    }

    pub(crate) fn record(&mut self, key: (FileId, usize, usize), ty: TyId) {
        self.table.insert(key, ty);
        self.recorded.push(key);
    }

    // ----- inference -----

    pub(crate) fn fresh(&mut self) -> TyId {
        self.vars.push(None);
        self.env.types.intern(Ty::Var(self.vars.len() as u32 - 1))
    }

    /// `ty` with every solved variable replaced by its solution.
    pub fn resolve(&mut self, ty: TyId) -> TyId {
        match self.env.types.get(ty).clone() {
            Ty::Var(v) => match self.vars.get(v as usize).copied().flatten() {
                Some(t) => self.resolve(t),
                None => ty,
            },
            Ty::Tuple(items) => {
                let items = items.iter().map(|t| self.resolve(*t)).collect();
                self.env.types.intern(Ty::Tuple(items))
            }
            Ty::Optional(t) => {
                let t = self.resolve(t);
                self.env.types.optional(t)
            }
            Ty::Array(t) => {
                let t = self.resolve(t);
                self.env.types.array(t)
            }
            Ty::Dict(k, v) => {
                let (k, v) = (self.resolve(k), self.resolve(v));
                self.env.types.intern(Ty::Dict(k, v))
            }
            Ty::Fn(f) => {
                let params = f.params.iter().map(|t| self.resolve(*t)).collect();
                let ret = self.resolve(f.ret);
                self.env.types.func(FnTy { params, ret, ..f })
            }
            Ty::Named(d, args) => {
                let args = args.iter().map(|t| self.resolve(*t)).collect();
                self.env.types.intern(Ty::Named(d, args))
            }
            Ty::Meta(t) => {
                let t = self.resolve(t);
                self.env.types.intern(Ty::Meta(t))
            }
            _ => ty,
        }
    }

    fn occurs(&mut self, v: u32, ty: TyId) -> bool {
        let ty = self.resolve(ty);
        match self.env.types.get(ty).clone() {
            Ty::Var(w) => v == w,
            Ty::Tuple(items) => items.iter().any(|t| self.occurs(v, *t)),
            Ty::Optional(t) | Ty::Array(t) | Ty::Meta(t) => self.occurs(v, t),
            Ty::Dict(k, w) => self.occurs(v, k) || self.occurs(v, w),
            Ty::Fn(f) => f.params.iter().any(|t| self.occurs(v, *t)) || self.occurs(v, f.ret),
            Ty::Named(_, args) => args.iter().any(|t| self.occurs(v, *t)),
            _ => false,
        }
    }

    /// Makes two types equal by solving variables. No conversions.
    pub fn unify(&mut self, a: TyId, b: TyId) -> bool {
        let (a, b) = (self.resolve(a), self.resolve(b));
        if a == b {
            return true;
        }
        let (ta, tb) = (self.env.types.get(a).clone(), self.env.types.get(b).clone());
        match (ta, tb) {
            (Ty::Error, _) | (_, Ty::Error) => true,
            (Ty::Var(v), _) => !self.occurs(v, b) && self.solve(v, b),
            (_, Ty::Var(v)) => !self.occurs(v, a) && self.solve(v, a),
            (Ty::Tuple(x), Ty::Tuple(y)) => {
                x.len() == y.len() && x.iter().zip(&y).all(|(p, q)| self.unify(*p, *q))
            }
            (Ty::Optional(x), Ty::Optional(y))
            | (Ty::Array(x), Ty::Array(y))
            | (Ty::Meta(x), Ty::Meta(y)) => self.unify(x, y),
            (Ty::Dict(k1, v1), Ty::Dict(k2, v2)) => self.unify(k1, k2) && self.unify(v1, v2),
            (Ty::Fn(f), Ty::Fn(g)) => {
                f.params.len() == g.params.len()
                    && f.is_async == g.is_async
                    && f.blocking == g.blocking
                    && f.throws == g.throws
                    && f.params
                        .iter()
                        .zip(&g.params)
                        .all(|(p, q)| self.unify(*p, *q))
                    && self.unify(f.ret, g.ret)
            }
            (Ty::Named(d, x), Ty::Named(e, y)) => {
                d == e && x.len() == y.len() && x.iter().zip(&y).all(|(p, q)| self.unify(*p, *q))
            }
            _ => false,
        }
    }

    fn solve(&mut self, v: u32, ty: TyId) -> bool {
        self.vars[v as usize] = Some(ty);
        true
    }

    /// Whether a value of type `actual` may be used where `expected` is
    /// wanted. Besides equality: `Never` fits anything, `T` fits `T?`, a
    /// type fits a protocol it conforms to, and a non-blocking, non-async,
    /// non-throwing function fits a function type that allows more.
    pub fn fits(&mut self, actual: TyId, expected: TyId) -> bool {
        let (a, e) = (self.resolve(actual), self.resolve(expected));
        if a == e || a == Types::NEVER || a == Types::ERROR || e == Types::ERROR {
            return true;
        }
        let (ta, te) = (self.env.types.get(a).clone(), self.env.types.get(e).clone());
        match (&ta, &te) {
            (Ty::Var(_), _) | (_, Ty::Var(_)) => self.unify(a, e),
            // A type name passed to `comptime` code (§13).
            (Ty::Meta(_), Ty::Named(d, _)) if self.env.known.get("Type") == Some(d) => true,
            (Ty::Optional(x), Ty::Optional(y)) => self.fits(*x, *y),
            (_, Ty::Optional(y)) => self.fits(a, *y),
            (Ty::Fn(f), Ty::Fn(g)) => {
                f.params.len() == g.params.len()
                    && (!f.is_async || g.is_async)
                    && (!f.blocking || g.blocking)
                    && (!f.throws || g.throws)
                    && f.params
                        .iter()
                        .zip(&g.params)
                        .all(|(p, q)| self.unify(*p, *q))
                    && self.fits(f.ret, g.ret)
            }
            (_, Ty::Named(p, args)) if args.is_empty() && self.is_protocol(*p) => {
                self.conforms(a, *p) || self.unify(a, e)
            }
            (Ty::Tuple(x), Ty::Tuple(y)) => {
                x.len() == y.len()
                    && x.clone()
                        .iter()
                        .zip(y.clone().iter())
                        .all(|(p, q)| self.fits(*p, *q))
            }
            // `[Int]` is not `[Int?]` or `[Form]`: a list is stored as it is.
            // A list literal is checked element by element instead.
            (Ty::Array(x), Ty::Array(y)) => {
                let (x, y) = (*x, *y);
                self.unify(x, y)
            }
            _ => self.unify(a, e),
        }
    }

    /// `fits`, or an error saying what was found and what was wanted.
    pub fn expect(&mut self, actual: TyId, expected: TyId, span: Span) -> TyId {
        if !self.fits(actual, expected) {
            let (a, e) = (self.show(actual), self.show(expected));
            let mut d = Diagnostic::new(span, format!("expected '{e}', found '{a}'"));
            if let Some(hint) = self.conversion_hint(actual, expected) {
                d = d.suggest(
                    Span {
                        start: span.end,
                        end: span.end,
                    },
                    hint,
                );
            }
            self.env.error_with(d);
            return Types::ERROR;
        }
        expected
    }

    pub(crate) fn conversion_hint(&mut self, actual: TyId, expected: TyId) -> Option<&'static str> {
        let (a, e) = (self.resolve(actual), self.resolve(expected));
        match (self.env.types.get(a), self.env.types.get(e)) {
            (Ty::Optional(x), _) if *x == e => Some("!"),
            (Ty::Prim(p), Ty::Prim(q)) if p.is_number() && q.is_number() => match q {
                Prim::Float => Some(".somFloat()"),
                Prim::Int => Some(".somInt()"),
                _ => None,
            },
            _ => None,
        }
    }

    fn is_protocol(&self, d: DeclId) -> bool {
        self.env
            .ty_info(d)
            .is_some_and(|t| t.kind == Kind::Protocol)
    }

    /// Whether `ty` conforms to protocol `p`, directly, through an
    /// extension, through a protocol it conforms to, or through the bounds
    /// of a generic parameter.
    pub fn conforms(&mut self, ty: TyId, p: DeclId) -> bool {
        let ty = self.resolve(ty);
        if self.env.types.get(ty) == &Ty::Error {
            return true;
        }
        let direct: Vec<TyId> = match self.env.types.get(ty).clone() {
            Ty::Param(g) => match self.env.decl(g) {
                Decl::Generic { bounds, .. } => bounds.clone(),
                _ => vec![],
            },
            Ty::Tuple(_)
            | Ty::Fn(_)
            | Ty::Var(_)
            | Ty::Void
            | Ty::Never
            | Ty::Meta(_)
            | Ty::Error => vec![],
            _ => match self.env.decl_of(ty) {
                Some((d, _)) if d == p => return true,
                Some((d, _)) => {
                    let info = self.env.ty_info(d);
                    // Components are views by definition.
                    if info.is_some_and(|t| t.kind == Kind::Component)
                        && self.env.known.get("Visning") == Some(&p)
                    {
                        return true;
                    }
                    info.map(|t| t.conforms.clone()).unwrap_or_default()
                }
                None => vec![],
            },
        };
        // Optionals, arrays and dictionaries of text are text, and optionals,
        // arrays and tuples of things that compare are comparable (D158).
        if self.env.known.get("Tekstbar") == Some(&p) || self.env.known.get("Equatable") == Some(&p)
        {
            match self.env.types.get(ty).clone() {
                Ty::Optional(t) | Ty::Array(t) => return self.conforms(t, p),
                Ty::Tuple(items) => return items.iter().all(|t| self.conforms(*t, p)),
                _ => {}
            }
        }
        // Optionals and tuples of keys are keys; arrays are not (D160).
        if self.env.known.get("Hashable") == Some(&p) {
            match self.env.types.get(ty).clone() {
                Ty::Optional(t) => return self.conforms(t, p),
                Ty::Tuple(items) => return items.iter().all(|t| self.conforms(*t, p)),
                _ => {}
            }
        }
        direct
            .into_iter()
            .any(|c| match self.env.types.get(c).clone() {
                Ty::Named(d, _) if d == p => true,
                Ty::Named(d, _) => self.protocol_extends(d, p),
                _ => false,
            })
    }

    fn protocol_extends(&mut self, q: DeclId, p: DeclId) -> bool {
        // Iterative with a visited list: protocol cycles are reported as
        // errors, but must not hang the checker first.
        let mut stack = vec![q];
        let mut seen = Vec::new();
        while let Some(d) = stack.pop() {
            if seen.contains(&d) {
                continue;
            }
            seen.push(d);
            for c in self
                .env
                .ty_info(d)
                .map(|t| t.conforms.clone())
                .unwrap_or_default()
            {
                if let Ty::Named(e, _) = self.env.types.get(c).clone() {
                    if e == p {
                        return true;
                    }
                    stack.push(e);
                }
            }
        }
        false
    }

    // ----- blocks and statements -----

    /// Checks a block and returns its value: the last statement, if it is
    /// an expression, otherwise `()`.
    pub fn block(&mut self, b: &Block, expected: Option<TyId>) -> TyId {
        self.scoped(|this| this.block_inner(b, expected))
    }

    fn block_inner(&mut self, b: &Block, expected: Option<TyId>) -> TyId {
        let mut value = Types::VOID;
        let mut diverged = false;
        let last = b.stmts.len().saturating_sub(1);
        for (i, s) in b.stmts.iter().enumerate() {
            let is_last = i == last;
            let ty = match s {
                Stmt::Expr(e) if is_last && !self.ctx.in_view => self.expr(e, expected),
                _ => self.stmt(s),
            };
            if ty == Types::NEVER {
                diverged = true;
            }
            value = if is_last && matches!(s, Stmt::Expr(_)) && !self.ctx.in_view {
                ty
            } else {
                Types::VOID
            };
        }
        if diverged && value == Types::VOID {
            Types::NEVER
        } else {
            value
        }
    }

    /// Returns `Never` for statements that never finish.
    fn stmt(&mut self, s: &Stmt) -> TyId {
        match s {
            Stmt::Let {
                mutable,
                pattern,
                ty,
                init,
            } => {
                let declared = ty.as_ref().map(|t| {
                    let scope = self.generic_scope.clone();
                    self.env.resolve_type(t, &scope)
                });
                let value = match (init, declared) {
                    (Some(e), Some(d)) => {
                        let t = self.expr(e, Some(d));
                        self.expect(t, d, e.span)
                    }
                    (Some(e), None) => self.expr(e, None),
                    (None, Some(d)) => d,
                    (None, None) => {
                        self.error(
                            pattern.span,
                            "a 'let' or 'var' without a value needs a type",
                        );
                        Types::ERROR
                    }
                };
                let value = self.resolve(value);
                if value == Types::VOID && init.is_some() {
                    self.error(pattern.span, "this expression has no value to store");
                }
                // `let a = []` or `let a = nil`: nothing says what it holds.
                if self.env.types.has_vars(value) {
                    self.error(
                        pattern.span,
                        "cannot tell the type of this value; write it: let name: Type = ...",
                    );
                }
                self.pattern(pattern, value, *mutable, false);
                Types::VOID
            }
            Stmt::Return(value, span) => {
                if self.ctx.in_defer {
                    self.error(
                        *span,
                        "a 'defer' block cannot 'return'; it runs while the scope is being left",
                    );
                }
                let ret = self.ctx.ret;
                match value {
                    Some(e) => {
                        let t = self.expr(e, Some(ret));
                        self.expect(t, ret, e.span);
                    }
                    None => {
                        if !self.fits(Types::VOID, ret) {
                            let r = self.show(ret);
                            self.error(
                                *span,
                                format!("this function must return a value of type '{r}'"),
                            );
                        }
                    }
                }
                Types::NEVER
            }
            Stmt::Break(span) | Stmt::Continue(span) => {
                if self.ctx.loops == 0 {
                    let message = if self.ctx.in_defer {
                        "a 'defer' block cannot 'break' or 'continue' out of its scope"
                    } else {
                        "'break' and 'continue' can only be used inside a loop"
                    };
                    self.error(*span, message);
                }
                Types::NEVER
            }
            Stmt::Throw(e) => {
                let t = self.expr(e, None);
                self.require_error_type(t, e.span);
                if !self.ctx.can_throw {
                    self.error(e.span, "'throw' needs a function marked 'throws' or a surrounding 'do' with 'catch'");
                }
                Types::NEVER
            }
            Stmt::While { conds, body } => {
                self.scoped(|this| {
                    this.conds(conds);
                    this.ctx.loops += 1;
                    this.block(body, None);
                    this.ctx.loops -= 1;
                });
                Types::VOID
            }
            Stmt::For { pattern, seq, body } => {
                let s = self.expr(seq, None);
                let element = self.element_type(s, seq.span);
                self.scoped(|this| {
                    this.pattern(pattern, element, false, false);
                    this.ctx.loops += 1;
                    this.block(body, None);
                    this.ctx.loops -= 1;
                });
                Types::VOID
            }
            Stmt::Guard { conds, body } => {
                // The bindings of a guard stay in scope after it: they go
                // into the current scope, and the 'else' must leave it.
                self.conds(conds);
                let t = self.block(body, None);
                if t != Types::NEVER {
                    self.error(body.span, "the 'else' of a 'guard' must leave the scope (return, throw, break or continue)");
                }
                Types::VOID
            }
            Stmt::Defer(b) => {
                // It runs while the scope is being left: it cannot leave
                // it again, nor throw out of it.
                let saved = (self.ctx.in_defer, self.ctx.loops, self.ctx.can_throw);
                self.ctx.in_defer = true;
                self.ctx.loops = 0;
                self.ctx.can_throw = false;
                self.block(b, None);
                (self.ctx.in_defer, self.ctx.loops, self.ctx.can_throw) = saved;
                Types::VOID
            }
            Stmt::Assign { target, op, value } => {
                self.assign(target, *op, value);
                Types::VOID
            }
            Stmt::Expr(e) => {
                let t = self.expr(e, None);
                if self.ctx.in_view {
                    self.view_child(t, e.span);
                }
                t
            }
        }
    }

    fn view_child(&mut self, t: TyId, span: Span) {
        let t = self.resolve(t);
        if t == Types::VOID || t == Types::NEVER || t == Types::ERROR {
            return;
        }
        if let Some(&visning) = self.env.known.get("Visning")
            && !self.conforms(t, visning)
        {
            let shown = self.show(t);
            self.error(
                span,
                format!("a 'vis' block can only contain views; this is '{shown}'"),
            );
        }
    }

    fn require_error_type(&mut self, t: TyId, span: Span) {
        if let Some(&e) = self.env.known.get("Error")
            && !self.conforms(t, e)
        {
            let shown = self.show(t);
            self.error(
                span,
                format!("'{shown}' cannot be thrown; error types must conform to 'Error'"),
            );
        }
    }

    /// The arguments of each way `s` conforms to the protocol `p`
    /// (`Sequence<Int>` gives `[Int]`), as seen from `s`: a user type or a
    /// generic parameter by its declared conformances, an array, dictionary,
    /// string or range as a `Sequence` of its element (D162).
    pub fn conformance_args(&mut self, s: TyId, p: DeclId) -> Vec<Vec<TyId>> {
        let seq = self.env.known.get("Sequence").copied();
        let (conforms, map): (Vec<TyId>, HashMap<DeclId, TyId>) =
            match self.env.types.get(s).clone() {
                Ty::Param(g) => match self.env.decl(g) {
                    Decl::Generic { bounds, .. } => (bounds.clone(), HashMap::new()),
                    _ => return vec![],
                },
                Ty::Array(e) if Some(p) == seq => return vec![vec![e]],
                Ty::Dict(k, v) if Some(p) == seq => {
                    return vec![vec![self.env.types.tuple(vec![k, v])]];
                }
                Ty::Prim(Prim::String) if Some(p) == seq => {
                    return vec![vec![Types::prim(Prim::Char)]];
                }
                Ty::Named(d, args) if Some(&d) == self.env.known.get("Range") && Some(p) == seq => {
                    return vec![vec![args[0]]];
                }
                Ty::Named(d, args) => {
                    let Some(info) = self.env.ty_info(d) else {
                        return vec![];
                    };
                    let map = info.generics.iter().copied().zip(args).collect();
                    (info.conforms.clone(), map)
                }
                _ => return vec![],
            };
        let mut found = vec![];
        for c in conforms {
            if let Ty::Named(q, pargs) = self.env.types.get(c).clone()
                && q == p
            {
                found.push(
                    pargs
                        .iter()
                        .map(|a| self.env.types.subst(*a, &map))
                        .collect(),
                );
            }
        }
        found
    }

    /// The element of a user type or a generic parameter that conforms to
    /// `Sequence<Element>` (D162).
    fn sequence_element(&mut self, s: TyId) -> Option<TyId> {
        let seq = *self.env.known.get("Sequence")?;
        self.conformance_args(s, seq)
            .into_iter()
            .find(|a| a.len() == 1)
            .map(|a| a[0])
    }

    fn element_type(&mut self, s: TyId, span: Span) -> TyId {
        let s = self.resolve(s);
        match self.env.types.get(s).clone() {
            Ty::Error => Types::ERROR,
            Ty::Array(e) => e,
            Ty::Dict(k, v) => self.env.types.tuple(vec![k, v]),
            Ty::Prim(Prim::String) => Types::prim(Prim::Char),
            Ty::Named(d, args) if Some(&d) == self.env.known.get("Range") => args[0],
            _ if let Some(e) = self.sequence_element(s) => e,
            _ => {
                let shown = self.show(s);
                self.error(
                    span,
                    format!("'{shown}' cannot be used in a 'for' loop; it is not a sequence"),
                );
                Types::ERROR
            }
        }
    }

    fn assign(&mut self, target: &Expr, op: AssignOp, value: &Expr) {
        if self.ctx.in_view {
            self.error(target.span, "a 'vis' block cannot change state; do it in an event closure such as Knapp(\"...\") { ... }");
        }
        let t = self.expr(target, None);
        self.check_mutable(target);
        let v = self.expr(value, Some(t));
        match op {
            AssignOp::Set => {
                self.expect(v, t, value.span);
            }
            _ => {
                let bin = match op {
                    AssignOp::Add => BinOp::Add,
                    AssignOp::Sub => BinOp::Sub,
                    AssignOp::Mul => BinOp::Mul,
                    AssignOp::Div => BinOp::Div,
                    _ => BinOp::Rem,
                };
                let r = self.arith(bin, t, v, value.span);
                self.expect(r, t, value.span);
            }
        }
    }

    /// Reports an assignment to something that cannot change.
    pub(crate) fn check_mutable(&mut self, target: &Expr) {
        match &target.kind {
            ExprKind::Ident(name) => {
                if let Some(l) = self.lookup(name) {
                    if !l.mutable {
                        let d = Diagnostic::new(
                            target.span,
                            format!(
                                "'{name}' is a 'let' constant and cannot be changed; declare it with 'var'"
                            ),
                        );
                        self.env.error_with(d);
                    }
                } else if let Some(Found::Field { mutable, .. }) = self.self_member(name) {
                    if !mutable {
                        self.error(
                            target.span,
                            format!("field '{name}' is a 'let' and cannot be changed"),
                        );
                    } else if !self.ctx.self_mut {
                        self.error(
                            target.span,
                            format!("'{name}' cannot be changed here; mark the method 'mut fn'"),
                        );
                    }
                }
            }
            ExprKind::Member(base, name) => {
                let bt = self.type_of(base);
                let is_class = self.is_reference(bt);
                if let Some(Found::Field { mutable: false, .. }) = self.member(bt, &name.name) {
                    self.error(
                        name.span,
                        format!("field '{}' is a 'let' and cannot be changed", name.name),
                    );
                } else if !is_class {
                    self.check_mutable(base);
                }
            }
            ExprKind::Index(base, _) => self.check_mutable(base),
            ExprKind::SelfRef => {
                if !self.ctx.self_mut {
                    self.error(
                        target.span,
                        "'self' cannot be changed here; mark the method 'mut fn'",
                    );
                }
            }
            ExprKind::Paren(e) => self.check_mutable(e),
            _ => self.error(target.span, "this cannot be assigned to"),
        }
    }

    pub(crate) fn is_reference(&mut self, t: TyId) -> bool {
        let t = self.resolve(t);
        match self.env.decl_of(t) {
            Some((d, _)) => self.env.ty_info(d).is_some_and(|i| {
                matches!(
                    i.kind,
                    Kind::Class | Kind::Handle | Kind::App | Kind::Service
                )
            }),
            None => false,
        }
    }

    fn type_of(&mut self, e: &Expr) -> TyId {
        let key = (self.env.file, e.span.start, e.span.end);
        self.table.get(&key).copied().unwrap_or(Types::ERROR)
    }
}
