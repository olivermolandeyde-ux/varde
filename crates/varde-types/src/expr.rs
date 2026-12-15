// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Expressions, calls, members, closures and patterns.

use std::collections::HashMap;

use varde_syntax::{
    Arg, BinOp, Closure, Cond, Diagnostic, Expr, ExprKind, Pattern, PatternKind, Span, StrPart,
    UnOp,
};

use crate::body::{Body, Ctx};
use crate::env::Res;
use crate::env::{Decl, Kind};
use crate::ty::{DeclId, FnTy, Prim, Ty, TyId, Types};

/// A member found on a type.
pub(crate) enum Found {
    Field {
        ty: TyId,
        mutable: bool,
    },
    Method {
        id: DeclId,
        subst: HashMap<DeclId, TyId>,
    },
    Const(DeclId),
}

/// Something that can be called, after generic arguments are instantiated.
struct Callable {
    target: Res,
    name: String,
    params: Vec<(Option<String>, TyId, bool)>,
    ret: TyId,
    is_async: bool,
    blocking: bool,
    throws: bool,
}

const INNHOLD: &str = "Innhold";

impl Body<'_, '_> {
    /// Checks an expression and records its type.
    pub fn expr(&mut self, e: &Expr, expected: Option<TyId>) -> TyId {
        let ty = self.expr_inner(e, expected);
        let key = (self.env.file, e.span.start, e.span.end);
        self.record(key, ty);
        ty
    }

    fn expr_inner(&mut self, e: &Expr, expected: Option<TyId>) -> TyId {
        let want = expected.map(|t| self.resolve(t));
        match &e.kind {
            ExprKind::Error => Types::ERROR,
            ExprKind::Int(value) => {
                let t = match want.map(|t| self.env.types.get(t).clone()) {
                    Some(Ty::Prim(p)) if p.is_number() => want.unwrap_or(Types::prim(Prim::Int)),
                    Some(Ty::Optional(t)) if matches!(self.env.types.get(t), Ty::Prim(p) if p.is_number()) => {
                        t
                    }
                    _ => Types::prim(Prim::Int),
                };
                if let Ty::Prim(p) = self.env.types.get(t).clone()
                    && !literal_fits(*value, p, self.negating)
                {
                    let sign = if self.negating { "-" } else { "" };
                    self.error(
                        e.span,
                        format!("the number {sign}{value} does not fit in '{}'", p.name()),
                    );
                }
                t
            }
            ExprKind::Float(_) => match want.map(|t| self.env.types.get(t).clone()) {
                Some(Ty::Prim(Prim::Float32)) => Types::prim(Prim::Float32),
                _ => Types::prim(Prim::Float),
            },
            ExprKind::Str(parts) => {
                for part in parts {
                    if let StrPart::Expr(inner) = part {
                        let t = self.expr(inner, None);
                        self.require_text(t, inner.span);
                    }
                }
                Types::prim(Prim::String)
            }
            ExprKind::Bool(_) => Types::prim(Prim::Bool),
            ExprKind::Nil => match want.map(|t| self.env.types.get(t).clone()) {
                Some(Ty::Optional(_)) => want.unwrap_or(Types::ERROR),
                _ => {
                    let v = self.fresh();
                    self.env.types.optional(v)
                }
            },
            ExprKind::SelfRef => match self.ctx.self_ty {
                Some(t) => t,
                None => {
                    self.error(
                        e.span,
                        "'self' can only be used inside the methods of a type",
                    );
                    Types::ERROR
                }
            },
            ExprKind::Ident(name) => self.ident(name, e.span),
            ExprKind::Paren(inner) => self.expr(inner, expected),
            ExprKind::Tuple(items) => {
                let wanted: Vec<Option<TyId>> = match want.map(|t| self.env.types.get(t).clone()) {
                    Some(Ty::Tuple(ts)) if ts.len() == items.len() => {
                        ts.into_iter().map(Some).collect()
                    }
                    _ => vec![None; items.len()],
                };
                let types = items
                    .iter()
                    .zip(wanted)
                    .map(|(i, w)| self.expr(i, w))
                    .collect();
                self.env.types.tuple(types)
            }
            ExprKind::Array(items) => {
                let elem = match want.map(|t| self.env.types.get(t).clone()) {
                    Some(Ty::Array(t)) => t,
                    _ => self.fresh(),
                };
                for item in items {
                    let t = self.expr(item, Some(elem));
                    self.element(t, elem, item.span);
                }
                self.env.types.array(elem)
            }
            ExprKind::Dict(pairs) => {
                let (k, v) = match want.map(|t| self.env.types.get(t).clone()) {
                    Some(Ty::Dict(k, v)) => (k, v),
                    _ => (self.fresh(), self.fresh()),
                };
                for (key, value) in pairs {
                    let kt = self.expr(key, Some(k));
                    self.element(kt, k, key.span);
                    let vt = self.expr(value, Some(v));
                    self.element(vt, v, value.span);
                }
                if let Some(&h) = self.env.known.get("Hashable")
                    && !matches!(self.resolve(k), r if matches!(self.env.types.get(r), Ty::Var(_)))
                    && !self.conforms(k, h)
                {
                    let shown = self.show(k);
                    self.error(
                        e.span,
                        format!(
                            "'{shown}' cannot be a dictionary key; keys must conform to 'Hashable'"
                        ),
                    );
                }
                self.env.types.intern(Ty::Dict(k, v))
            }
            ExprKind::ImplicitMember(name) => {
                self.implicit_member(&name.name, name.span, want, None)
            }
            ExprKind::Unary(op, inner) => self.unary(*op, inner, expected, e.span),
            ExprKind::Binary(op, a, b) => self.binary(*op, a, b, expected, e.span),
            ExprKind::Cast { expr, ty, optional } => {
                let from = self.expr(expr, None);
                let scope = self.generic_scope.clone();
                let to = self.env.resolve_type(ty, &scope);
                self.cast(from, to, *optional, e.span)
            }
            ExprKind::Is(inner, ty) => {
                let from = self.expr(inner, None);
                let scope = self.generic_scope.clone();
                let to = self.env.resolve_type(ty, &scope);
                let rf = self.resolve(from);
                if !self.is_protocol_value(rf)
                    && !self.fits(from, to)
                    && rf != Types::ERROR
                    && to != Types::ERROR
                {
                    let (x, y) = (self.show(rf), self.show(to));
                    self.error(e.span, format!("a '{x}' can never be a '{y}'; 'as?' and 'is' test protocol values and numbers"));
                }
                Types::prim(Prim::Bool)
            }
            ExprKind::Call {
                callee,
                args,
                trailing,
            } => self.call(callee, args, trailing.as_deref(), want, e.span),
            ExprKind::Index(base, index) => {
                let b = self.expr(base, None);
                let b = self.resolve(b);
                match self.env.types.get(b).clone() {
                    Ty::Array(t) => {
                        let i = self.expr(index, Some(Types::prim(Prim::Int)));
                        self.expect(i, Types::prim(Prim::Int), index.span);
                        t
                    }
                    Ty::Dict(k, v) => {
                        let i = self.expr(index, Some(k));
                        self.expect(i, k, index.span);
                        self.env.types.optional(v)
                    }
                    Ty::Error => Types::ERROR,
                    _ => {
                        self.expr(index, None);
                        let shown = self.show(b);
                        self.error(e.span, format!("'{shown}' cannot be indexed with [...]"));
                        Types::ERROR
                    }
                }
            }
            ExprKind::Member(base, name) => self.member_expr(base, &name.name, name.span, false),
            ExprKind::OptMember(base, name) => self.member_expr(base, &name.name, name.span, true),
            ExprKind::Force(inner) => {
                let t = self.expr(inner, None);
                let t = self.resolve(t);
                match self.env.types.get(t).clone() {
                    Ty::Optional(v) => v,
                    Ty::Error => Types::ERROR,
                    _ => {
                        let shown = self.show(t);
                        let d = Diagnostic::new(
                            e.span,
                            format!("'!' is only for optional values; this is '{shown}'"),
                        );
                        let at = Span {
                            start: e.span.end - 1,
                            end: e.span.end,
                        };
                        self.env.error_with(d.suggest(at, ""));
                        t
                    }
                }
            }
            ExprKind::If { conds, then, els } => {
                self.if_expr(conds, then, els.as_deref(), expected)
            }
            ExprKind::Block(b) => self.block(b, expected),
            ExprKind::Match { subject, arms } => self.match_expr(subject, arms, expected, e.span),
            ExprKind::Do { body, catches } => self.do_expr(body, catches, expected),
            ExprKind::Closure(c) => self.closure(c, want),
        }
    }

    fn element(&mut self, actual: TyId, element: TyId, span: Span) {
        if !self.fits(actual, element) {
            let (a, w) = (self.show(actual), self.show(element));
            self.error(
                span,
                format!("all elements must have the same type: expected '{w}', found '{a}'"),
            );
        }
    }

    /// Any value can be shown in "\(...)" (§2), except nothing and functions.
    fn require_text(&mut self, t: TyId, span: Span) {
        let t = self.resolve(t);
        if t == Types::VOID || matches!(self.env.types.get(t), Ty::Fn(_)) {
            let shown = self.show(t);
            self.error(span, format!("'{shown}' cannot be shown as text"));
        }
    }

    // ----- names -----

    fn ident(&mut self, name: &str, span: Span) -> TyId {
        if let Some(l) = self.lookup_local(name) {
            return l;
        }
        if let Some(found) = self.self_member(name) {
            return self.found_type(found, span, name);
        }
        match self.env.globals.get(name).copied() {
            Some(id) => match self.env.decl(id).clone() {
                Decl::Fn(f) => {
                    let subst = self.instantiate(&f.generics);
                    let mut pairs: Vec<(DeclId, TyId)> =
                        subst.iter().map(|(k, v)| (*k, *v)).collect();
                    pairs.sort();
                    self.resolution(span, Res::Fn { id, subst: pairs });
                    let params: Vec<TyId> = f
                        .params
                        .iter()
                        .map(|p| self.env.types.subst(p.ty, &subst))
                        .collect();
                    let ret = self.env.types.subst(f.ret, &subst);
                    self.env.types.func(FnTy {
                        params,
                        ret,
                        is_async: f.is_async,
                        blocking: f.blocking,
                        throws: f.throws,
                    })
                }
                Decl::Type(t) => {
                    let args = t.generics.iter().map(|_| self.fresh()).collect();
                    let ty = self.env.types.intern(Ty::Named(id, args));
                    self.env.types.intern(Ty::Meta(ty))
                }
                Decl::Const(c) => match c.ty {
                    Some(t) => t,
                    None => {
                        self.error(span, format!("the value of '{name}' is not known here: it depends on itself or comes later; give it a type: const {name}: Type = ..."));
                        Types::ERROR
                    }
                },
                Decl::Generic { .. } => Types::ERROR,
            },
            None => {
                if let Some(p) = Prim::ALL.iter().find(|p| p.name() == name) {
                    return self.env.types.intern(Ty::Meta(Types::prim(*p)));
                }
                if self.env.modules.iter().any(|m| m == name) {
                    self.error(
                        span,
                        format!("'{name}' is a module; use a name from it, like {name}.Navn"),
                    );
                    return Types::ERROR;
                }
                let locals: Vec<String> = self.local_names();
                let hint = locals
                    .iter()
                    .filter_map(|n| crate::near(name, n).map(|d| (d, n)))
                    .min()
                    .map(|(_, n)| n.clone())
                    .or_else(|| self.env.closest(name, |_| true));
                let mut message = format!("unknown name '{name}'");
                if let Some(h) = &hint {
                    message.push_str(&format!("; did you mean '{h}'?"));
                }
                let mut d = Diagnostic::new(span, message);
                if let Some(h) = hint {
                    d = d.suggest(span, h);
                }
                self.env.error_with(d);
                Types::ERROR
            }
        }
    }

    pub(crate) fn instantiate(&mut self, generics: &[DeclId]) -> HashMap<DeclId, TyId> {
        generics.iter().map(|g| (*g, self.fresh())).collect()
    }

    fn found_type(&mut self, found: Found, span: Span, name: &str) -> TyId {
        match found {
            Found::Field { ty, .. } => ty,
            Found::Const(id) => match self.env.decl(id) {
                Decl::Const(c) => c.ty.unwrap_or(Types::ERROR),
                _ => Types::ERROR,
            },
            Found::Method { id, subst } => {
                let Some(f) = self.env.fn_info(id).cloned() else {
                    return Types::ERROR;
                };
                let mut subst = subst;
                subst.extend(self.instantiate(&f.generics));
                let ret = self.env.types.subst(f.ret, &subst);
                if f.property {
                    // Reading a property runs it: the same rules as a call.
                    let mut pairs: Vec<(DeclId, TyId)> =
                        subst.iter().map(|(k, v)| (*k, *v)).collect();
                    pairs.sort();
                    self.resolution(span, Res::Fn { id, subst: pairs });
                    let c = Callable {
                        target: Res::Value,
                        name: name.to_string(),
                        params: vec![],
                        ret,
                        is_async: f.is_async,
                        blocking: f.blocking,
                        throws: f.throws,
                    };
                    let awaited = std::mem::take(&mut self.awaited);
                    self.effects(&c, awaited, span.start, span);
                    return ret;
                }
                if f.message {
                    self.error(
                        span,
                        format!("'{name}' is a message; call it: await {name}(...)"),
                    );
                }
                let params = f
                    .params
                    .iter()
                    .map(|p| self.env.types.subst(p.ty, &subst))
                    .collect();
                self.env.types.func(FnTy {
                    params,
                    ret,
                    is_async: f.is_async,
                    blocking: f.blocking,
                    throws: f.throws,
                })
            }
        }
    }

    /// A field, method or constant of `self`, found without writing `self.`.
    pub(crate) fn self_member(&mut self, name: &str) -> Option<Found> {
        let self_ty = self.ctx.self_ty?;
        self.member(self_ty, name)
    }

    /// Looks `name` up on a value of type `ty`.
    pub(crate) fn member(&mut self, ty: TyId, name: &str) -> Option<Found> {
        self.member_seen(ty, name, &mut Vec::new())
    }

    /// `member`, remembering the declarations already searched, so a cycle
    /// of protocols (an error reported elsewhere) cannot loop forever.
    fn member_seen(&mut self, ty: TyId, name: &str, seen: &mut Vec<DeclId>) -> Option<Found> {
        let ty = self.resolve(ty);
        if let Ty::Param(g) = self.env.types.get(ty).clone() {
            let bounds = match self.env.decl(g) {
                Decl::Generic { bounds, .. } => bounds.clone(),
                _ => vec![],
            };
            return bounds
                .into_iter()
                .find_map(|b| self.member_seen(b, name, seen));
        }
        let (decl, args) = self.env.decl_of(ty)?;
        if seen.contains(&decl) {
            return None;
        }
        seen.push(decl);
        let info = self.env.ty_info(decl)?.clone();
        let subst: HashMap<DeclId, TyId> = info
            .generics
            .iter()
            .copied()
            .zip(args.iter().copied())
            .collect();
        if let Some(f) = info.fields.iter().find(|f| f.name == name) {
            let ty = self.env.types.subst(f.ty, &subst);
            return Some(Found::Field {
                ty,
                mutable: f.mutable,
            });
        }
        if let Some((_, t, _)) = info.uses.iter().find(|(n, _, _)| n == name) {
            return Some(Found::Field {
                ty: *t,
                mutable: false,
            });
        }
        if let Some(&id) = info.members.get(name) {
            // A method of `extend [Int]` does not exist on `[String]`.
            if let Some(r) = self.env.fn_info(id).and_then(|f| f.receiver)
                && !self.unify(ty, r)
            {
                return None;
            }
            return Some(match self.env.decl(id) {
                Decl::Const(_) => Found::Const(id),
                _ => Found::Method { id, subst },
            });
        }
        // Default methods from protocols the type conforms to.
        for c in info.conforms {
            let c = self.env.types.subst(c, &subst);
            if let Some(found) = self.member_seen(c, name, seen) {
                return Some(found);
            }
        }
        None
    }

    fn member_expr(&mut self, base: &Expr, name: &str, span: Span, optional: bool) -> TyId {
        // `former.areal` where `former` is an imported module.
        if let ExprKind::Ident(m) = &base.kind
            && self.lookup_local(m).is_none()
            && self.env.modules.contains(m)
        {
            return self.ident(name, span);
        }
        let b = self.expr(base, None);
        let b = self.resolve(b);
        let (recv, wrap) = match (self.env.types.get(b).clone(), optional) {
            (Ty::Optional(t), true) => (t, true),
            // `s?.n.antall`: the chain after `?.` stays optional as a whole.
            (Ty::Optional(t), false) if in_chain(base) => (t, true),
            (Ty::Error, _) => return Types::ERROR,
            (_, true) => {
                let shown = self.show(b);
                self.error(
                    span,
                    format!("'?.' is only for optional values; this is '{shown}', use '.'"),
                );
                (b, false)
            }
            (Ty::Optional(_), false) => {
                let shown = self.show(b);
                let d = Diagnostic::new(
                    span,
                    format!("this value is optional ('{shown}'); use '?.' or unwrap it first"),
                );
                let dot = Span {
                    start: span.start - 1,
                    end: span.start - 1,
                };
                self.env.error_with(d.suggest(dot, "?"));
                return Types::ERROR;
            }
            _ => (b, false),
        };
        let t = self.value_member(recv, name, span);
        if wrap { self.optional_of(t) } else { t }
    }

    /// `T?` but never `T??`, as optional chaining flattens.
    fn optional_of(&mut self, t: TyId) -> TyId {
        let t = self.resolve(t);
        match self.env.types.get(t) {
            Ty::Optional(_) | Ty::Error => t,
            _ => self.env.types.optional(t),
        }
    }

    fn value_member(&mut self, recv: TyId, name: &str, span: Span) -> TyId {
        let recv = self.resolve(recv);
        match self.env.types.get(recv).clone() {
            Ty::Meta(t) => return self.static_member(t, name, span, None),
            Ty::Tuple(items) => {
                if let Ok(i) = name.parse::<usize>() {
                    if let Some(t) = items.get(i) {
                        return *t;
                    }
                    self.error(
                        span,
                        format!(
                            "this tuple has {} items; '.{name}' does not exist",
                            items.len()
                        ),
                    );
                    return Types::ERROR;
                }
            }
            _ => {}
        }
        match self.member(recv, name) {
            Some(found) => {
                if self.sealed(recv, &found, name, span) {
                    return Types::ERROR;
                }
                self.found_type(found, span, name)
            }
            None => {
                self.no_member(recv, name, span);
                Types::ERROR
            }
        }
    }

    /// Only messages reach a service from outside (§10). Its fields and
    /// plain functions are private: they run as service code (they may
    /// block), so letting app code call them would let it block too.
    fn sealed(&mut self, recv: TyId, found: &Found, name: &str, span: Span) -> bool {
        let Some((decl, _)) = self.env.decl_of(recv) else {
            return false;
        };
        if self
            .env
            .ty_info(decl)
            .is_none_or(|t| t.kind != Kind::Service)
        {
            return false;
        }
        let inside = self
            .ctx
            .self_ty
            .and_then(|t| self.env.decl_of(t))
            .is_some_and(|(d, _)| d == decl);
        let message = matches!(found, Found::Method { id, .. } if self.env.fn_info(*id).is_some_and(|f| f.message));
        if inside || message {
            return false;
        }
        let service = self.env.name_of(decl);
        self.error(span, format!("'{name}' is private to the service '{service}'; from outside, only its messages can be used"));
        true
    }

    fn no_member(&mut self, recv: TyId, name: &str, span: Span) {
        let shown = self.show(recv);
        let names = self.member_names(recv);
        let hint = names
            .iter()
            .filter_map(|n| crate::near(name, n).map(|d| (d, n)))
            .min()
            .map(|(_, n)| n.clone());
        let mut message = format!("'{shown}' has no member '{name}'");
        if let Some(h) = &hint {
            message.push_str(&format!("; did you mean '{h}'?"));
        }
        let mut d = Diagnostic::new(span, message);
        if let Some(h) = hint {
            d = d.suggest(span, h);
        }
        self.env.error_with(d);
    }

    fn member_names(&mut self, ty: TyId) -> Vec<String> {
        match self
            .env
            .decl_of(ty)
            .and_then(|(d, _)| self.env.ty_info(d).cloned())
        {
            Some(info) => info
                .fields
                .iter()
                .map(|f| f.name.clone())
                .chain(info.members.keys().cloned())
                .collect(),
            None => vec![],
        }
    }

    /// `Type.name`: a case without fields, a static function, a constant.
    fn static_member(&mut self, t: TyId, name: &str, span: Span, call: Option<()>) -> TyId {
        let _ = call;
        let Some((decl, args)) = self.env.decl_of(t) else {
            let shown = self.show(t);
            self.error(span, format!("'{shown}' has no static member '{name}'"));
            return Types::ERROR;
        };
        let info = self.env.ty_info(decl).cloned();
        if let Some(info) = &info {
            if let Some(case) = info.cases.iter().find(|c| c.name == name) {
                if case.fields.is_empty() {
                    return t;
                }
                // A case with fields used without arguments is a function.
                let subst: HashMap<DeclId, TyId> =
                    info.generics.iter().copied().zip(args).collect();
                let params = case
                    .fields
                    .iter()
                    .map(|(_, ty)| self.env.types.subst(*ty, &subst))
                    .collect();
                return self.env.types.func(FnTy {
                    params,
                    ret: t,
                    is_async: false,
                    blocking: false,
                    throws: false,
                });
            }
            if let Some(&id) = info.members.get(name) {
                match self.env.decl(id).clone() {
                    Decl::Const(c) => return c.ty.unwrap_or(Types::ERROR),
                    Decl::Fn(f) if f.is_static => {
                        let subst: HashMap<DeclId, TyId> =
                            info.generics.iter().copied().zip(args).collect();
                        return self.found_type(Found::Method { id, subst }, span, name);
                    }
                    Decl::Fn(_) => {
                        self.error(
                            span,
                            format!("'{name}' is not static; call it on a value of the type"),
                        );
                        return Types::ERROR;
                    }
                    _ => {}
                }
            }
            if info.kind == Kind::Handle {
                self.capability_error(&info.name.clone(), span);
                return Types::ERROR;
            }
        }
        let shown = self.show(t);
        self.error(span, format!("'{shown}' has no static member '{name}'"));
        Types::ERROR
    }

    fn capability_error(&mut self, handle: &str, span: Span) {
        self.error(
            span,
            format!("'{handle}' is a capability handle and cannot be created or reached from a type name; ask for it with 'uses' or take it as a parameter"),
        );
    }

    /// `.name` with the type taken from context.
    fn implicit_member(
        &mut self,
        name: &str,
        span: Span,
        want: Option<TyId>,
        call: Option<()>,
    ) -> TyId {
        let Some(want) = want else {
            self.error(
                span,
                format!("cannot tell which type '.{name}' belongs to; write the type name first"),
            );
            return Types::ERROR;
        };
        let target = match self.env.types.get(want).clone() {
            Ty::Optional(t) if !matches!(name, "some" | "none") => t,
            _ => want,
        };
        if matches!(self.env.types.get(target), Ty::Var(_) | Ty::Error) {
            if !matches!(self.env.types.get(target), Ty::Error) {
                self.error(
                    span,
                    format!(
                        "cannot tell which type '.{name}' belongs to; write the type name first"
                    ),
                );
            }
            return Types::ERROR;
        }
        self.static_member(target, name, span, call)
    }

    // ----- operators -----

    fn unary(&mut self, op: UnOp, inner: &Expr, expected: Option<TyId>, span: Span) -> TyId {
        match op {
            UnOp::Neg => {
                self.negating = matches!(inner.kind, ExprKind::Int(_));
                let t = self.expr(inner, expected);
                self.negating = false;
                self.numeric(t, inner.span);
                let r = self.resolve(t);
                if let Ty::Prim(p) = self.env.types.get(r).clone()
                    && p.is_integer()
                    && p.name().starts_with('U')
                {
                    self.error(span, format!("'{}' cannot be negative", p.name()));
                }
                t
            }
            UnOp::BitNot => {
                let t = self.expr(inner, expected);
                let r = self.resolve(t);
                if !matches!(self.env.types.get(r), Ty::Prim(p) if p.is_integer())
                    && r != Types::ERROR
                {
                    let shown = self.show(r);
                    self.error(inner.span, format!("'~' needs an integer, found '{shown}'"));
                }
                t
            }
            UnOp::Not => {
                let t = self.expr(inner, Some(Types::prim(Prim::Bool)));
                self.expect(t, Types::prim(Prim::Bool), inner.span);
                Types::prim(Prim::Bool)
            }
            UnOp::Await => {
                if !self.ctx.is_async {
                    let d = Diagnostic::new(
                        span,
                        "'await' can only be used in an async function, a message handler or an event closure",
                    );
                    self.env.error_with(d);
                }
                self.awaited = true;
                let t = self.expr(inner, expected);
                if std::mem::take(&mut self.awaited) {
                    self.error(
                        span,
                        "there is nothing to await here; 'await' is for calls to async functions",
                    );
                }
                t
            }
            UnOp::Try | UnOp::TryOpt | UnOp::TryForce => {
                // A `try` inside `try?`/`try!` is covered by the outer one.
                if op == UnOp::Try && !self.ctx.can_throw && self.tries == 0 {
                    self.error(span, "'try' needs a function marked 'throws' or a surrounding 'do' with 'catch'; or use 'try?'");
                }
                self.tries += 1;
                let threw_before = std::mem::replace(&mut self.threw, false);
                let inner_expected = match (op, expected) {
                    (UnOp::TryOpt, Some(e)) => match self.env.types.get(e).clone() {
                        Ty::Optional(t) => Some(t),
                        _ => Some(e),
                    },
                    _ => expected,
                };
                let t = self.expr(inner, inner_expected);
                self.tries -= 1;
                if !std::mem::replace(&mut self.threw, threw_before) {
                    self.error(span, "nothing here can throw; remove 'try'");
                }
                if op == UnOp::TryOpt {
                    self.optional_of(t)
                } else {
                    t
                }
            }
            UnOp::Comptime => {
                let t = self.expr(inner, expected);
                self.comptime_pure(inner);
                t
            }
        }
    }

    fn numeric(&mut self, t: TyId, span: Span) {
        let r = self.resolve(t);
        if r != Types::ERROR && !matches!(self.env.types.get(r), Ty::Prim(p) if p.is_number()) {
            let shown = self.show(r);
            self.error(span, format!("expected a number, found '{shown}'"));
        }
    }

    pub(crate) fn arith(&mut self, op: BinOp, a: TyId, b: TyId, span: Span) -> TyId {
        let (ra, rb) = (self.resolve(a), self.resolve(b));
        if ra == Types::ERROR || rb == Types::ERROR {
            return Types::ERROR;
        }
        let string = Types::prim(Prim::String);
        if op == BinOp::Add && ra == string && rb == string {
            return string;
        }
        if let Ty::Prim(p) = self.env.types.get(ra).clone()
            && p.is_number()
        {
            if ra == rb {
                if op == BinOp::Rem && p.is_float() {
                    self.error(
                        span,
                        "'%' needs integers; for floats use a library function",
                    );
                }
                return ra;
            }
            let (x, y) = (self.show(ra), self.show(rb));
            let mut d = Diagnostic::new(
                span,
                format!("cannot mix '{x}' and '{y}' in arithmetic; convert one of them"),
            );
            if let Some(hint) = self.conversion_hint(rb, ra) {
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
        let (x, y) = (self.show(ra), self.show(rb));
        if op == BinOp::Add {
            self.error(span, format!("cannot add '{x}' and '{y}'"));
        } else {
            self.error(span, format!("cannot do arithmetic on '{x}' and '{y}'"));
        }
        Types::ERROR
    }

    fn binary(
        &mut self,
        op: BinOp,
        a: &Expr,
        b: &Expr,
        expected: Option<TyId>,
        span: Span,
    ) -> TyId {
        let bool_ty = Types::prim(Prim::Bool);
        match op {
            BinOp::And | BinOp::Or => {
                let ta = self.expr(a, Some(bool_ty));
                self.expect(ta, bool_ty, a.span);
                let tb = self.expr(b, Some(bool_ty));
                self.expect(tb, bool_ty, b.span);
                bool_ty
            }
            BinOp::Coalesce => {
                let ta = self.expr(a, None);
                let ra = self.resolve(ta);
                let inner = match self.env.types.get(ra).clone() {
                    Ty::Optional(t) => t,
                    Ty::Error => return Types::ERROR,
                    _ => {
                        let shown = self.show(ra);
                        self.error(
                            a.span,
                            format!("'??' needs an optional value on the left; this is '{shown}'"),
                        );
                        ra
                    }
                };
                let tb = self.expr(b, Some(inner));
                let rb = self.resolve(tb);
                // `a ?? b` where b is optional too stays optional.
                if matches!(self.env.types.get(rb), Ty::Optional(_)) && self.fits(rb, ra) {
                    return ra;
                }
                self.expect(tb, inner, b.span);
                inner
            }
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                let ta = self.expr(a, None);
                let tb = self.expr(b, Some(ta));
                if !self.fits(tb, ta) && !self.fits(ta, tb) {
                    let (x, y) = (self.show(ta), self.show(tb));
                    self.error(span, format!("cannot compare '{x}' with '{y}'"));
                    return bool_ty;
                }
                // `x == nil` only asks whether there is a value: any type.
                if matches!(op, BinOp::Eq | BinOp::Ne)
                    && (matches!(a.kind, ExprKind::Nil) || matches!(b.kind, ExprKind::Nil))
                {
                    return bool_ty;
                }
                let needed = if matches!(op, BinOp::Eq | BinOp::Ne) {
                    "Equatable"
                } else {
                    "Comparable"
                };
                let ra = self.resolve(ta);
                let subject = match self.env.types.get(ra).clone() {
                    Ty::Optional(t) if matches!(op, BinOp::Eq | BinOp::Ne) => t,
                    _ => ra,
                };
                // Enums without data compare by case.
                let simple_enum = self
                    .env
                    .decl_of(subject)
                    .and_then(|(d, _)| self.env.ty_info(d).cloned())
                    .is_some_and(|i| {
                        i.kind == Kind::Enum && i.cases.iter().all(|c| c.fields.is_empty())
                    });
                let unknown = matches!(self.env.types.get(subject), Ty::Var(_) | Ty::Error);
                if let Some(&p) = self.env.known.get(needed)
                    && !unknown
                    && !(simple_enum && needed == "Equatable")
                    && !self.conforms(subject, p)
                {
                    let shown = self.show(subject);
                    self.error(span, format!("'{shown}' cannot be compared with this operator; it does not conform to '{needed}'"));
                }
                bool_ty
            }
            BinOp::RangeExcl | BinOp::RangeIncl => {
                let ta = self.expr(a, None);
                let tb = self.expr(b, Some(ta));
                self.expect(tb, ta, b.span);
                let r = self.resolve(ta);
                if r != Types::ERROR
                    && !matches!(self.env.types.get(r), Ty::Prim(p) if p.is_integer())
                {
                    let shown = self.show(r);
                    self.error(span, format!("a range needs integers, found '{shown}'"));
                }
                match self.env.known.get("Range").copied() {
                    Some(range) => self.env.types.intern(Ty::Named(range, vec![ta])),
                    None => Types::ERROR,
                }
            }
            BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor | BinOp::Shl | BinOp::Shr => {
                let ta = self.expr(a, expected);
                let tb = self.expr(b, Some(ta));
                let r = self.resolve(ta);
                if r != Types::ERROR
                    && !matches!(self.env.types.get(r), Ty::Prim(p) if p.is_integer())
                {
                    let shown = self.show(r);
                    self.error(
                        span,
                        format!("bit operators need integers, found '{shown}'"),
                    );
                    return Types::ERROR;
                }
                if !matches!(op, BinOp::Shl | BinOp::Shr) {
                    self.expect(tb, ta, b.span);
                } else {
                    // The amount may be any integer type, but an integer.
                    let rb = self.resolve(tb);
                    if rb != Types::ERROR
                        && !matches!(self.env.types.get(rb), Ty::Prim(p) if p.is_integer())
                    {
                        let shown = self.show(rb);
                        self.error(
                            b.span,
                            format!("bit operators need integers, found '{shown}'"),
                        );
                    }
                }
                ta
            }
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
                let ta = self.expr(a, expected);
                let tb = self.expr(b, Some(ta));
                // `1 + x` where x is Float: the literal takes x's type.
                let ta =
                    if matches!(a.kind, ExprKind::Int(_)) && !matches!(b.kind, ExprKind::Int(_)) {
                        let rb = self.resolve(tb);
                        if matches!(self.env.types.get(rb), Ty::Prim(p) if p.is_number()) {
                            // Again with the new type: records it for code
                            // generation and checks that the number fits.
                            self.expr(a, Some(rb))
                        } else {
                            ta
                        }
                    } else {
                        ta
                    };
                self.arith(op, ta, tb, span)
            }
        }
    }

    fn cast(&mut self, from: TyId, to: TyId, optional: bool, span: Span) -> TyId {
        let (rf, rt) = (self.resolve(from), self.resolve(to));
        let numbers = matches!((self.env.types.get(rf), self.env.types.get(rt)), (Ty::Prim(p), Ty::Prim(q)) if p.is_number() && q.is_number());
        if optional {
            // `as?` asks at run time, so it only makes sense where the answer
            // can differ: from a protocol value, or between numbers. Between
            // anything else it could launder a type: `blocking () -> ()`
            // into `() -> ()`, or a number into a `Clock`.
            if !numbers && !self.is_protocol_value(rf) && !self.fits(from, to) {
                let (x, y) = (self.show(rf), self.show(rt));
                self.error(span, format!("a '{x}' can never be a '{y}'; 'as?' and 'is' test protocol values and numbers"));
                return Types::ERROR;
            }
            return self.env.types.optional(to);
        }
        if !numbers && !self.fits(from, to) {
            let (x, y) = (self.show(rf), self.show(rt));
            let d = Diagnostic::new(
                span,
                format!(
                    "'{x}' cannot be converted to '{y}' with 'as'; use 'as?' to test at run time"
                ),
            );
            self.env.error_with(d);
            return Types::ERROR;
        }
        to
    }

    /// A value whose static type is a protocol (`Error` included): its real
    /// type is only known at run time.
    fn is_protocol_value(&mut self, t: TyId) -> bool {
        let t = self.resolve(t);
        let inner = match self.env.types.get(t).clone() {
            Ty::Optional(x) => self.resolve(x),
            _ => t,
        };
        match self.env.types.get(inner).clone() {
            Ty::Named(d, _) => self
                .env
                .ty_info(d)
                .is_some_and(|i| i.kind == crate::env::Kind::Protocol),
            Ty::Error => true,
            _ => false,
        }
    }

    /// `comptime` may only run code that cannot touch the world (§13).
    pub(crate) fn comptime_pure(&mut self, e: &Expr) {
        // Nothing in the expression may be a handle (`comptime h(klokke)`).
        let mut subs = Vec::new();
        visit_exprs(e, &mut |x| subs.push((x.span.start, x.span.end)));
        for (start, end) in subs {
            if let Some(&t) = self.table.get(&(self.env.file, start, end))
                && self.mentions_handle(t, &mut Vec::new())
            {
                self.error(
                    Span { start, end },
                    "'comptime' code cannot use capability handles",
                );
                return;
            }
        }
        let mut callees: Vec<(String, Span)> = Vec::new();
        visit_exprs(e, &mut |x| {
            if let ExprKind::Call { callee, .. } = &x.kind {
                match &callee.kind {
                    ExprKind::Ident(n) => callees.push((n.clone(), callee.span)),
                    ExprKind::Member(_, n) => callees.push((n.name.clone(), n.span)),
                    _ => {}
                }
            }
        });
        let mut seen = Vec::new();
        for (name, span) in callees {
            if name == "print" || name == "spawn" {
                self.error(span, "'comptime' code cannot print or start tasks");
                return;
            }
            if self.impure_name(&name, &mut seen) {
                self.error(span, format!("'comptime' code cannot call '{name}': it prints, starts tasks, uses a handle, or may block or wait"));
                return;
            }
        }
    }

    /// Whether some user function called `name` (a global, or any method
    /// with that name, to be safe) can affect the world.
    fn impure_name(&mut self, name: &str, seen: &mut Vec<DeclId>) -> bool {
        let ids: Vec<DeclId> = (0..self.env.decls.len() as u32)
            .map(DeclId)
            .filter(|id| {
                self.env
                    .fn_info(*id)
                    .is_some_and(|f| f.name == name && f.file != crate::env::STD)
            })
            .collect();
        ids.into_iter().any(|id| self.impure_fn(id, seen))
    }

    fn impure_fn(&mut self, id: DeclId, seen: &mut Vec<DeclId>) -> bool {
        if seen.contains(&id) {
            return false;
        }
        seen.push(id);
        let Some(f) = self.env.fn_info(id).cloned() else {
            return false;
        };
        if f.is_async || f.blocking || f.message {
            return true;
        }
        let types: Vec<TyId> = f.params.iter().map(|p| p.ty).chain([f.ret]).collect();
        if types
            .into_iter()
            .any(|t| self.mentions_handle(t, &mut Vec::new()))
        {
            return true;
        }
        let Some(body) = f.body else { return false };
        let mut callees = Vec::new();
        for stmt in &body.stmts {
            visit_stmt(stmt, &mut |x| {
                if let ExprKind::Call { callee, .. } = &x.kind {
                    match &callee.kind {
                        ExprKind::Ident(n) => callees.push(n.clone()),
                        ExprKind::Member(_, n) => callees.push(n.name.clone()),
                        _ => {}
                    }
                }
            });
        }
        callees
            .into_iter()
            .any(|n| n == "print" || n == "spawn" || self.impure_name(&n, seen))
    }

    /// A handle type, or a value type that carries one somewhere inside.
    pub(crate) fn mentions_handle(&mut self, ty: TyId, seen: &mut Vec<TyId>) -> bool {
        let ty = self.resolve(ty);
        if seen.contains(&ty) {
            return false;
        }
        seen.push(ty);
        match self.env.types.get(ty).clone() {
            Ty::Optional(t) | Ty::Array(t) | Ty::Meta(t) => self.mentions_handle(t, seen),
            Ty::Dict(k, v) => self.mentions_handle(k, seen) || self.mentions_handle(v, seen),
            Ty::Tuple(items) => items.into_iter().any(|t| self.mentions_handle(t, seen)),
            Ty::Fn(f) => f
                .params
                .into_iter()
                .chain([f.ret])
                .any(|t| self.mentions_handle(t, seen)),
            Ty::Named(d, args) => {
                let Some(info) = self.env.ty_info(d).cloned() else {
                    return false;
                };
                if matches!(info.kind, Kind::Handle | Kind::Service) {
                    return true;
                }
                let subst: HashMap<DeclId, TyId> = info
                    .generics
                    .iter()
                    .copied()
                    .zip(args.iter().copied())
                    .collect();
                let inner: Vec<TyId> = info
                    .fields
                    .iter()
                    .map(|f| f.ty)
                    .chain(info.uses.iter().map(|u| u.1))
                    .chain(
                        info.cases
                            .iter()
                            .flat_map(|c| c.fields.iter().map(|(_, t)| *t)),
                    )
                    .collect();
                inner.into_iter().any(|t| {
                    let t = self.env.types.subst(t, &subst);
                    self.mentions_handle(t, seen)
                })
            }
            _ => false,
        }
    }

    // ----- calls -----

    fn call(
        &mut self,
        callee: &Expr,
        args: &[Arg],
        trailing: Option<&Closure>,
        want: Option<TyId>,
        span: Span,
    ) -> TyId {
        let awaited = std::mem::take(&mut self.awaited);
        let bounds_mark = self.pending_bounds.len();
        let callable = match self.callable(callee, args, want) {
            Some(c) => c,
            None => {
                // The callee is already an error; do not also complain that
                // the surrounding `try` or `await` has nothing to do.
                self.threw = true;
                for a in args {
                    self.expr(&a.value, None);
                }
                if let Some(c) = trailing {
                    self.closure(c, None);
                }
                return Types::ERROR;
            }
        };
        let ret = callable.ret;
        self.resolution(span, callable.target.clone());
        // The expected type picks generic arguments first, so a mistake is
        // reported where it is made: `let s: Stabel<Int> = Stabel()`. An
        // expected `()` (a statement) says nothing about the result.
        if let Some(w) = want.filter(|w| *w != Types::VOID) {
            let r = self.resolve(ret);
            if self.env.types.has_vars(r) {
                self.fits(ret, w);
            }
        }
        self.arguments(&callable, args, trailing, span);
        self.effects(&callable, awaited, callee.span.start, span);
        let pending: Vec<_> = self.pending_bounds.drain(bounds_mark..).collect();
        for (generics, subst) in pending {
            self.check_bounds(&generics, &subst, span);
            // A type parameter nothing decided: `id(nil)`, or `f()` with an unused `T`.
            for g in &generics {
                let Some(&t) = subst.get(g) else { continue };
                let t = self.resolve(t);
                if self.env.types.has_vars(t) {
                    let (g_name, f_name) = (self.env.name_of(*g), callable.name.clone());
                    self.error(span, format!("cannot tell what '{g_name}' is in this call to '{f_name}'; give it more to go on, such as a type on the variable"));
                    break;
                }
            }
        }
        self.resolve(ret)
    }

    fn effects(&mut self, c: &Callable, awaited: bool, start: usize, span: Span) {
        if c.is_async && !awaited {
            let message = format!("'{}' is async, so the call must be awaited", c.name);
            let d = Diagnostic::new(span, message).suggest(Span { start, end: start }, "await ");
            self.env.error_with(d);
        }
        if !c.is_async && awaited {
            self.awaited = true;
        }
        if c.throws {
            self.threw = true;
            if self.tries == 0 {
                let message = format!(
                    "'{}' can throw, so the call must be marked with 'try'",
                    c.name
                );
                let d = Diagnostic::new(span, message).suggest(Span { start, end: start }, "try ");
                self.env.error_with(d);
            }
        }
        // Inside a closure, a blocking call makes the closure itself blocking,
        // even where blocking is allowed: otherwise a closure made in
        // service code could be passed on as an ordinary function.
        if c.blocking && self.ctx.closure_blocks.is_some() {
            self.ctx.closure_blocks = Some(true);
        } else if c.blocking && !self.ctx.can_block {
            match self.ctx.closure_blocks {
                Some(_) => self.ctx.closure_blocks = Some(true),
                None => {
                    let message = format!(
                        "'{}' may block, so it can only be called from a 'blocking fn' or from service code; use an async variant, or move the work into a 'tjeneste'",
                        c.name
                    );
                    self.error(span, message);
                }
            }
        }
    }

    /// Works out what `callee(...)` calls.
    fn callable(&mut self, callee: &Expr, args: &[Arg], want: Option<TyId>) -> Option<Callable> {
        match &callee.kind {
            ExprKind::Ident(name)
                if self.lookup_local(name).is_none() && self.self_member(name).is_none() =>
            {
                match self.env.globals.get(name).copied() {
                    Some(id) => match self.env.decl(id).clone() {
                        Decl::Fn(_) => Some(self.fn_callable(id, HashMap::new())),
                        Decl::Type(_)
                            if Prim::ALL
                                .iter()
                                .any(|p| self.env.known.get(p.name()) == Some(&id)) =>
                        {
                            let p = Prim::ALL
                                .iter()
                                .find(|p| self.env.known.get(p.name()) == Some(&id))
                                .copied()?;
                            self.conversion(Types::prim(p), args, callee.span)
                        }
                        Decl::Type(_) => {
                            let args_t: Vec<TyId> = match self.env.ty_info(id) {
                                Some(t) => t.generics.clone(),
                                None => vec![],
                            }
                            .iter()
                            .map(|_| self.fresh())
                            .collect();
                            let ty = self.env.types.intern(Ty::Named(id, args_t));
                            self.table
                                .insert((self.env.file, callee.span.start, callee.span.end), ty);
                            self.constructor(ty, callee.span)
                        }
                        _ => self.value_callable(callee, name),
                    },
                    None => {
                        if let Some(p) = Prim::ALL.iter().find(|p| p.name() == name) {
                            return self.conversion(Types::prim(*p), args, callee.span);
                        }
                        self.value_callable(callee, name)
                    }
                }
            }
            ExprKind::Ident(name) => {
                if self.lookup_local(name).is_none()
                    && let Some(Found::Method { id, subst }) = self.self_member(name)
                {
                    return Some(self.fn_callable(id, subst));
                }
                self.value_callable(callee, name)
            }
            ExprKind::ImplicitMember(name) => {
                let Some(w) = want else {
                    self.error(
                        name.span,
                        format!(
                            "cannot tell which type '.{}' belongs to; write the type name first",
                            name.name
                        ),
                    );
                    return None;
                };
                let target = match self.env.types.get(w).clone() {
                    Ty::Optional(t) if !matches!(name.name.as_str(), "some" | "none") => t,
                    _ => w,
                };
                self.static_callable(target, &name.name, name.span)
            }
            ExprKind::Member(base, name) | ExprKind::OptMember(base, name) => {
                let optional = matches!(callee.kind, ExprKind::OptMember(..));
                if let ExprKind::Ident(m) = &base.kind
                    && self.lookup_local(m).is_none()
                    && self.env.modules.contains(m)
                {
                    let as_ident = Expr {
                        kind: ExprKind::Ident(name.name.clone()),
                        span: name.span,
                    };
                    return self.callable(&as_ident, args, want);
                }
                let b = self.expr(base, None);
                let b = self.resolve(b);
                let mut chained = false;
                let recv = match (self.env.types.get(b).clone(), optional) {
                    (Ty::Optional(t), true) => t,
                    (Ty::Optional(t), false) if in_chain(base) => {
                        chained = true;
                        t
                    }
                    (Ty::Error, _) => return None,
                    (Ty::Optional(_), false) => {
                        let d = Diagnostic::new(
                            name.span,
                            "this value is optional; use '?.' or unwrap it first",
                        );
                        let dot = Span {
                            start: name.span.start - 1,
                            end: name.span.start - 1,
                        };
                        self.env.error_with(d.suggest(dot, "?"));
                        return None;
                    }
                    _ => b,
                };
                if let Ty::Meta(t) = self.env.types.get(recv).clone() {
                    return self.static_callable(t, &name.name, name.span);
                }
                let found = self.member(recv, &name.name);
                if let Some(f) = &found
                    && self.sealed(recv, f, &name.name, name.span)
                {
                    return None;
                }
                // A `mut fn` changes its receiver, so the receiver must be a `var`.
                if let Some(Found::Method { id, .. }) = &found
                    && self.env.fn_info(*id).is_some_and(|f| f.mutating)
                    && !self.is_reference(recv)
                {
                    self.check_mutable(base);
                }
                let mut c = match found {
                    Some(Found::Method { id, .. })
                        if self.env.fn_info(id).is_some_and(|f| f.is_static) =>
                    {
                        let shown = self.show(recv);
                        let message = format!(
                            "'{}' is static; call it on the type: {shown}.{}()",
                            name.name, name.name
                        );
                        self.error(name.span, message);
                        return None;
                    }
                    Some(Found::Method { id, subst }) => {
                        let mut c = self.fn_callable(id, subst);
                        // A message to a service: always async and throwing (D15).
                        if self.env.fn_info(id).is_some_and(|f| f.message) {
                            c.is_async = true;
                            c.throws = true;
                        }
                        c
                    }
                    Some(Found::Field { ty, .. }) => {
                        self.fn_value_callable(ty, &name.name, name.span)?
                    }
                    Some(Found::Const(_)) | None => {
                        if self.member(recv, &name.name).is_none() {
                            self.no_member(recv, &name.name, name.span);
                        }
                        return None;
                    }
                };
                if optional || chained {
                    c.ret = self.optional_of(c.ret);
                }
                Some(c)
            }
            _ => {
                let t = self.expr(callee, None);
                let label = callee_label(callee);
                self.fn_value_callable(t, &label, callee.span)
            }
        }
    }

    fn value_callable(&mut self, callee: &Expr, name: &str) -> Option<Callable> {
        let t = self.expr(callee, None);
        self.fn_value_callable(t, name, callee.span)
    }

    fn fn_value_callable(&mut self, t: TyId, name: &str, span: Span) -> Option<Callable> {
        let t = self.resolve(t);
        match self.env.types.get(t).clone() {
            Ty::Fn(f) => Some(Callable {
                target: Res::Value,
                name: name.to_string(),
                params: f.params.iter().map(|p| (None, *p, false)).collect(),
                ret: f.ret,
                is_async: f.is_async,
                blocking: f.blocking,
                throws: f.throws,
            }),
            Ty::Meta(inner) => self.constructor(inner, span),
            Ty::Error => None,
            _ => {
                let shown = self.show(t);
                self.error(
                    span,
                    format!("'{name}' is '{shown}', which cannot be called"),
                );
                None
            }
        }
    }

    fn fn_callable(&mut self, id: DeclId, mut subst: HashMap<DeclId, TyId>) -> Callable {
        let f = self
            .env
            .fn_info(id)
            .cloned()
            .expect("callable is a function");
        subst.extend(self.instantiate(&f.generics));
        let params = f
            .params
            .iter()
            .map(|p| {
                (
                    Some(p.name.clone()),
                    self.env.types.subst(p.ty, &subst),
                    p.default.is_some(),
                )
            })
            .collect();
        let ret = self.env.types.subst(f.ret, &subst);
        self.pending_bounds
            .push((f.generics.clone(), subst.clone()));
        let mut pairs: Vec<(DeclId, TyId)> = subst.iter().map(|(k, v)| (*k, *v)).collect();
        pairs.sort();
        Callable {
            target: Res::Fn { id, subst: pairs },
            name: f.name.clone(),
            params,
            ret,
            is_async: f.is_async,
            blocking: f.blocking,
            throws: f.throws,
        }
    }

    /// `Type(...)`: memberwise constructor (§4), or the capability error.
    fn constructor(&mut self, ty: TyId, span: Span) -> Option<Callable> {
        let ty = self.resolve(ty);
        if let Ty::Prim(_) = self.env.types.get(ty) {
            return self.conversion(ty, &[], span);
        }
        let (decl, args) = self.env.decl_of(ty)?;
        let info = self.env.ty_info(decl)?.clone();
        let subst: HashMap<DeclId, TyId> = info.generics.iter().copied().zip(args).collect();
        match info.kind {
            Kind::Handle => {
                self.capability_error(&info.name, span);
                return None;
            }
            Kind::Protocol => {
                self.error(span, format!("'{}' is a protocol and has no values of its own; create a type that conforms to it", info.name));
                return None;
            }
            Kind::Enum => {
                self.error(
                    span,
                    format!(
                        "enum values are made from their cases, like {}.case or .case",
                        info.name
                    ),
                );
                return None;
            }
            Kind::App | Kind::Service => {
                let message = if info.kind == Kind::App {
                    format!(
                        "'{}' is an app; Tindr starts it, it cannot be created with ()",
                        info.name
                    )
                } else {
                    format!(
                        "'{}' is a service; Tindr starts it, it cannot be created with ()",
                        info.name
                    )
                };
                self.error(span, message);
                return None;
            }
            _ => {}
        }
        let optional_ok =
            |env: &crate::env::Env, t: TyId| matches!(env.types.get(t), Ty::Optional(_));
        let params = info
            .fields
            .iter()
            .filter(|f| !(f.init.is_some() && !f.mutable && info.kind != Kind::Component))
            .map(|f| {
                let t = self.env.types.subst(f.ty, &subst);
                let default = f.init.is_some() || optional_ok(self.env, f.ty);
                (Some(f.name.clone()), t, default)
            })
            .collect();
        Some(Callable {
            target: Res::Construct(ty),
            name: info.name.clone(),
            params,
            ret: ty,
            is_async: false,
            blocking: false,
            throws: false,
        })
    }

    /// `Int("42")`, `Float(x)`: number conversions.
    fn conversion(&mut self, to: TyId, args: &[Arg], span: Span) -> Option<Callable> {
        let from = match args.first() {
            Some(a) => {
                let t = self.expr(&a.value, None);
                self.resolve(t)
            }
            None => Types::ERROR,
        };
        let ret = if from == Types::prim(Prim::String) {
            self.env.types.optional(to)
        } else {
            to
        };
        let _ = span;
        // The argument was checked above; the callable takes it as-is.
        Some(Callable {
            target: Res::Convert(to),
            name: self.env.show(to),
            params: vec![(None, from, false)],
            ret,
            is_async: false,
            blocking: false,
            throws: false,
        })
    }

    fn static_callable(&mut self, t: TyId, name: &str, span: Span) -> Option<Callable> {
        let t = self.resolve(t);
        let (decl, args) = self.env.decl_of(t)?;
        let info = self.env.ty_info(decl)?.clone();
        let subst: HashMap<DeclId, TyId> = info.generics.iter().copied().zip(args).collect();
        if let Some(case) = info.cases.iter().find(|c| c.name == name) {
            if case.fields.is_empty() {
                self.error(
                    span,
                    format!("case '{name}' has no fields; write it without ()"),
                );
                return None;
            }
            let params = case
                .fields
                .iter()
                .map(|(n, ty)| (n.clone(), self.env.types.subst(*ty, &subst), false))
                .collect();
            let index = info.cases.iter().position(|c| c.name == name).unwrap_or(0);
            return Some(Callable {
                target: Res::Case { ty: t, index },
                name: name.to_string(),
                params,
                ret: t,
                is_async: false,
                blocking: false,
                throws: false,
            });
        }
        match info.members.get(name).copied() {
            Some(id) if self.env.fn_info(id).is_some_and(|f| f.is_static) => {
                Some(self.fn_callable(id, subst))
            }
            Some(_) => {
                self.error(
                    span,
                    format!("'{name}' is not static; call it on a value of the type"),
                );
                None
            }
            None => {
                if info.kind == Kind::Handle {
                    self.capability_error(&info.name, span);
                } else {
                    let shown = self.show(t);
                    self.error(span, format!("'{shown}' has no static member '{name}'"));
                }
                None
            }
        }
    }

    /// Matches arguments to parameters (§4: positional, optional names,
    /// skipped defaults, trailing closure for the last parameter).
    fn arguments(&mut self, c: &Callable, args: &[Arg], trailing: Option<&Closure>, span: Span) {
        let n = c.params.len();
        let mut filled = vec![false; n];
        let mut next = 0;
        for arg in args {
            let at = match &arg.name {
                None => {
                    if next >= n {
                        self.error(
                            arg.value.span,
                            format!("too many arguments for '{}': it takes {n}", c.name),
                        );
                        self.expr(&arg.value, None);
                        continue;
                    }
                    next
                }
                Some(label) => {
                    let found =
                        (next..n).find(|&i| c.params[i].0.as_deref() == Some(label.name.as_str()));
                    match found {
                        Some(i) if (next..i).all(|j| c.params[j].2) => i,
                        Some(i) => {
                            let skipped = c.params[next].0.clone().unwrap_or_default();
                            self.error(
                                label.span,
                                format!("argument '{skipped}' is missing before '{}'", label.name),
                            );
                            i
                        }
                        None => {
                            let names: Vec<String> =
                                c.params.iter().filter_map(|p| p.0.clone()).collect();
                            let msg = if names.iter().any(|x| x == &label.name) {
                                format!(
                                    "argument '{}' is in the wrong place; arguments keep the order of the parameters",
                                    label.name
                                )
                            } else if names.is_empty() {
                                format!("'{}' takes no named argument '{}'", c.name, label.name)
                            } else {
                                format!(
                                    "'{}' has no parameter named '{}'; it has: {}",
                                    c.name,
                                    label.name,
                                    names.join(", ")
                                )
                            };
                            self.error(label.span, msg);
                            self.expr(&arg.value, None);
                            continue;
                        }
                    }
                }
            };
            let (_, pty, _) = c.params[at].clone();
            self.argument(&arg.value, pty);
            filled[at] = true;
            next = at + 1;
        }
        if let Some(closure) = trailing {
            if n == 0 || filled[n - 1] {
                self.error(
                    span,
                    format!("'{}' does not take a trailing closure here", c.name),
                );
                self.closure(closure, None);
            } else {
                let pty = c.params[n - 1].1;
                let t = self.closure(closure, Some(pty));
                self.expect(t, pty, closure.body.span);
                filled[n - 1] = true;
            }
        }
        let missing: Vec<String> = (0..n)
            .filter(|&i| !filled[i] && !c.params[i].2)
            .map(|i| {
                c.params[i]
                    .0
                    .clone()
                    .unwrap_or_else(|| format!("#{}", i + 1))
            })
            .collect();
        if !missing.is_empty() {
            // At the closing parenthesis, after any error in the arguments.
            let at = Span {
                start: span.end.saturating_sub(1),
                end: span.end,
            };
            self.error(
                at,
                format!("missing arguments for '{}': {}", c.name, missing.join(", ")),
            );
        }
    }

    /// After a call: each generic argument must meet its bounds.
    fn check_bounds(&mut self, generics: &[DeclId], subst: &HashMap<DeclId, TyId>, span: Span) {
        for g in generics {
            let bounds = match self.env.decl(*g) {
                Decl::Generic { bounds, .. } => bounds.clone(),
                _ => continue,
            };
            let Some(&arg) = subst.get(g) else { continue };
            let arg = self.resolve(arg);
            if matches!(self.env.types.get(arg), Ty::Var(_) | Ty::Error) {
                continue;
            }
            for b in bounds {
                let Ty::Named(p, bargs) = self.env.types.get(b).clone() else {
                    continue;
                };
                let mut ok = self.conforms(arg, p);
                let mut y = self.env.name_of(p);
                // `Sequence<Int>` also needs the arguments to be the same.
                if ok && !bargs.is_empty() {
                    let want: Vec<TyId> = bargs
                        .iter()
                        .map(|a| {
                            let a = self.env.types.subst(*a, subst);
                            self.resolve(a)
                        })
                        .collect();
                    let given = self.conformance_args(arg, p);
                    if !given.is_empty() && !want.iter().any(|t| self.env.types.has_vars(*t)) {
                        ok = given.iter().any(|g| {
                            g.len() == want.len()
                                && g.iter().zip(&want).all(|(a, b)| {
                                    let a = self.resolve(*a);
                                    a == *b
                                })
                        });
                        if !ok {
                            let shown: Vec<String> = want.iter().map(|t| self.show(*t)).collect();
                            y = format!("{y}<{}>", shown.join(", "));
                        }
                    }
                }
                if !ok {
                    let x = self.show(arg);
                    let g_name = self.env.name_of(*g);
                    self.error(
                        span,
                        format!("'{x}' does not conform to '{y}', which '{g_name}' requires here"),
                    );
                }
            }
        }
    }

    fn argument(&mut self, value: &Expr, pty: TyId) {
        let t = self.expr(value, Some(pty));
        self.expect(t, pty, value.span);
    }

    // ----- conditions, if, match, do -----

    /// Checks `if`/`while`/`guard` conditions, binding `if let` names and
    /// narrowing `x != nil` into the current scope.
    pub(crate) fn conds(&mut self, conds: &[Cond]) {
        let bool_ty = Types::prim(Prim::Bool);
        for c in conds {
            match c {
                Cond::Let(p, e) => {
                    let t = self.expr(e, None);
                    let t = self.resolve(t);
                    let inner = match self.env.types.get(t).clone() {
                        Ty::Optional(i) => i,
                        Ty::Error => Types::ERROR,
                        _ => {
                            let shown = self.show(t);
                            self.error(e.span, format!("'if let' and 'guard let' need an optional value; this is '{shown}'"));
                            Types::ERROR
                        }
                    };
                    self.pattern(p, inner, false, false);
                }
                Cond::Expr(e) => {
                    let t = self.expr(e, Some(bool_ty));
                    self.expect(t, bool_ty, e.span);
                    // Smart cast: `x != nil` on a constant makes x non-optional.
                    if let ExprKind::Binary(BinOp::Ne, a, b) = &e.kind
                        && let (ExprKind::Ident(name), ExprKind::Nil) = (&a.kind, &b.kind)
                        && let Some(local) = self.lookup_local_full(name)
                        && !local.1
                    {
                        let r = self.resolve(local.0);
                        if let Ty::Optional(inner) = self.env.types.get(r).clone() {
                            self.bind_again(name, inner, false);
                        }
                    }
                }
            }
        }
    }

    fn if_expr(
        &mut self,
        conds: &[Cond],
        then: &varde_syntax::Block,
        els: Option<&Expr>,
        expected: Option<TyId>,
    ) -> TyId {
        let t = self.scoped_pub(|this| {
            this.conds(conds);
            this.block(then, if els.is_some() { expected } else { None })
        });
        let Some(els) = els else { return Types::VOID };
        let e = self.expr(els, expected.or(Some(t)));
        let (rt, re) = (self.resolve(t), self.resolve(e));
        if rt == Types::NEVER {
            return re;
        }
        if re == Types::NEVER || self.fits(re, rt) {
            return rt;
        }
        if self.fits(rt, re) {
            return re;
        }
        if expected == Some(Types::VOID) {
            // A statement: the values are not used.
            return Types::VOID;
        }
        if let Some(w) = expected {
            // The expected type only guided the branches; check them now,
            // each where its value comes from.
            if !self.fits(rt, w) {
                self.expect(rt, w, tail_span(then));
            }
            if !self.fits(re, w) {
                let span = match &els.kind {
                    ExprKind::Block(b) => tail_span(b),
                    _ => els.span,
                };
                self.expect(re, w, span);
            }
            return w;
        }
        let (x, y) = (self.show(rt), self.show(re));
        self.error(
            els.span,
            format!("the branches of this 'if' have different types: '{x}' and '{y}'"),
        );
        Types::ERROR
    }

    fn do_expr(
        &mut self,
        body: &varde_syntax::Block,
        catches: &[(Option<Pattern>, varde_syntax::Block)],
        expected: Option<TyId>,
    ) -> TyId {
        let catch_all = catches.last().is_some_and(|(p, _)| p.is_none());
        let outer = self.ctx.can_throw;
        self.ctx.can_throw = outer || catch_all || !catches.is_empty();
        let t = self.block(body, expected);
        self.ctx.can_throw = outer;
        if !catch_all
            && !outer
            && let Some((Some(p), _)) = catches.last()
        {
            self.error(p.span, "errors that no 'catch' matches would escape; add a final 'catch { ... }' or mark the function 'throws'");
        }
        let error_ty = self
            .env
            .known
            .get("Error")
            .map(|e| self.env.types.intern(Ty::Named(*e, vec![])))
            .unwrap_or(Types::ERROR);
        let mut from_catch = None;
        for (pattern, block) in catches {
            self.scoped_pub(|this| {
                match pattern {
                    Some(p) => this.catch_pattern(p),
                    None => this.bind("feil", error_ty, false),
                }
                let c = this.block(block, expected);
                if this.resolve(c) != Types::NEVER && from_catch.is_none() {
                    from_catch = Some(c);
                }
                // Like the branches of an `if`: each catch gives the value.
                if let Some(w) = expected.filter(|w| *w != Types::VOID)
                    && !this.fits(c, w)
                {
                    this.expect(c, w, tail_span(block));
                }
            });
        }
        if let Some(w) = expected.filter(|w| *w != Types::VOID)
            && !self.fits(t, w)
        {
            self.expect(t, w, tail_span(body));
        }
        // A body that always leaves: the value comes from a catch.
        if self.resolve(t) == Types::NEVER {
            return match expected.filter(|w| *w != Types::VOID) {
                Some(w) => w,
                None => from_catch.unwrap_or(t),
            };
        }
        t
    }

    /// `catch .forStor(n)` / `catch LesFeil.tom`: the enum is found among
    /// error types (§12).
    fn catch_pattern(&mut self, p: &Pattern) {
        let PatternKind::Case { path, name, .. } = &p.kind else {
            let error_ty = self
                .env
                .known
                .get("Error")
                .map(|e| self.env.types.intern(Ty::Named(*e, vec![])))
                .unwrap_or(Types::ERROR);
            self.pattern(p, error_ty, false, true);
            return;
        };
        let ty = if path.is_empty() {
            let error = self.env.known.get("Error").copied();
            let mut candidates = Vec::new();
            for (i, d) in self.env.decls.clone().iter().enumerate() {
                if let Decl::Type(t) = d
                    && t.kind == Kind::Enum
                    && t.generics.is_empty()
                    && t.cases.iter().any(|c| c.name == name.name)
                {
                    let id = DeclId(i as u32);
                    let ty = self.env.types.intern(Ty::Named(id, vec![]));
                    if error.is_some_and(|e| self.conforms(ty, e)) {
                        candidates.push((t.name.clone(), ty));
                    }
                }
            }
            candidates.sort();
            candidates.dedup();
            match candidates.as_slice() {
                [(_, ty)] => *ty,
                [] => {
                    self.error(
                        name.span,
                        format!("no error type has a case '{}'", name.name),
                    );
                    Types::ERROR
                }
                many => {
                    let names: Vec<String> = many
                        .iter()
                        .map(|(n, _)| format!("{n}.{}", name.name))
                        .collect();
                    self.error(
                        name.span,
                        format!(
                            "'.{}' is a case of several error types; write one of: {}",
                            name.name,
                            names.join(", ")
                        ),
                    );
                    Types::ERROR
                }
            }
        } else {
            // `catch ParseFeil.tom`: the path names the type.
            let found = (path.len() == 1)
                .then(|| self.env.globals.get(&path[0].name).copied())
                .flatten()
                .filter(|d| self.env.ty_info(*d).is_some_and(|t| t.kind == Kind::Enum));
            match found {
                Some(d) => self.env.types.intern(Ty::Named(d, vec![])),
                None => {
                    self.error(
                        path[0].span,
                        format!("'{}' is not an error type", path[0].name),
                    );
                    Types::ERROR
                }
            }
        };
        self.pattern(p, ty, false, true);
    }

    fn match_expr(
        &mut self,
        subject: &Expr,
        arms: &[varde_syntax::Arm],
        expected: Option<TyId>,
        span: Span,
    ) -> TyId {
        let st = self.expr(subject, None);
        let st = self.resolve(st);
        let mut result: Option<TyId> = expected;
        let mut first: Option<TyId> = None;
        for arm in arms {
            self.scoped_pub(|this| {
                for p in &arm.patterns {
                    this.pattern(p, st, false, true);
                }
                if let Some(g) = &arm.guard {
                    let t = this.expr(g, Some(Types::prim(Prim::Bool)));
                    this.expect(t, Types::prim(Prim::Bool), g.span);
                }
                let t = this.expr(&arm.body, result);
                if t != Types::NEVER {
                    match result {
                        Some(r) if expected.is_some() => {
                            this.expect(t, r, arm.body.span);
                        }
                        Some(r) => {
                            if !this.fits(t, r) {
                                let (x, y) = (this.show(r), this.show(t));
                                this.error(arm.body.span, format!("the arms of this 'match' have different types: '{x}' and '{y}'"));
                            }
                        }
                        None => {
                            result = Some(t);
                            first = Some(t);
                        }
                    }
                }
            });
        }
        let missing = crate::exhaust::missing(self, st, arms);
        if !missing.is_empty() {
            let list = missing.join(", ");
            let message = format!("this 'match' does not cover every value; missing: {list}");
            let at = Span {
                start: span.end.saturating_sub(1),
                end: span.end.saturating_sub(1),
            };
            let arms_text: String = missing
                .iter()
                .map(|m| format!("    {m} => {{ }}\n"))
                .collect();
            self.env
                .error_with(Diagnostic::new(subject.span, message).suggest(at, arms_text));
        }
        let _ = first;
        result.unwrap_or(Types::VOID)
    }

    // ----- patterns -----

    /// Checks a pattern against a value of type `ty` and binds its names.
    pub fn pattern(&mut self, p: &Pattern, ty: TyId, mutable: bool, refutable: bool) {
        let ty = self.resolve(ty);
        // Code generation needs the type each pattern matches.
        let key = (self.env.file, p.span.start, p.span.end);
        self.record(key, ty);
        match &p.kind {
            PatternKind::Wildcard => {}
            PatternKind::Bind(name) => {
                self.bind(name, ty, mutable);
                self.report_duplicate(p.span);
            }
            PatternKind::Literal(e) => {
                if !refutable {
                    self.error(
                        p.span,
                        "a literal can only be matched in 'match' or 'catch', not bound with 'let'",
                    );
                }
                let lt = self.expr(e, Some(ty));
                // `nil` matches only an optional value.
                let rty = self.resolve(ty);
                let nil_ok = matches!(e.kind, ExprKind::Nil)
                    && matches!(
                        self.env.types.get(rty),
                        Ty::Optional(_) | Ty::Var(_) | Ty::Error
                    );
                if matches!(e.kind, ExprKind::Nil) && !nil_ok {
                    let y = self.show(ty);
                    self.error(
                        p.span,
                        format!("'nil' only matches an optional value; this is '{y}'"),
                    );
                } else if !self.fits(lt, ty) && !nil_ok {
                    let (x, y) = (self.show(lt), self.show(ty));
                    self.error(
                        p.span,
                        format!("this pattern is '{x}', but the value is '{y}'"),
                    );
                }
            }
            PatternKind::Range { low, high, .. } => {
                for e in [low, high] {
                    let t = self.expr(e, Some(ty));
                    self.expect(t, ty, e.span);
                }
            }
            PatternKind::Tuple(items) if items.is_empty() && ty == Types::VOID => {}
            PatternKind::Tuple(items) => match self.env.types.get(ty).clone() {
                Ty::Tuple(ts) if ts.len() == items.len() => {
                    for (item, t) in items.iter().zip(ts) {
                        self.pattern(item, t, mutable, refutable);
                    }
                }
                Ty::Error => {
                    for item in items {
                        self.pattern(item, Types::ERROR, mutable, refutable);
                    }
                }
                _ => {
                    let shown = self.show(ty);
                    self.error(
                        p.span,
                        format!(
                            "a tuple pattern with {} items cannot match '{shown}'",
                            items.len()
                        ),
                    );
                    for item in items {
                        self.pattern(item, Types::ERROR, mutable, refutable);
                    }
                }
            },
            PatternKind::Is(t) => {
                let scope = self.generic_scope.clone();
                self.env.resolve_type(t, &scope);
            }
            PatternKind::Case { path, name, args } => {
                let target = if path.is_empty() {
                    ty
                } else {
                    let tpath = varde_syntax::Type {
                        kind: varde_syntax::TypeExpr::Named {
                            path: path.clone(),
                            args: vec![],
                        },
                        span: p.span,
                    };
                    let scope = self.generic_scope.clone();
                    let named = self.env.resolve_type(&tpath, &scope);
                    // `Form.punkt` against a `Form` value: same type, maybe generic.
                    if !self.fits(ty, named) && !self.fits(named, ty) {
                        let (x, y) = (self.show(named), self.show(ty));
                        self.error(
                            p.span,
                            format!("a '{x}' pattern cannot match a '{y}' value"),
                        );
                    }
                    if ty == Types::ERROR { named } else { ty }
                };
                self.case_pattern(target, name, args, mutable, p.span);
            }
        }
    }

    fn case_pattern(
        &mut self,
        ty: TyId,
        name: &varde_syntax::Ident,
        args: &[varde_syntax::PatArg],
        mutable: bool,
        span: Span,
    ) {
        if ty == Types::ERROR {
            for a in args {
                self.pattern(&a.pattern, Types::ERROR, mutable, true);
            }
            return;
        }
        let Some((decl, targs)) = self.env.decl_of(ty) else {
            let shown = self.show(ty);
            self.error(span, format!("'{shown}' has no cases to match"));
            return;
        };
        let info = self.env.ty_info(decl).cloned();
        let Some(info) = info.filter(|i| i.kind == Kind::Enum) else {
            let shown = self.show(ty);
            self.error(
                span,
                format!("'{shown}' is not an enum; '.{}' cannot match it", name.name),
            );
            return;
        };
        let Some(case) = info.cases.iter().find(|c| c.name == name.name) else {
            let names: Vec<String> = info.cases.iter().map(|c| c.name.clone()).collect();
            self.error(
                name.span,
                format!(
                    "'{}' has no case '{}'; its cases are: {}",
                    info.name,
                    name.name,
                    names.join(", ")
                ),
            );
            for a in args {
                self.pattern(&a.pattern, Types::ERROR, mutable, true);
            }
            return;
        };
        let subst: HashMap<DeclId, TyId> = info.generics.iter().copied().zip(targs).collect();
        if !args.is_empty() && args.len() != case.fields.len() {
            let n = case.fields.len();
            self.error(
                span,
                format!(
                    "wrong number of fields in the pattern for case '{}': expected {n}, found {}",
                    case.name,
                    args.len()
                ),
            );
        }
        for (a, (field_name, fty)) in args.iter().zip(case.fields.clone()) {
            if let Some(label) = &a.label
                && field_name.as_deref() != Some(label.name.as_str())
            {
                self.error(
                    label.span,
                    format!("case '{}' has no field named '{}'", case.name, label.name),
                );
            }
            let t = self.env.types.subst(fty, &subst);
            self.pattern(&a.pattern, t, mutable, true);
        }
        for a in args.iter().skip(case.fields.len()) {
            self.pattern(&a.pattern, Types::ERROR, mutable, true);
        }
    }

    // ----- closures -----

    pub fn closure(&mut self, c: &Closure, want: Option<TyId>) -> TyId {
        let want = want.map(|w| self.resolve(w));
        // A view builder: `Kolonne { Tekst("a") }`.
        if let Some(w) = want
            && let Some((d, _)) = self.env.decl_of(w)
            && self.env.ty_info(d).is_some_and(|t| t.name == INNHOLD)
        {
            if !c.params.is_empty() {
                self.error(c.body.span, "a view block takes no parameters");
            }
            let saved = self.ctx.clone();
            self.ctx.in_view = true;
            self.block(&c.body, None);
            self.ctx = saved;
            return w;
        }
        let expected_fn = match want.map(|w| self.env.types.get(w).clone()) {
            Some(Ty::Fn(f)) => Some(f),
            _ => None,
        };
        let params: Vec<TyId> = c
            .params
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let from_context = expected_fn.as_ref().and_then(|f| f.params.get(i).copied());
                match (&p.ty, from_context) {
                    (Some(t), ctx) => {
                        let scope = self.generic_scope.clone();
                        let declared = self.env.resolve_type(t, &scope);
                        if let Some(ctx) = ctx {
                            self.expect(ctx, declared, t.span);
                        }
                        declared
                    }
                    (None, Some(ctx)) => ctx,
                    (None, None) => self.fresh(),
                }
            })
            .collect();
        if let Some(f) = &expected_fn
            && f.params.len() != c.params.len()
            && !(c.params.is_empty() && f.params.is_empty())
        {
            let n = f.params.len();
            self.error(
                c.body.span,
                format!(
                    "wrong number of closure parameters: expected {n}, found {}",
                    c.params.len()
                ),
            );
        }
        let ret = match (&c.ret, &expected_fn) {
            (Some(t), _) => {
                let scope = self.generic_scope.clone();
                self.env.resolve_type(t, &scope)
            }
            (None, Some(f)) => f.ret,
            (None, None) => self.fresh(),
        };
        let saved = self.ctx.clone();
        let saved_awaited = std::mem::take(&mut self.awaited);
        let saved_tries = std::mem::replace(&mut self.tries, 0);
        self.ctx = Ctx {
            ret,
            is_async: expected_fn.as_ref().is_some_and(|f| f.is_async),
            can_block: expected_fn.as_ref().is_some_and(|f| f.blocking)
                || (expected_fn.is_none() && saved.can_block),
            can_throw: expected_fn.as_ref().is_some_and(|f| f.throws),
            in_view: false,
            self_ty: saved.self_ty,
            // Event closures in a view may change the app's state.
            self_mut: saved.self_mut || saved.self_ty.is_some_and(|t| self.is_reference(t)),
            loops: 0,
            closure_blocks: if expected_fn.is_none() {
                Some(false)
            } else {
                None
            },
            in_defer: false,
        };
        let value = self.scoped_pub(|this| {
            for (p, t) in c.params.iter().zip(&params) {
                this.bind(&p.name.name, *t, false);
                let key = (this.env.file, p.name.span.start, p.name.span.end);
                this.record(key, *t);
                this.report_duplicate(p.name.span);
            }
            this.block(&c.body, Some(ret))
        });
        let r = self.resolve(ret);
        if r != Types::VOID && value != Types::NEVER {
            // At the value the closure gives, not the whole closure.
            let at = match c.body.stmts.last() {
                Some(varde_syntax::Stmt::Expr(e)) => e.span,
                _ => c.body.span,
            };
            self.expect(value, ret, at);
        } else if matches!(self.env.types.get(r), Ty::Var(_)) {
            self.unify(ret, value);
        }
        let blocks = self.ctx.closure_blocks == Some(true)
            || self.ctx.can_block && expected_fn.as_ref().is_some_and(|f| f.blocking);
        let is_async = self.ctx.is_async;
        let throws = self.ctx.can_throw;
        self.ctx = saved;
        self.awaited = saved_awaited;
        self.tries = saved_tries;
        self.env.types.func(FnTy {
            params,
            ret,
            is_async,
            blocking: blocks,
            throws,
        })
    }

    pub(crate) fn scoped_pub<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        self.push_scope();
        let r = f(self);
        self.pop_scope();
        r
    }
}

/// Every expression inside `e`, `e` included, also inside closures and
/// blocks.
fn visit_exprs(e: &Expr, f: &mut dyn FnMut(&Expr)) {
    f(e);
    match &e.kind {
        ExprKind::Call {
            callee,
            args,
            trailing,
        } => {
            visit_exprs(callee, f);
            for a in args {
                visit_exprs(&a.value, f);
            }
            if let Some(c) = trailing {
                c.body.stmts.iter().for_each(|s| visit_stmt(s, f));
            }
        }
        ExprKind::Unary(_, x) | ExprKind::Paren(x) | ExprKind::Force(x) => visit_exprs(x, f),
        ExprKind::Cast { expr, .. } | ExprKind::Is(expr, _) => visit_exprs(expr, f),
        ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => {
            visit_exprs(a, f);
            visit_exprs(b, f);
        }
        ExprKind::Member(b, _) | ExprKind::OptMember(b, _) => visit_exprs(b, f),
        ExprKind::Array(items) | ExprKind::Tuple(items) => {
            items.iter().for_each(|i| visit_exprs(i, f))
        }
        ExprKind::Dict(pairs) => pairs.iter().for_each(|(k, v)| {
            visit_exprs(k, f);
            visit_exprs(v, f);
        }),
        ExprKind::Str(parts) => parts.iter().for_each(|p| {
            if let StrPart::Expr(x) = p {
                visit_exprs(x, f);
            }
        }),
        ExprKind::If { conds, then, els } => {
            for c in conds {
                match c {
                    Cond::Let(_, x) | Cond::Expr(x) => visit_exprs(x, f),
                }
            }
            then.stmts.iter().for_each(|s| visit_stmt(s, f));
            if let Some(x) = els {
                visit_exprs(x, f);
            }
        }
        ExprKind::Block(b) => b.stmts.iter().for_each(|s| visit_stmt(s, f)),
        ExprKind::Match { subject, arms } => {
            visit_exprs(subject, f);
            for a in arms {
                if let Some(g) = &a.guard {
                    visit_exprs(g, f);
                }
                visit_exprs(&a.body, f);
            }
        }
        ExprKind::Do { body, catches } => {
            body.stmts.iter().for_each(|s| visit_stmt(s, f));
            catches
                .iter()
                .for_each(|(_, b)| b.stmts.iter().for_each(|s| visit_stmt(s, f)));
        }
        ExprKind::Closure(c) => c.body.stmts.iter().for_each(|s| visit_stmt(s, f)),
        _ => {}
    }
}

fn visit_stmt(s: &varde_syntax::Stmt, f: &mut dyn FnMut(&Expr)) {
    use varde_syntax::Stmt;
    match s {
        Stmt::Let { init, .. } => init.iter().for_each(|x| visit_exprs(x, f)),
        Stmt::Return(x, _) => x.iter().for_each(|x| visit_exprs(x, f)),
        Stmt::Throw(x) | Stmt::Expr(x) => visit_exprs(x, f),
        Stmt::While { conds, body } | Stmt::Guard { conds, body } => {
            for c in conds {
                match c {
                    Cond::Let(_, x) | Cond::Expr(x) => visit_exprs(x, f),
                }
            }
            body.stmts.iter().for_each(|s| visit_stmt(s, f));
        }
        Stmt::For { seq, body, .. } => {
            visit_exprs(seq, f);
            body.stmts.iter().for_each(|s| visit_stmt(s, f));
        }
        Stmt::Defer(b) => b.stmts.iter().for_each(|s| visit_stmt(s, f)),
        Stmt::Assign { target, value, .. } => {
            visit_exprs(target, f);
            visit_exprs(value, f);
        }
        Stmt::Break(_) | Stmt::Continue(_) => {}
    }
}

/// Whether a literal fits in an integer type (`-128` fits in Int8).
fn literal_fits(value: u64, p: Prim, negative: bool) -> bool {
    let max: u64 = match p {
        Prim::Int8 => 127,
        Prim::Int16 => 32_767,
        Prim::Int32 => 2_147_483_647,
        Prim::Int | Prim::Int64 => i64::MAX as u64,
        Prim::UInt8 => 255,
        Prim::UInt16 => 65_535,
        Prim::UInt32 => 4_294_967_295,
        _ => u64::MAX,
    };
    let signed = p.is_integer() && !p.name().starts_with('U');
    value <= max || (negative && signed && value == max + 1)
}

/// A name for a callee in messages: `f`, `t.mk`, `f(...)`.
fn callee_label(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Ident(n) => n.clone(),
        ExprKind::Member(_, n) | ExprKind::OptMember(_, n) => n.name.clone(),
        ExprKind::Call { callee, .. } => format!("{}(...)", callee_label(callee)),
        ExprKind::Paren(x) => callee_label(x),
        _ => "(...)".to_string(),
    }
}

/// Whether `e` is part of an optional chain started by `?.`.
fn in_chain(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::OptMember(..) => true,
        ExprKind::Member(b, _) | ExprKind::Index(b, _) => in_chain(b),
        ExprKind::Call { callee, .. } => in_chain(callee),
        _ => false,
    }
}

/// Where a block's value comes from: its last expression, or the block.
fn tail_span(b: &varde_syntax::Block) -> Span {
    match b.stmts.last() {
        Some(varde_syntax::Stmt::Expr(e)) => e.span,
        _ => b.span,
    }
}
