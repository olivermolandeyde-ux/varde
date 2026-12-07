// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Canonical dump of the Rust type checker's result (plan v10.4 §4, D108,
//! D116).
//!
//! The Varde checker (`compiler/type_dump.varde` and the checker files)
//! must write the same text for the same program. Sections, in order, each
//! a header with a count and then one line per entry:
//!
//! - `ERRORS n`: the user file's errors, as the parser dump writes them
//!   (`ERR code line:col @s..e args=[…] sugg=… en="…" no="…"`);
//! - `STD_ERRORS n`: errors in the standard library, positions in the
//!   joined library text (always zero for a correct compiler);
//! - `DECLS n`: declarations, by id (`D #id …`), with indented detail lines;
//! - `GLOBALS n`: top-level names (`G "name" #id`), imported modules
//!   (`M "name"`), missing modules (`MISSING "name"`) and, with the
//!   library, the library declarations known by name (`K "name" #id`);
//! - `TYPES n`: expression types (`T file @s..e type`), sorted by key;
//! - `RES n`: resolved calls and references (`R file @s..e …`), sorted by
//!   key.
//!
//! Types are written as Rust's `Types::show` writes them, with every
//! declared name followed by its id (`Punkt#40<Int>`), so two declarations
//! with the same name never print alike (D116). Without the library
//! (`with_std == false`) only the user's part is written: declarations from
//! the first one in the user's file on, names that point to them, and
//! table entries of file 1.
//!
//! Completeness is enforced by the compiler as in `ast_dump.rs`: every
//! struct is destructured with all fields named and every enum is matched
//! without `_`, so a new field or variant in `varde_types` does not build
//! here.

use varde_syntax::{Block, Diagnostic, Expr, Span};
use varde_types::body::ExprTypes;
use varde_types::env::STD;
use varde_types::env::{
    CaseInfo, ConstInfo, Decl, Env, FieldInfo, FnInfo, Kind, ParamInfo, Res, TypeInfo,
};
use varde_types::ty::{DeclId, TyId};
use varde_types::{Checked, USER};

use crate::ast_dump::{Dumper, quote, span};

/// The standard library as one text, as `varde_types` joins it; library
/// error positions are counted in it.
pub fn std_source() -> String {
    [
        include_str!("../../../../std/prelude.varde"),
        include_str!("../../../../std/tindr.varde"),
    ]
    .concat()
}

fn kind(k: Kind) -> &'static str {
    match k {
        Kind::Struct => "struct",
        Kind::Class => "class",
        Kind::Enum => "enum",
        Kind::Protocol => "protocol",
        Kind::Handle => "handle",
        Kind::App => "app",
        Kind::Component => "component",
        Kind::Service => "service",
        Kind::Compiler => "compiler",
    }
}

fn id(d: DeclId) -> String {
    format!("#{}", d.0)
}

fn opt_id(d: Option<DeclId>) -> String {
    d.map_or("-".to_string(), id)
}

fn flag(b: bool) -> &'static str {
    if b { "1" } else { "0" }
}

fn opt_span(s: Option<Span>) -> String {
    s.map_or("-".to_string(), |s| span(&s))
}

fn expr_span(e: Option<&Expr>) -> String {
    opt_span(e.map(|e| e.span))
}

fn block_span(b: Option<&Block>) -> String {
    opt_span(b.map(|b| b.span))
}

/// Writes one checked program.
struct TypeDumper<'e, 'a> {
    env: &'e Env<'a>,
    out: String,
}

impl TypeDumper<'_, '_> {
    /// `ty` with every declared name followed by its id.
    fn ty(&self, ty: TyId) -> String {
        self.env
            .types
            .show(ty, &|d| format!("{}{}", self.env.name_of(d), id(d)))
    }

    fn opt_ty(&self, ty: Option<TyId>) -> String {
        ty.map_or("-".to_string(), |t| self.ty(t))
    }

    fn tys(&self, list: &[TyId]) -> String {
        let parts: Vec<String> = list.iter().map(|t| self.ty(*t)).collect();
        format!("[{}]", parts.join(","))
    }

    fn line(&mut self, text: &str) {
        self.out.push_str(text);
        self.out.push('\n');
    }

    fn decl(&mut self, at: DeclId, decl: &Decl) {
        match decl {
            Decl::Type(t) => self.type_info(at, t),
            Decl::Fn(f) => self.fn_info(at, f),
            Decl::Const(c) => self.const_info(at, c),
            Decl::Generic { name, bounds } => {
                let l = format!(
                    "D {} generic {} bounds={}",
                    id(at),
                    quote(name),
                    self.tys(bounds)
                );
                self.line(&l);
            }
        }
    }

    fn type_info(&mut self, at: DeclId, t: &TypeInfo) {
        let TypeInfo {
            name,
            kind: k,
            generics,
            fields,
            cases,
            members,
            conforms,
            uses,
            views,
            restart,
            file,
            span: s,
        } = t;
        let l = format!(
            "D {} type {} {} file={file} {}",
            id(at),
            kind(*k),
            quote(name),
            span(s)
        );
        self.line(&l);
        for g in generics {
            self.line(&format!("  generic {}", id(*g)));
        }
        for f in fields {
            let FieldInfo {
                name,
                ty,
                mutable,
                weak,
                state,
                init,
                span: s,
            } = f;
            let l = format!(
                "  field {} {} mut={} weak={} state={} init={} {}",
                quote(name),
                self.ty(*ty),
                flag(*mutable),
                flag(*weak),
                flag(*state),
                expr_span(*init),
                span(s)
            );
            self.line(&l);
        }
        for c in cases {
            let CaseInfo { name, fields } = c;
            let parts: Vec<String> = fields
                .iter()
                .map(|(label, ty)| {
                    format!(
                        "{}:{}",
                        label.as_deref().map_or("-".to_string(), quote),
                        self.ty(*ty)
                    )
                })
                .collect();
            let l = format!("  case {} [{}]", quote(name), parts.join(","));
            self.line(&l);
        }
        for (name, m) in members {
            let l = format!("  member {} {}", quote(name), id(*m));
            self.line(&l);
        }
        for c in conforms {
            let l = format!("  conforms {}", self.ty(*c));
            self.line(&l);
        }
        for (name, ty, s) in uses {
            let l = format!("  uses {} {} {}", quote(name), self.ty(*ty), span(s));
            self.line(&l);
        }
        for v in views {
            let l = format!("  view {}", span(&v.span));
            self.line(&l);
        }
        let l = format!("  restart {}", expr_span(*restart));
        self.line(&l);
    }

    fn fn_info(&mut self, at: DeclId, f: &FnInfo) {
        let FnInfo {
            name,
            owner,
            generics,
            params,
            ret,
            is_async,
            blocking,
            throws,
            mutating,
            is_static,
            comptime,
            builtin,
            message,
            property,
            receiver,
            body,
            file,
            span: s,
        } = f;
        let l = format!(
            "D {} fn {} owner={} file={file} {}",
            id(at),
            quote(name),
            opt_id(*owner),
            span(s)
        );
        self.line(&l);
        for g in generics {
            self.line(&format!("  generic {}", id(*g)));
        }
        for p in params {
            let ParamInfo { name, ty, default } = p;
            let l = format!(
                "  param {} {} default={}",
                quote(name),
                self.ty(*ty),
                expr_span(*default)
            );
            self.line(&l);
        }
        let l = format!(
            "  ret {} async={} blocking={} throws={} mutating={} static={} comptime={} builtin={} message={} property={} receiver={} body={}",
            self.ty(*ret),
            flag(*is_async),
            flag(*blocking),
            flag(*throws),
            flag(*mutating),
            flag(*is_static),
            flag(*comptime),
            flag(*builtin),
            flag(*message),
            flag(*property),
            self.opt_ty(*receiver),
            block_span(*body)
        );
        self.line(&l);
    }

    fn const_info(&mut self, at: DeclId, c: &ConstInfo) {
        let ConstInfo {
            name,
            owner,
            ty,
            value,
            file,
            span: s,
        } = c;
        let l = format!(
            "D {} const {} owner={} ty={} value={} file={file} {}",
            id(at),
            quote(name),
            opt_id(*owner),
            self.opt_ty(*ty),
            span(&value.span),
            span(s)
        );
        self.line(&l);
    }

    fn res(&self, r: &Res) -> String {
        match r {
            Res::Fn { id: f, subst } => {
                let mut pairs = subst.clone();
                pairs.sort_by_key(|(g, _)| *g);
                let parts: Vec<String> = pairs
                    .iter()
                    .map(|(g, t)| format!("{}={}", id(*g), self.ty(*t)))
                    .collect();
                format!("fn {} [{}]", id(*f), parts.join(","))
            }
            Res::Construct(t) => format!("construct {}", self.ty(*t)),
            Res::Case { ty, index } => format!("case {} {index}", self.ty(*ty)),
            Res::Convert(t) => format!("convert {}", self.ty(*t)),
            Res::Value => "value".to_string(),
        }
    }
}

/// The first declaration of the user's file: every id from it on was made
/// for the user's file (generic parameters of the library come earlier).
fn first_user_decl(env: &Env) -> usize {
    (0..env.decls.len())
        .find(|&i| env.decl_file(DeclId(i as u32)) == USER)
        .unwrap_or(env.decls.len())
}

/// The canonical dump of `checked`, the result of checking `src`.
pub fn dump_checked(src: &str, checked: &Checked, with_std: bool) -> String {
    let Checked {
        env,
        types,
        errors,
        std_errors,
    } = checked;
    dump_parts(src, env, types, errors, std_errors, with_std)
}

/// The dump of an environment, its expression types and its two error
/// lists.
pub fn dump_parts(
    src: &str,
    env: &Env,
    types: &ExprTypes,
    errors: &[Diagnostic],
    std_errors: &[Diagnostic],
    with_std: bool,
) -> String {
    let mut errs = Dumper::new();
    errs.errors(src, errors);
    let mut out = errs.out;
    let mut std = Dumper::new();
    std.errors(&std_source(), std_errors);
    out.push_str(&format!("STD_{}", std.out));

    let mut d = TypeDumper {
        env,
        out: String::new(),
    };
    let first = if with_std { 0 } else { first_user_decl(env) };
    let shown = |x: DeclId| x.0 as usize >= first;
    d.out
        .push_str(&format!("DECLS {}\n", env.decls.len() - first));
    for (i, decl) in env.decls.iter().enumerate().skip(first) {
        d.decl(DeclId(i as u32), decl);
    }

    let mut globals = Vec::new();
    for (name, g) in &env.globals {
        if shown(*g) {
            globals.push(format!("G {} {}", quote(name), id(*g)));
        }
    }
    for m in &env.modules {
        globals.push(format!("M {}", quote(m)));
    }
    for m in &env.missing_modules {
        globals.push(format!("MISSING {}", quote(m)));
    }
    if with_std {
        for (name, k) in &env.known {
            globals.push(format!("K {} {}", quote(name), id(*k)));
        }
    }
    d.out.push_str(&format!("GLOBALS {}\n", globals.len()));
    for g in globals {
        d.line(&g);
    }

    let file_shown = |f: usize| with_std || f == USER;
    let mut keys: Vec<_> = types.keys().filter(|k| file_shown(k.0)).collect();
    keys.sort();
    d.out.push_str(&format!("TYPES {}\n", keys.len()));
    for k in keys {
        let l = format!("T {} @{}..{} {}", k.0, k.1, k.2, d.ty(types[k]));
        d.line(&l);
    }

    let mut keys: Vec<_> = env.resolved.keys().filter(|k| file_shown(k.0)).collect();
    keys.sort();
    d.out.push_str(&format!("RES {}\n", keys.len()));
    for k in keys {
        let l = format!("R {} @{}..{} {}", k.0, k.1, k.2, d.res(&env.resolved[k]));
        d.line(&l);
    }
    out.push_str(&d.out);
    out
}

/// The dump of checking `src`, or `None` if it does not parse (only files
/// without syntax errors are checked, as in `varde_cli::check`).
pub fn dump_check(src: &str, with_std: bool) -> Option<String> {
    let (file, errors) = varde_syntax::parse_all(src);
    if !errors.is_empty() {
        return None;
    }
    let checked = varde_types::check_program(&file);
    Some(dump_checked(src, &checked, with_std))
}

/// Rust's `KNOWN` list (private in `check.rs`), read from its source text.
pub fn known_names() -> Vec<&'static str> {
    let src = include_str!("../../../varde-types/src/check.rs");
    let start = src.find("const KNOWN").expect("KNOWN");
    let end = start + src[start..].find("];").expect("end of KNOWN");
    src[start..end]
        .split('"')
        .skip(1)
        .step_by(2)
        .map(|s| &*Box::leak(s.to_string().into_boxed_str()))
        .collect()
}

/// The first two phases of `check_program` through the public `Env`
/// methods (plan §7, V10.4.3): declare and resolve the library, record the
/// known names, declare and resolve the user's file. The errors are split
/// and ordered as `check_program` does.
pub fn env_phases(user: &varde_syntax::File) -> (Env<'_>, Vec<Diagnostic>, Vec<Diagnostic>) {
    let mut env = Env::new();
    let std_pending = env.declare(STD, varde_types::std_file());
    for name in known_names() {
        if let Some(&id) = env.globals.get(name) {
            env.known.insert(name, id);
        }
    }
    env.resolve(STD, std_pending);
    let user_pending = env.declare(USER, user);
    env.resolve(USER, user_pending);
    let (mut errors, mut std_errors) = (Vec::new(), Vec::new());
    for e in std::mem::take(&mut env.errors) {
        if e.file == USER {
            errors.push(e.diagnostic)
        } else {
            std_errors.push(e.diagnostic)
        }
    }
    errors.sort_by_key(|d| d.span.start);
    if errors.len() > 50 {
        let at = errors[50].span;
        errors.truncate(50);
        errors.push(Diagnostic::new(at, "too many errors; stopping after 50"));
    }
    (env, errors, std_errors)
}

/// The dump after the declaration phases, or `None` if `src` does not
/// parse. There are no expression types yet.
pub fn dump_env_phases(src: &str, with_std: bool) -> Option<String> {
    let (file, errors) = varde_syntax::parse_all(src);
    if !errors.is_empty() {
        return None;
    }
    let (env, errors, std_errors) = env_phases(&file);
    Some(dump_parts(
        src,
        &env,
        &ExprTypes::new(),
        &errors,
        &std_errors,
        with_std,
    ))
}
