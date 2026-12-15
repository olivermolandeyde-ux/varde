// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! The whole-program check: standard library plus one user file.

use std::collections::HashMap;
use std::sync::OnceLock;

use varde_syntax::{Diagnostic, File, Span};

use crate::body::{Body, Ctx, ExprTypes};
use crate::env::{Decl, Env, FileId, Kind, STD};
use crate::ty::{DeclId, Ty, TyId, Types};

/// The user's file. The standard library is file 0.
pub const USER: FileId = 1;

/// The standard library sources, joined into one file.
const STD_SOURCES: &[&str] = &[
    include_str!("../../../std/prelude.varde"),
    include_str!("../../../std/tindr.varde"),
];

/// Library declarations the checker refers to by name.
const KNOWN: &[&str] = &[
    "Task",
    "Int",
    "Int8",
    "Int16",
    "Int32",
    "Int64",
    "UInt8",
    "UInt16",
    "UInt32",
    "UInt64",
    "Float",
    "Float32",
    "Bool",
    "Char",
    "String",
    "Array",
    "Dictionary",
    "Optional",
    "Range",
    "Error",
    "Tekstbar",
    "Sequence",
    "Hashable",
    "Equatable",
    "Comparable",
    "Visning",
    "Innhold",
    "Omstart",
    "Type",
];

/// The parsed standard library. A syntax error in it is a compiler bug.
pub fn std_file() -> &'static File {
    static STD_FILE: OnceLock<File> = OnceLock::new();
    STD_FILE.get_or_init(|| {
        let src = STD_SOURCES.concat();
        varde_syntax::parse(&src)
            .unwrap_or_else(|d| panic!("standard library: {}", d.render("std", &src)))
    })
}

/// The result of checking a program.
pub struct Checked<'a> {
    pub env: Env<'a>,
    pub types: ExprTypes,
    /// Errors in the user's file, in source order.
    pub errors: Vec<Diagnostic>,
    /// Errors in the standard library (always a compiler bug).
    pub std_errors: Vec<Diagnostic>,
}

/// Checks `user` against the standard library.
pub fn check_program(user: &File) -> Checked<'_> {
    let mut env = Env::new();
    let std_pending = env.declare(STD, std_file());
    for name in KNOWN {
        if let Some(&id) = env.globals.get(*name) {
            env.known.insert(name, id);
        }
    }
    // The library is resolved before the user's names exist, so a user
    // type called `Task` cannot change what `spawn` returns.
    env.resolve(STD, std_pending);
    let user_pending = env.declare(USER, user);
    env.resolve(USER, user_pending);
    entries(&mut env, user);
    let mut table = ExprTypes::new();
    initialisers(&mut env, &mut table);
    bodies(&mut env, &mut table);
    let (mut errors, mut std_errors) = (Vec::new(), Vec::new());
    for e in std::mem::take(&mut env.errors) {
        if e.file == USER {
            errors.push(e.diagnostic)
        } else {
            std_errors.push(e.diagnostic)
        }
    }
    errors.sort_by_key(|d| d.span.start);
    // Like the parser, stop at 50; the rest are usually follow-ups.
    if errors.len() > 50 {
        let at = errors[50].span;
        errors.truncate(50);
        errors.push(Diagnostic::new(at, "too many errors; stopping after 50"));
    }
    Checked {
        env,
        types: table,
        errors,
        std_errors,
    }
}

/// `self` inside a type: the type with its own generic parameters.
pub fn self_type(env: &mut Env, owner: DeclId) -> TyId {
    let generics = env
        .ty_info(owner)
        .map(|t| t.generics.clone())
        .unwrap_or_default();
    let args: Vec<TyId> = generics
        .iter()
        .map(|g| env.types.intern(Ty::Param(*g)))
        .collect();
    // The library declarations behind built-in types stand for those types.
    let name = env.name_of(owner);
    if env.known.get(name.as_str()) == Some(&owner) {
        if let Some(p) = crate::ty::Prim::ALL.iter().find(|p| p.name() == name) {
            return Types::prim(*p);
        }
        match (name.as_str(), args.as_slice()) {
            ("Array", [e]) => return env.types.array(*e),
            ("Optional", [w]) => return env.types.optional(*w),
            ("Dictionary", [k, v]) => return env.types.intern(Ty::Dict(*k, *v)),
            _ => {}
        }
    }
    env.types.intern(Ty::Named(owner, args))
}

/// Field initialisers and constants. A field or constant without a written
/// type takes the type of its value.
fn initialisers(env: &mut Env, table: &mut ExprTypes) {
    for i in 0..env.decls.len() {
        let id = DeclId(i as u32);
        match env.decl(id).clone() {
            Decl::Type(info) => {
                env.file = info.file;
                let scope = info.generics.clone();
                for (f_index, field) in info.fields.iter().enumerate() {
                    let Some(init) = field.init else { continue };
                    let mut ctx = Ctx::plain(Types::VOID);
                    // A service's fields start in service code (they may block).
                    ctx.can_block = info.kind == Kind::Service;
                    let mut body = Body::new(env, table, ctx);
                    body.generic_scope = scope.clone();
                    let declared = (field.ty != Types::ERROR).then_some(field.ty);
                    let t = body.expr(init, declared);
                    let t = match declared {
                        Some(d) => body.expect(t, d, init.span),
                        None => body.resolve(t),
                    };
                    body.finish();
                    let unsolved = env.types.has_vars(t);
                    if unsolved {
                        env.error(
                            field.span,
                            format!(
                                "cannot tell the type of field '{}'; write it: var {}: Type",
                                field.name, field.name
                            ),
                        );
                    }
                    if declared.is_none()
                        && let Some(info) = env.ty_info_mut(id)
                    {
                        info.fields[f_index].ty = if unsolved { Types::ERROR } else { t };
                    }
                }
            }
            Decl::Const(c) => {
                env.file = c.file;
                let mut body = Body::new(env, table, Ctx::plain(Types::VOID));
                let t = body.expr(c.value, c.ty);
                // A constant is always computed while compiling (§13).
                body.comptime_pure(c.value);
                let t = match c.ty {
                    Some(d) => body.expect(t, d, c.value.span),
                    None => body.resolve(t),
                };
                body.finish();
                if let Decl::Const(info) = &mut env.decls[i] {
                    info.ty = Some(t);
                }
            }
            _ => {}
        }
    }
}

fn bodies(env: &mut Env, table: &mut ExprTypes) {
    for i in 0..env.decls.len() {
        let id = DeclId(i as u32);
        match env.decl(id).clone() {
            Decl::Fn(f) => {
                let Some(block) = f.body.filter(|_| !f.builtin) else {
                    continue;
                };
                env.file = f.file;
                let owner_kind = f.owner.and_then(|o| env.ty_info(o).map(|t| t.kind));
                let self_ty = match f.owner {
                    Some(_) if f.receiver.is_some() => f.receiver,
                    Some(o) if !f.is_static => Some(self_type(env, o)),
                    _ => None,
                };
                let mut generic_scope = f
                    .owner
                    .and_then(|o| env.ty_info(o).map(|t| t.generics.clone()))
                    .unwrap_or_default();
                generic_scope.extend(&f.generics);
                let service = owner_kind == Some(Kind::Service);
                let reference = matches!(owner_kind, Some(Kind::Class | Kind::App | Kind::Service));
                let ctx = Ctx {
                    ret: f.ret,
                    is_async: f.is_async || f.message,
                    can_block: f.blocking || service,
                    can_throw: f.throws,
                    in_view: false,
                    self_ty,
                    self_mut: f.mutating || reference,
                    loops: 0,
                    closure_blocks: None,
                    in_defer: false,
                };
                if f.message {
                    sendable(env, &f, f.span);
                }
                let mut body = Body::new(env, table, ctx);
                body.generic_scope = generic_scope;
                for p in &f.params {
                    body.bind(&p.name, p.ty, false);
                    body.report_duplicate(f.span);
                    if let Some(d) = p.default {
                        // A default is evaluated where the call is made, so
                        // it may not block, wait, throw or use `self`.
                        let saved = std::mem::replace(&mut body.ctx, Ctx::plain(Types::VOID));
                        let t = body.expr(d, Some(p.ty));
                        body.expect(t, p.ty, d.span);
                        body.ctx = saved;
                    }
                }
                let value = body.block(block, Some(f.ret));
                let ret = body.resolve(f.ret);
                let value = body.resolve(value);
                if ret != Types::VOID && value != Types::NEVER {
                    if value == Types::VOID {
                        let shown = body.show(ret);
                        body.error(block.span, format!("'{}' must return a value of type '{shown}'; its last statement gives none", f.name));
                    } else {
                        // Report at the value itself, not the whole body.
                        let at = match block.stmts.last() {
                            Some(varde_syntax::Stmt::Expr(e)) => e.span,
                            _ => block.span,
                        };
                        body.expect(value, ret, at);
                    }
                }
                body.finish();
            }
            Decl::Type(info) => {
                env.file = info.file;
                for (name, ty, span) in &info.uses {
                    let kind = env
                        .decl_of(*ty)
                        .and_then(|(d, _)| env.ty_info(d).map(|t| t.kind));
                    if *ty != Types::ERROR && !matches!(kind, Some(Kind::Handle | Kind::Service)) {
                        let shown = env.show(*ty);
                        env.error(*span, format!("'uses {name}' needs a capability handle or a service, not '{shown}'"));
                    }
                }
                if info.file != STD {
                    requirements(env, id);
                    if info.kind == Kind::Struct && self_containing(env, id) {
                        env.error(info.span, format!("'{}' contains itself, so it would never end; use a class, an array or an optional class reference", info.name));
                    }
                    if info.kind == Kind::Protocol && protocol_cycle(env, id) {
                        env.error(
                            info.span,
                            format!("protocol '{}' cannot conform to itself", info.name),
                        );
                    }
                    if info.kind == Kind::App && info.views.is_empty() {
                        env.error(info.span, format!("app '{}' has no 'vis' block", info.name));
                    }
                }
                for field in &info.fields {
                    if field.state && !matches!(info.kind, Kind::App | Kind::Component) {
                        env.error(
                            field.span,
                            "'@tilstand' is only for the fields of an app or a component",
                        );
                    }
                }
                let self_ty = self_type(env, id);
                for view in info.views.clone() {
                    let mut ctx = Ctx::plain(Types::VOID);
                    ctx.in_view = true;
                    ctx.self_ty = Some(self_ty);
                    let mut body = Body::new(env, table, ctx);
                    body.generic_scope = info.generics.clone();
                    body.block(view, None);
                    body.finish();
                }
                if let Some(r) = info.restart
                    && let Some(&omstart) = env.known.get("Omstart")
                {
                    let want = env.types.intern(Ty::Named(omstart, vec![]));
                    let mut body = Body::new(env, table, Ctx::plain(Types::VOID));
                    let t = body.expr(r, Some(want));
                    body.expect(t, want, r.span);
                    body.finish();
                }
            }
            _ => {}
        }
    }
}

/// Message arguments and results cross between services, so they must be
/// values or handles: no class instances and no closures (§6).
fn sendable(env: &mut Env, f: &crate::env::FnInfo, span: Span) {
    let mut bad: Vec<TyId> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut stack: Vec<TyId> = f.params.iter().map(|p| p.ty).chain([f.ret]).collect();
    // Looks inside every value that would be copied: tuples, collections,
    // struct fields and enum payloads. A protocol value is refused, since
    // it could hold a class instance.
    while let Some(t) = stack.pop() {
        if !seen.insert(t) {
            continue;
        }
        match env.types.get(t).clone() {
            Ty::Fn(_) => bad.push(t),
            Ty::Optional(x) | Ty::Array(x) => stack.push(x),
            Ty::Dict(k, v) => stack.extend([k, v]),
            Ty::Tuple(items) => stack.extend(items),
            Ty::Named(d, args) => {
                let Some(info) = env.ty_info(d).cloned() else {
                    continue;
                };
                match info.kind {
                    Kind::Class | Kind::Protocol | Kind::App | Kind::Compiler => bad.push(t),
                    Kind::Handle | Kind::Service => {}
                    Kind::Struct | Kind::Enum | Kind::Component => {
                        let subst: HashMap<DeclId, TyId> = info
                            .generics
                            .iter()
                            .copied()
                            .zip(args.iter().copied())
                            .collect();
                        let inner: Vec<TyId> = info
                            .fields
                            .iter()
                            .map(|fl| fl.ty)
                            .chain(
                                info.cases
                                    .iter()
                                    .flat_map(|c| c.fields.iter().map(|(_, t)| *t)),
                            )
                            .collect();
                        for t in inner {
                            stack.push(env.types.subst(t, &subst));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    for t in bad {
        let shown = env.show(t);
        env.error(span, format!("message '{}' cannot send '{shown}'; messages carry values and handles, not class instances or closures", f.name));
    }
}

/// A type that says it conforms to a protocol must have every function the
/// protocol requires and gives no default for, with the same signature.
fn requirements(env: &mut Env, id: DeclId) {
    let Some(info) = env.ty_info(id).cloned() else {
        return;
    };
    if info.kind == Kind::Protocol {
        return;
    }
    let mut protocols: Vec<DeclId> = Vec::new();
    // Generic protocols with what their parameters stand for (D162): only
    // for the program's own types; the library's conform by construction.
    let mut generic: Vec<(DeclId, HashMap<DeclId, TyId>)> = Vec::new();
    let mut stack: Vec<TyId> = info.conforms.clone();
    while let Some(c) = stack.pop() {
        let Ty::Named(p, args) = env.types.get(c).clone() else {
            continue;
        };
        let Some(pinfo) = env.ty_info(p).cloned() else {
            continue;
        };
        if pinfo.kind != Kind::Protocol {
            let shown = env.show(c);
            env.error(
                info.span,
                format!(
                    "'{}' can only conform to protocols; '{shown}' is not one",
                    info.name
                ),
            );
            continue;
        }
        if !pinfo.generics.is_empty() {
            if info.file == USER
                && args.len() == pinfo.generics.len()
                && !generic.iter().any(|(g, _)| *g == p)
            {
                let map = pinfo.generics.iter().copied().zip(args).collect();
                generic.push((p, map));
            }
        } else if !protocols.contains(&p) {
            protocols.push(p);
            stack.extend(pinfo.conforms.clone());
        }
    }
    let mut all: Vec<(DeclId, HashMap<DeclId, TyId>)> =
        protocols.into_iter().map(|p| (p, HashMap::new())).collect();
    all.extend(generic);
    for (p, map) in all {
        let Some(pinfo) = env.ty_info(p).cloned() else {
            continue;
        };
        let mut required: Vec<(String, DeclId)> =
            pinfo.members.iter().map(|(n, d)| (n.clone(), *d)).collect();
        required.sort();
        for (name, req) in required {
            let Some(rf) = env.fn_info(req).cloned() else {
                continue;
            };
            // A requirement with a default body, or an alias of another name.
            if rf.body.is_some() || rf.name != name {
                continue;
            }
            let found = info.members.get(&name).copied();
            let Some(imp) = found.and_then(|d| env.fn_info(d).cloned()) else {
                env.error(
                    info.span,
                    format!(
                        "'{}' says it conforms to '{}', but has no function '{}'",
                        info.name, pinfo.name, name
                    ),
                );
                continue;
            };
            let sig = |f: &crate::env::FnInfo, env: &mut Env, map: &HashMap<DeclId, TyId>| {
                let params = f
                    .params
                    .iter()
                    .map(|p| env.types.subst(p.ty, map))
                    .collect();
                let ret = env.types.subst(f.ret, map);
                env.types.func(crate::ty::FnTy {
                    params,
                    ret,
                    is_async: f.is_async,
                    blocking: f.blocking,
                    throws: f.throws,
                })
            };
            let (want, have) = (sig(&rf, env, &map), sig(&imp, env, &HashMap::new()));
            if want != have || rf.mutating != imp.mutating || rf.is_static != imp.is_static {
                let (w, h) = (env.show(want), env.show(have));
                env.error(
                    imp.span,
                    format!("'{}' in '{}' does not match the requirement in '{}': expected '{w}', found '{h}'", name, info.name, pinfo.name),
                );
            }
        }
    }
}

/// A program has one entry: `fn main` or one `app` (§11).
fn entries(env: &mut Env, user: &File) {
    let spans: Vec<Span> = user
        .items
        .iter()
        .filter(|i| match &i.kind {
            varde_syntax::ItemKind::App(_) | varde_syntax::ItemKind::Compiler(_) => true,
            varde_syntax::ItemKind::Fn(f) => f.name.name == "main",
            _ => false,
        })
        .map(|i| i.span)
        .collect();
    if spans.len() > 1 {
        env.file = USER;
        let at = Span {
            start: spans[1].start,
            end: spans[1].start,
        };
        env.error(
            at,
            format!(
                "a program has one entry: one 'fn main' or one 'app'; this file has {}",
                spans.len()
            ),
        );
    }
}

/// A struct that holds itself by value (directly, in a tuple, an optional or
/// another struct) would have no end. Arrays, dictionaries, classes and enum
/// payloads are stored separately and may refer back.
fn self_containing(env: &mut Env, id: DeclId) -> bool {
    let mut stack: Vec<TyId> = env
        .ty_info(id)
        .map(|t| t.fields.iter().map(|f| f.ty).collect())
        .unwrap_or_default();
    let mut seen = Vec::new();
    while let Some(t) = stack.pop() {
        if seen.contains(&t) {
            continue;
        }
        seen.push(t);
        match env.types.get(t).clone() {
            Ty::Optional(x) => stack.push(x),
            Ty::Tuple(items) => stack.extend(items),
            Ty::Named(d, _) if d == id => return true,
            Ty::Named(d, _) => {
                if let Some(info) = env.ty_info(d)
                    && info.kind == Kind::Struct
                {
                    stack.extend(info.fields.iter().map(|f| f.ty));
                }
            }
            _ => {}
        }
    }
    false
}

fn protocol_cycle(env: &Env, id: DeclId) -> bool {
    let mut stack: Vec<TyId> = env
        .ty_info(id)
        .map(|t| t.conforms.clone())
        .unwrap_or_default();
    let mut seen = Vec::new();
    while let Some(c) = stack.pop() {
        let Ty::Named(d, _) = env.types.get(c) else {
            continue;
        };
        if *d == id {
            return true;
        }
        if !seen.contains(d) {
            seen.push(*d);
            stack.extend(
                env.ty_info(*d)
                    .map(|t| t.conforms.clone())
                    .unwrap_or_default(),
            );
        }
    }
    false
}
