// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Canonical dump of a Rust syntax tree and its errors (plan v10.3 §8.2).
//!
//! The Varde dumper (`compiler/ast_dump.varde`) must produce the same text
//! for the same tree. The format:
//!
//! - one line per node and per embedded record, indented two spaces per
//!   level, written `label: TEXT`;
//! - node lines start with `Item`, `Block`, `Expr.<Kind>`, `Pat.<Kind>` or
//!   `Type.<Kind>` followed by the span `@start..end`;
//! - scalar fields are written inline as `name=value` in declaration order;
//!   child records and nodes follow on their own lines in declaration order;
//! - an absent optional child is the line `label: -`, an absent optional
//!   identifier is `name=-`;
//! - identifiers are `"name"@start..end`, lists of identifiers
//!   `[a,b]`; integers are decimal; floats are `0x` and sixteen uppercase hex
//!   digits of the IEEE bits; strings are quoted with `\\`, `\"` and `\u{X}`
//!   (uppercase hex, no leading zeros) for bytes below 0x20 and 0x7F.
//!
//! Completeness is enforced by the compiler: every struct is destructured
//! with all fields named and every enum is matched without `_` or `..`, so a
//! new field or variant in `varde_syntax` does not build here (unused
//! bindings are warnings, and clippy runs with `-D warnings`).
//!
//! While dumping, the dumper records a feature for every enum variant
//! (`Enum::Variant`), every optional field (`Owner.field=Some|None`) and every
//! boolean field (`Owner.field=true|false`). `ast_universe` derives the full
//! set of features from `crates/varde-syntax/src/ast.rs`, so coverage tests
//! do not depend on a hand-written list.

use std::collections::BTreeSet;

use varde_syntax::{
    Arg, Arm, AssignOp, Attr, BinOp, Block, Case, CaseField, Closure, ClosureParam, Cond,
    ConstDecl, Diagnostic, Expr, ExprKind, ExtendDecl, Field, File, FnDecl, FnMods, GenericParam,
    Ident, Import, Item, ItemKind, Lang, Member, MemberKind, Param, PatArg, Pattern, PatternKind,
    ProtocolDecl, Span, Stmt, StrPart, Suggestion, Type, TypeDecl, TypeExpr, TypeKind, UnOp,
    UnitDecl,
};

/// `"text"` with the dump's escape rule.
pub fn quote(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            c if (c as u32) < 0x20 || c as u32 == 0x7F => {
                out.push_str(&format!("\\u{{{:X}}}", c as u32))
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn span(s: &Span) -> String {
    let Span { start, end } = s;
    format!("@{start}..{end}")
}

pub fn ident(i: &Ident) -> String {
    let Ident { name, span: s } = i;
    format!("{}{}", quote(name), span(s))
}

pub fn idents(list: &[Ident]) -> String {
    let parts: Vec<String> = list.iter().map(ident).collect();
    format!("[{}]", parts.join(","))
}

pub fn un_op(op: &UnOp) -> &'static str {
    match op {
        UnOp::Neg => "Neg",
        UnOp::Not => "Not",
        UnOp::BitNot => "BitNot",
        UnOp::Await => "Await",
        UnOp::Try => "Try",
        UnOp::TryOpt => "TryOpt",
        UnOp::TryForce => "TryForce",
        UnOp::Comptime => "Comptime",
    }
}

pub fn bin_op(op: &BinOp) -> &'static str {
    match op {
        BinOp::Coalesce => "Coalesce",
        BinOp::Or => "Or",
        BinOp::And => "And",
        BinOp::Eq => "Eq",
        BinOp::Ne => "Ne",
        BinOp::Lt => "Lt",
        BinOp::Le => "Le",
        BinOp::Gt => "Gt",
        BinOp::Ge => "Ge",
        BinOp::RangeExcl => "RangeExcl",
        BinOp::RangeIncl => "RangeIncl",
        BinOp::BitOr => "BitOr",
        BinOp::BitXor => "BitXor",
        BinOp::BitAnd => "BitAnd",
        BinOp::Shl => "Shl",
        BinOp::Shr => "Shr",
        BinOp::Add => "Add",
        BinOp::Sub => "Sub",
        BinOp::Mul => "Mul",
        BinOp::Div => "Div",
        BinOp::Rem => "Rem",
    }
}

pub fn assign_op(op: &AssignOp) -> &'static str {
    match op {
        AssignOp::Set => "Set",
        AssignOp::Add => "Add",
        AssignOp::Sub => "Sub",
        AssignOp::Mul => "Mul",
        AssignOp::Div => "Div",
        AssignOp::Rem => "Rem",
    }
}

pub fn type_kind(kind: &TypeKind) -> &'static str {
    match kind {
        TypeKind::Struct => "Struct",
        TypeKind::Class => "Class",
        TypeKind::Enum => "Enum",
    }
}

#[derive(Default)]
pub struct Dumper {
    pub out: String,
    pub features: BTreeSet<String>,
}

impl Dumper {
    pub fn new() -> Self {
        Self::default()
    }

    fn line(&mut self, depth: usize, label: &str, text: &str) {
        for _ in 0..depth {
            self.out.push_str("  ");
        }
        self.out.push_str(label);
        self.out.push_str(": ");
        self.out.push_str(text);
        self.out.push('\n');
    }

    fn feat(&mut self, feature: String) {
        self.features.insert(feature);
    }

    /// Records `owner.field=value` and returns `true` or `false`.
    fn flag(&mut self, owner: &str, field: &str, value: bool) -> &'static str {
        self.feat(format!("{owner}.{field}={value}"));
        if value { "true" } else { "false" }
    }

    fn presence(&mut self, owner: &str, field: &str, present: bool) {
        let which = if present { "Some" } else { "None" };
        self.feat(format!("{owner}.{field}={which}"));
    }

    fn opt_ident(&mut self, owner: &str, field: &str, value: &Option<Ident>) -> String {
        self.presence(owner, field, value.is_some());
        match value {
            Some(i) => ident(i),
            None => "-".to_string(),
        }
    }

    fn opt_ty(&mut self, depth: usize, label: &str, owner: &str, value: &Option<Type>) {
        self.presence(owner, label, value.is_some());
        match value {
            Some(t) => self.ty(depth, label, t),
            None => self.line(depth, label, "-"),
        }
    }

    fn opt_expr(
        &mut self,
        depth: usize,
        label: &str,
        owner: &str,
        field: &str,
        value: Option<&Expr>,
    ) {
        self.presence(owner, field, value.is_some());
        match value {
            Some(e) => self.expr(depth, label, e),
            None => self.line(depth, label, "-"),
        }
    }

    fn opt_block(&mut self, depth: usize, label: &str, owner: &str, value: &Option<Block>) {
        self.presence(owner, label, value.is_some());
        match value {
            Some(b) => self.block(depth, label, b),
            None => self.line(depth, label, "-"),
        }
    }

    // ---- file

    pub fn file(&mut self, f: &File) {
        let File {
            norwegian,
            imports,
            items,
        } = f;
        let n = self.flag("File", "norwegian", *norwegian);
        self.out.push_str(&format!("FILE norwegian={n}\n"));
        for (i, imp) in imports.iter().enumerate() {
            self.import(0, &format!("import[{i}]"), imp);
        }
        for (i, item) in items.iter().enumerate() {
            self.item(0, &format!("item[{i}]"), item);
        }
    }

    fn import(&mut self, depth: usize, label: &str, imp: &Import) {
        let Import { path, alias } = imp;
        let a = self.opt_ident("Import", "alias", alias);
        self.line(
            depth,
            label,
            &format!("Import path={} alias={a}", idents(path)),
        );
    }

    fn attr(&mut self, depth: usize, label: &str, attr: &Attr) {
        let Attr { name, args } = attr;
        self.line(depth, label, &format!("Attr name={}", ident(name)));
        for (i, arg) in args.iter().enumerate() {
            self.arg(depth + 1, &format!("arg[{i}]"), arg);
        }
    }

    fn arg(&mut self, depth: usize, label: &str, arg: &Arg) {
        let Arg { name, value } = arg;
        let n = self.opt_ident("Arg", "name", name);
        self.line(depth, label, &format!("Arg name={n}"));
        self.expr(depth + 1, "value", value);
    }

    fn item(&mut self, depth: usize, label: &str, item: &Item) {
        let Item {
            attrs,
            public,
            kind,
            span: s,
        } = item;
        let p = self.flag("Item", "public", *public);
        self.line(depth, label, &format!("Item {} public={p}", span(s)));
        for (i, attr) in attrs.iter().enumerate() {
            self.attr(depth + 1, &format!("attr[{i}]"), attr);
        }
        self.item_kind(depth + 1, "kind", kind);
    }

    fn item_kind(&mut self, depth: usize, label: &str, kind: &ItemKind) {
        match kind {
            ItemKind::Fn(f) => {
                self.feat("ItemKind::Fn".into());
                self.fn_decl(depth, label, "Fn", f);
            }
            ItemKind::Type(t) => {
                self.feat("ItemKind::Type".into());
                self.type_decl(depth, label, t);
            }
            ItemKind::Protocol(p) => {
                self.feat("ItemKind::Protocol".into());
                self.protocol_decl(depth, label, p);
            }
            ItemKind::Extend(e) => {
                self.feat("ItemKind::Extend".into());
                self.extend_decl(depth, label, e);
            }
            ItemKind::Const(c) => {
                self.feat("ItemKind::Const".into());
                self.const_decl(depth, label, c);
            }
            ItemKind::App(u) => {
                self.feat("ItemKind::App".into());
                self.unit_decl(depth, label, "App", u);
            }
            ItemKind::Component(u) => {
                self.feat("ItemKind::Component".into());
                self.unit_decl(depth, label, "Component", u);
            }
            ItemKind::Service(u) => {
                self.feat("ItemKind::Service".into());
                self.unit_decl(depth, label, "Service", u);
            }
            ItemKind::Compiler(u) => {
                self.feat("ItemKind::Compiler".into());
                self.unit_decl(depth, label, "Compiler", u);
            }
        }
    }

    fn fn_decl(&mut self, depth: usize, label: &str, tag: &str, f: &FnDecl) {
        let FnDecl {
            mods,
            name,
            generics,
            params,
            throws,
            ret,
            body,
        } = f;
        let FnMods {
            is_async,
            blocking,
            mutating,
            is_static,
            comptime,
        } = mods;
        let a = self.flag("FnMods", "is_async", *is_async);
        let b = self.flag("FnMods", "blocking", *blocking);
        let m = self.flag("FnMods", "mutating", *mutating);
        let s = self.flag("FnMods", "is_static", *is_static);
        let c = self.flag("FnMods", "comptime", *comptime);
        let t = self.flag("FnDecl", "throws", *throws);
        self.line(
            depth,
            label,
            &format!(
                "{tag} is_async={a} blocking={b} mutating={m} is_static={s} comptime={c} name={} throws={t}",
                ident(name)
            ),
        );
        for (i, g) in generics.iter().enumerate() {
            self.generic(depth + 1, &format!("generic[{i}]"), g);
        }
        for (i, p) in params.iter().enumerate() {
            self.param(depth + 1, &format!("param[{i}]"), p);
        }
        self.opt_ty(depth + 1, "ret", "FnDecl", ret);
        self.opt_block(depth + 1, "body", "FnDecl", body);
    }

    fn generic(&mut self, depth: usize, label: &str, g: &GenericParam) {
        let GenericParam { name, bounds } = g;
        self.line(depth, label, &format!("GenericParam name={}", ident(name)));
        for (i, b) in bounds.iter().enumerate() {
            self.ty(depth + 1, &format!("bound[{i}]"), b);
        }
    }

    fn param(&mut self, depth: usize, label: &str, p: &Param) {
        let Param { name, ty, default } = p;
        self.line(depth, label, &format!("Param name={}", ident(name)));
        self.ty(depth + 1, "ty", ty);
        self.opt_expr(depth + 1, "default", "Param", "default", default.as_ref());
    }

    fn type_decl(&mut self, depth: usize, label: &str, t: &TypeDecl) {
        let TypeDecl {
            kind,
            name,
            generics,
            conforms,
            cases,
            members,
        } = t;
        let k = type_kind(kind);
        self.feat(format!("TypeKind::{k}"));
        self.line(depth, label, &format!("Type kind={k} name={}", ident(name)));
        for (i, g) in generics.iter().enumerate() {
            self.generic(depth + 1, &format!("generic[{i}]"), g);
        }
        for (i, c) in conforms.iter().enumerate() {
            self.ty(depth + 1, &format!("conform[{i}]"), c);
        }
        for (i, c) in cases.iter().enumerate() {
            self.case(depth + 1, &format!("case[{i}]"), c);
        }
        for (i, m) in members.iter().enumerate() {
            self.member(depth + 1, &format!("member[{i}]"), m);
        }
    }

    fn case(&mut self, depth: usize, label: &str, c: &Case) {
        let Case { name, fields } = c;
        self.line(depth, label, &format!("Case name={}", ident(name)));
        for (i, f) in fields.iter().enumerate() {
            let CaseField { name, ty } = f;
            let n = self.opt_ident("CaseField", "name", name);
            self.line(
                depth + 1,
                &format!("field[{i}]"),
                &format!("CaseField name={n}"),
            );
            self.ty(depth + 2, "ty", ty);
        }
    }

    fn protocol_decl(&mut self, depth: usize, label: &str, p: &ProtocolDecl) {
        let ProtocolDecl {
            name,
            generics,
            conforms,
            fns,
            fn_attrs,
        } = p;
        self.line(depth, label, &format!("Protocol name={}", ident(name)));
        for (i, g) in generics.iter().enumerate() {
            self.generic(depth + 1, &format!("generic[{i}]"), g);
        }
        for (i, c) in conforms.iter().enumerate() {
            self.ty(depth + 1, &format!("conform[{i}]"), c);
        }
        for (i, f) in fns.iter().enumerate() {
            self.fn_decl(depth + 1, &format!("fn[{i}]"), "Fn", f);
        }
        for (i, attrs) in fn_attrs.iter().enumerate() {
            self.line(depth + 1, &format!("fn_attrs[{i}]"), "Attrs");
            for (j, attr) in attrs.iter().enumerate() {
                self.attr(depth + 2, &format!("attr[{j}]"), attr);
            }
        }
    }

    fn extend_decl(&mut self, depth: usize, label: &str, e: &ExtendDecl) {
        let ExtendDecl {
            target,
            conforms,
            members,
        } = e;
        self.line(depth, label, "Extend");
        self.ty(depth + 1, "target", target);
        for (i, c) in conforms.iter().enumerate() {
            self.ty(depth + 1, &format!("conform[{i}]"), c);
        }
        for (i, m) in members.iter().enumerate() {
            self.member(depth + 1, &format!("member[{i}]"), m);
        }
    }

    fn const_decl(&mut self, depth: usize, label: &str, c: &ConstDecl) {
        let ConstDecl { name, ty, value } = c;
        self.line(depth, label, &format!("Const name={}", ident(name)));
        self.opt_ty(depth + 1, "ty", "ConstDecl", ty);
        self.expr(depth + 1, "value", value);
    }

    fn unit_decl(&mut self, depth: usize, label: &str, tag: &str, u: &UnitDecl) {
        let UnitDecl {
            name,
            generics,
            params,
            members,
        } = u;
        self.line(depth, label, &format!("{tag} name={}", ident(name)));
        for (i, g) in generics.iter().enumerate() {
            self.generic(depth + 1, &format!("generic[{i}]"), g);
        }
        for (i, p) in params.iter().enumerate() {
            self.param(depth + 1, &format!("param[{i}]"), p);
        }
        for (i, m) in members.iter().enumerate() {
            self.member(depth + 1, &format!("member[{i}]"), m);
        }
    }

    fn member(&mut self, depth: usize, label: &str, m: &Member) {
        let Member {
            attrs,
            public,
            kind,
        } = m;
        let p = self.flag("Member", "public", *public);
        self.line(depth, label, &format!("Member public={p}"));
        for (i, attr) in attrs.iter().enumerate() {
            self.attr(depth + 1, &format!("attr[{i}]"), attr);
        }
        self.member_kind(depth + 1, "kind", kind);
    }

    fn member_kind(&mut self, depth: usize, label: &str, kind: &MemberKind) {
        match kind {
            MemberKind::Field(f) => {
                self.feat("MemberKind::Field".into());
                let Field {
                    weak,
                    mutable,
                    name,
                    ty,
                    init,
                } = f;
                let w = self.flag("Field", "weak", *weak);
                let m = self.flag("Field", "mutable", *mutable);
                self.line(
                    depth,
                    label,
                    &format!("Field weak={w} mutable={m} name={}", ident(name)),
                );
                self.opt_ty(depth + 1, "ty", "Field", ty);
                self.opt_expr(depth + 1, "init", "Field", "init", init.as_ref());
            }
            MemberKind::Fn(f) => {
                self.feat("MemberKind::Fn".into());
                self.fn_decl(depth, label, "Fn", f);
            }
            MemberKind::Const(c) => {
                self.feat("MemberKind::Const".into());
                self.const_decl(depth, label, c);
            }
            MemberKind::Uses(name, ty) => {
                self.feat("MemberKind::Uses".into());
                self.line(depth, label, &format!("Uses name={}", ident(name)));
                self.ty(depth + 1, "ty", ty);
            }
            MemberKind::View(body) => {
                self.feat("MemberKind::View".into());
                self.line(depth, label, "View");
                self.block(depth + 1, "body", body);
            }
            MemberKind::Message(f) => {
                self.feat("MemberKind::Message".into());
                self.fn_decl(depth, label, "Message", f);
            }
            MemberKind::Restart(policy) => {
                self.feat("MemberKind::Restart".into());
                self.line(depth, label, "Restart");
                self.expr(depth + 1, "policy", policy);
            }
        }
    }

    // ---- types

    pub fn ty(&mut self, depth: usize, label: &str, t: &Type) {
        let Type { kind, span: s } = t;
        let s = span(s);
        match kind {
            TypeExpr::Named { path, args } => {
                self.feat("TypeExpr::Named".into());
                self.line(
                    depth,
                    label,
                    &format!("Type.Named {s} path={}", idents(path)),
                );
                for (i, a) in args.iter().enumerate() {
                    self.ty(depth + 1, &format!("arg[{i}]"), a);
                }
            }
            TypeExpr::Array(elem) => {
                self.feat("TypeExpr::Array".into());
                self.line(depth, label, &format!("Type.Array {s}"));
                self.ty(depth + 1, "elem", elem);
            }
            TypeExpr::Dict(key, value) => {
                self.feat("TypeExpr::Dict".into());
                self.line(depth, label, &format!("Type.Dict {s}"));
                self.ty(depth + 1, "key", key);
                self.ty(depth + 1, "value", value);
            }
            TypeExpr::Tuple(items) => {
                self.feat("TypeExpr::Tuple".into());
                self.line(depth, label, &format!("Type.Tuple {s}"));
                for (i, item) in items.iter().enumerate() {
                    self.ty(depth + 1, &format!("item[{i}]"), item);
                }
            }
            TypeExpr::Fn {
                is_async,
                blocking,
                params,
                throws,
                ret,
            } => {
                self.feat("TypeExpr::Fn".into());
                let a = self.flag("TypeExpr::Fn", "is_async", *is_async);
                let b = self.flag("TypeExpr::Fn", "blocking", *blocking);
                let t = self.flag("TypeExpr::Fn", "throws", *throws);
                self.line(
                    depth,
                    label,
                    &format!("Type.Fn {s} is_async={a} blocking={b} throws={t}"),
                );
                for (i, p) in params.iter().enumerate() {
                    self.ty(depth + 1, &format!("param[{i}]"), p);
                }
                self.ty(depth + 1, "ret", ret);
            }
            TypeExpr::Optional(inner) => {
                self.feat("TypeExpr::Optional".into());
                self.line(depth, label, &format!("Type.Optional {s}"));
                self.ty(depth + 1, "inner", inner);
            }
        }
    }

    // ---- blocks and statements

    pub fn block(&mut self, depth: usize, label: &str, b: &Block) {
        let Block { stmts, span: s } = b;
        self.line(depth, label, &format!("Block {}", span(s)));
        for (i, stmt) in stmts.iter().enumerate() {
            self.stmt(depth + 1, &format!("stmt[{i}]"), stmt);
        }
    }

    fn stmt(&mut self, depth: usize, label: &str, stmt: &Stmt) {
        match stmt {
            Stmt::Let {
                mutable,
                pattern,
                ty,
                init,
            } => {
                self.feat("Stmt::Let".into());
                let m = self.flag("Stmt::Let", "mutable", *mutable);
                self.line(depth, label, &format!("Stmt.Let mutable={m}"));
                self.pat(depth + 1, "pattern", pattern);
                self.opt_ty(depth + 1, "ty", "Stmt::Let", ty);
                self.opt_expr(depth + 1, "init", "Stmt::Let", "init", init.as_ref());
            }
            Stmt::Return(value, s) => {
                self.feat("Stmt::Return".into());
                self.line(depth, label, &format!("Stmt.Return {}", span(s)));
                self.opt_expr(depth + 1, "value", "Stmt::Return", "0", value.as_ref());
            }
            Stmt::Break(s) => {
                self.feat("Stmt::Break".into());
                self.line(depth, label, &format!("Stmt.Break {}", span(s)));
            }
            Stmt::Continue(s) => {
                self.feat("Stmt::Continue".into());
                self.line(depth, label, &format!("Stmt.Continue {}", span(s)));
            }
            Stmt::Throw(value) => {
                self.feat("Stmt::Throw".into());
                self.line(depth, label, "Stmt.Throw");
                self.expr(depth + 1, "value", value);
            }
            Stmt::While { conds, body } => {
                self.feat("Stmt::While".into());
                self.line(depth, label, "Stmt.While");
                for (i, c) in conds.iter().enumerate() {
                    self.cond(depth + 1, &format!("cond[{i}]"), c);
                }
                self.block(depth + 1, "body", body);
            }
            Stmt::For { pattern, seq, body } => {
                self.feat("Stmt::For".into());
                self.line(depth, label, "Stmt.For");
                self.pat(depth + 1, "pattern", pattern);
                self.expr(depth + 1, "seq", seq);
                self.block(depth + 1, "body", body);
            }
            Stmt::Guard { conds, body } => {
                self.feat("Stmt::Guard".into());
                self.line(depth, label, "Stmt.Guard");
                for (i, c) in conds.iter().enumerate() {
                    self.cond(depth + 1, &format!("cond[{i}]"), c);
                }
                self.block(depth + 1, "body", body);
            }
            Stmt::Defer(body) => {
                self.feat("Stmt::Defer".into());
                self.line(depth, label, "Stmt.Defer");
                self.block(depth + 1, "body", body);
            }
            Stmt::Assign { target, op, value } => {
                self.feat("Stmt::Assign".into());
                let o = assign_op(op);
                self.feat(format!("AssignOp::{o}"));
                self.line(depth, label, &format!("Stmt.Assign op={o}"));
                self.expr(depth + 1, "target", target);
                self.expr(depth + 1, "value", value);
            }
            Stmt::Expr(e) => {
                self.feat("Stmt::Expr".into());
                self.line(depth, label, "Stmt.Expr");
                self.expr(depth + 1, "expr", e);
            }
        }
    }

    fn cond(&mut self, depth: usize, label: &str, c: &Cond) {
        match c {
            Cond::Let(pattern, value) => {
                self.feat("Cond::Let".into());
                self.line(depth, label, "Cond.Let");
                self.pat(depth + 1, "pattern", pattern);
                self.expr(depth + 1, "value", value);
            }
            Cond::Expr(e) => {
                self.feat("Cond::Expr".into());
                self.line(depth, label, "Cond.Expr");
                self.expr(depth + 1, "expr", e);
            }
        }
    }

    // ---- expressions

    pub fn expr(&mut self, depth: usize, label: &str, e: &Expr) {
        let Expr { kind, span: s } = e;
        let s = span(s);
        match kind {
            ExprKind::Error => {
                self.feat("ExprKind::Error".into());
                self.line(depth, label, &format!("Expr.Error {s}"));
            }
            ExprKind::Int(v) => {
                self.feat("ExprKind::Int".into());
                self.line(depth, label, &format!("Expr.Int {s} value={v}"));
            }
            ExprKind::Float(f) => {
                self.feat("ExprKind::Float".into());
                self.line(
                    depth,
                    label,
                    &format!("Expr.Float {s} bits=0x{:016X}", f.to_bits()),
                );
            }
            ExprKind::Str(parts) => {
                self.feat("ExprKind::Str".into());
                self.line(depth, label, &format!("Expr.Str {s}"));
                for (i, part) in parts.iter().enumerate() {
                    let l = format!("part[{i}]");
                    match part {
                        StrPart::Text(text) => {
                            self.feat("StrPart::Text".into());
                            self.line(depth + 1, &l, &format!("Text {}", quote(text)));
                        }
                        StrPart::Expr(e) => {
                            self.feat("StrPart::Expr".into());
                            self.line(depth + 1, &l, "Interp");
                            self.expr(depth + 2, "expr", e);
                        }
                    }
                }
            }
            ExprKind::Bool(v) => {
                self.feat("ExprKind::Bool".into());
                let b = self.flag("ExprKind::Bool", "0", *v);
                self.line(depth, label, &format!("Expr.Bool {s} value={b}"));
            }
            ExprKind::Nil => {
                self.feat("ExprKind::Nil".into());
                self.line(depth, label, &format!("Expr.Nil {s}"));
            }
            ExprKind::SelfRef => {
                self.feat("ExprKind::SelfRef".into());
                self.line(depth, label, &format!("Expr.SelfRef {s}"));
            }
            ExprKind::Ident(name) => {
                self.feat("ExprKind::Ident".into());
                self.line(
                    depth,
                    label,
                    &format!("Expr.Ident {s} name={}", quote(name)),
                );
            }
            ExprKind::Paren(inner) => {
                self.feat("ExprKind::Paren".into());
                self.line(depth, label, &format!("Expr.Paren {s}"));
                self.expr(depth + 1, "inner", inner);
            }
            ExprKind::Tuple(items) => {
                self.feat("ExprKind::Tuple".into());
                self.line(depth, label, &format!("Expr.Tuple {s}"));
                for (i, item) in items.iter().enumerate() {
                    self.expr(depth + 1, &format!("item[{i}]"), item);
                }
            }
            ExprKind::Array(items) => {
                self.feat("ExprKind::Array".into());
                self.line(depth, label, &format!("Expr.Array {s}"));
                for (i, item) in items.iter().enumerate() {
                    self.expr(depth + 1, &format!("item[{i}]"), item);
                }
            }
            ExprKind::Dict(pairs) => {
                self.feat("ExprKind::Dict".into());
                self.line(depth, label, &format!("Expr.Dict {s}"));
                for (i, (key, value)) in pairs.iter().enumerate() {
                    self.line(depth + 1, &format!("pair[{i}]"), "Pair");
                    self.expr(depth + 2, "key", key);
                    self.expr(depth + 2, "value", value);
                }
            }
            ExprKind::ImplicitMember(name) => {
                self.feat("ExprKind::ImplicitMember".into());
                self.line(
                    depth,
                    label,
                    &format!("Expr.ImplicitMember {s} name={}", ident(name)),
                );
            }
            ExprKind::Unary(op, operand) => {
                self.feat("ExprKind::Unary".into());
                let o = un_op(op);
                self.feat(format!("UnOp::{o}"));
                self.line(depth, label, &format!("Expr.Unary {s} op={o}"));
                self.expr(depth + 1, "operand", operand);
            }
            ExprKind::Binary(op, left, right) => {
                self.feat("ExprKind::Binary".into());
                let o = bin_op(op);
                self.feat(format!("BinOp::{o}"));
                self.line(depth, label, &format!("Expr.Binary {s} op={o}"));
                self.expr(depth + 1, "left", left);
                self.expr(depth + 1, "right", right);
            }
            ExprKind::Cast { expr, ty, optional } => {
                self.feat("ExprKind::Cast".into());
                let o = self.flag("ExprKind::Cast", "optional", *optional);
                self.line(depth, label, &format!("Expr.Cast {s} optional={o}"));
                self.expr(depth + 1, "expr", expr);
                self.ty(depth + 1, "ty", ty);
            }
            ExprKind::Is(expr, ty) => {
                self.feat("ExprKind::Is".into());
                self.line(depth, label, &format!("Expr.Is {s}"));
                self.expr(depth + 1, "expr", expr);
                self.ty(depth + 1, "ty", ty);
            }
            ExprKind::Call {
                callee,
                args,
                trailing,
            } => {
                self.feat("ExprKind::Call".into());
                self.line(depth, label, &format!("Expr.Call {s}"));
                self.expr(depth + 1, "callee", callee);
                for (i, arg) in args.iter().enumerate() {
                    self.arg(depth + 1, &format!("arg[{i}]"), arg);
                }
                self.presence("ExprKind::Call", "trailing", trailing.is_some());
                match trailing {
                    Some(c) => self.closure(depth + 1, "trailing", c),
                    None => self.line(depth + 1, "trailing", "-"),
                }
            }
            ExprKind::Index(base, index) => {
                self.feat("ExprKind::Index".into());
                self.line(depth, label, &format!("Expr.Index {s}"));
                self.expr(depth + 1, "base", base);
                self.expr(depth + 1, "index", index);
            }
            ExprKind::Member(base, name) => {
                self.feat("ExprKind::Member".into());
                self.line(
                    depth,
                    label,
                    &format!("Expr.Member {s} name={}", ident(name)),
                );
                self.expr(depth + 1, "base", base);
            }
            ExprKind::OptMember(base, name) => {
                self.feat("ExprKind::OptMember".into());
                self.line(
                    depth,
                    label,
                    &format!("Expr.OptMember {s} name={}", ident(name)),
                );
                self.expr(depth + 1, "base", base);
            }
            ExprKind::Force(inner) => {
                self.feat("ExprKind::Force".into());
                self.line(depth, label, &format!("Expr.Force {s}"));
                self.expr(depth + 1, "inner", inner);
            }
            ExprKind::If { conds, then, els } => {
                self.feat("ExprKind::If".into());
                self.line(depth, label, &format!("Expr.If {s}"));
                for (i, c) in conds.iter().enumerate() {
                    self.cond(depth + 1, &format!("cond[{i}]"), c);
                }
                self.block(depth + 1, "then", then);
                self.opt_expr(depth + 1, "els", "ExprKind::If", "els", els.as_deref());
            }
            ExprKind::Block(b) => {
                self.feat("ExprKind::Block".into());
                self.line(depth, label, &format!("Expr.Block {s}"));
                self.block(depth + 1, "block", b);
            }
            ExprKind::Match { subject, arms } => {
                self.feat("ExprKind::Match".into());
                self.line(depth, label, &format!("Expr.Match {s}"));
                self.expr(depth + 1, "subject", subject);
                for (i, arm) in arms.iter().enumerate() {
                    self.arm(depth + 1, &format!("arm[{i}]"), arm);
                }
            }
            ExprKind::Do { body, catches } => {
                self.feat("ExprKind::Do".into());
                self.line(depth, label, &format!("Expr.Do {s}"));
                self.block(depth + 1, "body", body);
                for (i, (pattern, block)) in catches.iter().enumerate() {
                    self.line(depth + 1, &format!("catch[{i}]"), "Catch");
                    self.presence("ExprKind::Do", "catches", pattern.is_some());
                    match pattern {
                        Some(p) => self.pat(depth + 2, "pattern", p),
                        None => self.line(depth + 2, "pattern", "-"),
                    }
                    self.block(depth + 2, "body", block);
                }
            }
            ExprKind::Closure(c) => {
                self.feat("ExprKind::Closure".into());
                self.line(depth, label, &format!("Expr.Closure {s}"));
                self.closure(depth + 1, "closure", c);
            }
        }
    }

    fn closure(&mut self, depth: usize, label: &str, c: &Closure) {
        let Closure { params, ret, body } = c;
        self.line(depth, label, "Closure");
        for (i, p) in params.iter().enumerate() {
            let ClosureParam { name, ty } = p;
            self.line(
                depth + 1,
                &format!("param[{i}]"),
                &format!("ClosureParam name={}", ident(name)),
            );
            self.opt_ty(depth + 2, "ty", "ClosureParam", ty);
        }
        self.opt_ty(depth + 1, "ret", "Closure", ret);
        self.block(depth + 1, "body", body);
    }

    fn arm(&mut self, depth: usize, label: &str, arm: &Arm) {
        let Arm {
            patterns,
            guard,
            body,
        } = arm;
        self.line(depth, label, "Arm");
        for (i, p) in patterns.iter().enumerate() {
            self.pat(depth + 1, &format!("pattern[{i}]"), p);
        }
        self.opt_expr(depth + 1, "guard", "Arm", "guard", guard.as_ref());
        self.expr(depth + 1, "body", body);
    }

    // ---- patterns

    pub fn pat(&mut self, depth: usize, label: &str, p: &Pattern) {
        let Pattern { kind, span: s } = p;
        let s = span(s);
        match kind {
            PatternKind::Wildcard => {
                self.feat("PatternKind::Wildcard".into());
                self.line(depth, label, &format!("Pat.Wildcard {s}"));
            }
            PatternKind::Literal(e) => {
                self.feat("PatternKind::Literal".into());
                self.line(depth, label, &format!("Pat.Literal {s}"));
                self.expr(depth + 1, "expr", e);
            }
            PatternKind::Range {
                low,
                high,
                inclusive,
            } => {
                self.feat("PatternKind::Range".into());
                let i = self.flag("PatternKind::Range", "inclusive", *inclusive);
                self.line(depth, label, &format!("Pat.Range {s} inclusive={i}"));
                self.expr(depth + 1, "low", low);
                self.expr(depth + 1, "high", high);
            }
            PatternKind::Bind(name) => {
                self.feat("PatternKind::Bind".into());
                self.line(depth, label, &format!("Pat.Bind {s} name={}", quote(name)));
            }
            PatternKind::Case { path, name, args } => {
                self.feat("PatternKind::Case".into());
                self.line(
                    depth,
                    label,
                    &format!("Pat.Case {s} path={} name={}", idents(path), ident(name)),
                );
                for (i, a) in args.iter().enumerate() {
                    let PatArg { label: l, pattern } = a;
                    let n = self.opt_ident("PatArg", "label", l);
                    self.line(
                        depth + 1,
                        &format!("arg[{i}]"),
                        &format!("PatArg label={n}"),
                    );
                    self.pat(depth + 2, "pattern", pattern);
                }
            }
            PatternKind::Tuple(items) => {
                self.feat("PatternKind::Tuple".into());
                self.line(depth, label, &format!("Pat.Tuple {s}"));
                for (i, item) in items.iter().enumerate() {
                    self.pat(depth + 1, &format!("item[{i}]"), item);
                }
            }
            PatternKind::Is(ty) => {
                self.feat("PatternKind::Is".into());
                self.line(depth, label, &format!("Pat.Is {s}"));
                self.ty(depth + 1, "ty", ty);
            }
        }
    }

    // ---- errors

    /// `ERRORS n`, then one line per error in list order:
    /// `ERR code line:col @s..e args=["…",…] sugg=- en="…" no="…"`, where a
    /// suggestion is written `sugg=@s..e"replacement"` and `args` are the
    /// parts of the English text that fill the `{}` of its catalogue entry.
    pub fn errors(&mut self, src: &str, errors: &[Diagnostic]) {
        self.out.push_str(&format!("ERRORS {}\n", errors.len()));
        for e in errors {
            let Diagnostic {
                span: s,
                message,
                suggestion,
            } = e;
            let (line, col) = varde_syntax::line_col(src, s.start);
            let sugg = match suggestion {
                None => "-".to_string(),
                Some(boxed) => {
                    let Suggestion {
                        span: at,
                        replacement,
                    } = &**boxed;
                    format!("{}{}", span(at), quote(replacement))
                }
            };
            let args: Vec<String> = message_args(message).iter().map(|a| quote(a)).collect();
            self.out.push_str(&format!(
                "ERR {} {line}:{col} {} args=[{}] sugg={sugg} en={} no={}\n",
                e.code(),
                span(s),
                args.join(","),
                quote(message),
                quote(&e.text(Lang::Norwegian))
            ));
        }
    }
}

/// The variable parts of `message` if it fits `template` (each `{}` is one
/// part). Written from the catalogue's rule in `varde_syntax::messages`:
/// literal parts are found from the left, and the last one must end the
/// message.
pub fn fit(template: &str, message: &str) -> Option<Vec<String>> {
    let mut parts = template.split("{}");
    let mut rest = message.strip_prefix(parts.next()?)?;
    let parts: Vec<&str> = parts.collect();
    let mut args = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        let at = if i + 1 == parts.len() {
            rest.len()
                .checked_sub(part.len())
                .filter(|&at| rest.is_char_boundary(at) && rest[at..] == **part)?
        } else {
            rest.find(part)?
        };
        args.push(rest[..at].to_string());
        rest = &rest[at + part.len()..];
    }
    rest.is_empty().then_some(args)
}

/// The arguments of an English message: the parts that fill the first
/// catalogue template it fits (the template `messages::lookup` uses).
pub fn message_args(message: &str) -> Vec<String> {
    varde_syntax::messages::catalogue()
        .find_map(|(_, english, _)| fit(english, message))
        .unwrap_or_default()
}

/// The AST dump of `file`.
pub fn dump_file(file: &File) -> String {
    let mut d = Dumper::new();
    d.file(file);
    d.out
}

/// The full canonical dump of `parse_all(src)`: the error list, then the tree.
pub fn dump_parse(src: &str) -> String {
    let (file, errors) = varde_syntax::parse_all(src);
    let mut d = Dumper::new();
    d.errors(src, &errors);
    d.file(&file);
    d.out
}

/// The features `file` exercises (see the module comment).
pub fn features(file: &File) -> BTreeSet<String> {
    let mut d = Dumper::new();
    d.file(file);
    d.features
}

/// Every feature the AST can exercise, read from the Rust source of
/// `varde_syntax::ast`: each enum variant, each `Option` field (`Some` and
/// `None`) and each `bool` field (`true` and `false`). Tuple fields are
/// numbered from 0. A field of the `File` and `FnMods`-style structs counts
/// like any other.
pub fn ast_universe(ast_rs: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    // (kind, name) of the item being read: kind is "struct" or "enum".
    let mut current: Option<(&str, String)> = None;
    // The struct-like enum variant being read, if any.
    let mut variant: Option<String> = None;
    let field = |out: &mut BTreeSet<String>, owner: &str, name: &str, ty: &str| {
        let ty = ty.trim().trim_end_matches(',').trim();
        if ty == "bool" {
            out.insert(format!("{owner}.{name}=true"));
            out.insert(format!("{owner}.{name}=false"));
        } else if ty.contains("Option<") {
            out.insert(format!("{owner}.{name}=Some"));
            out.insert(format!("{owner}.{name}=None"));
        }
    };
    for raw in ast_rs.lines() {
        let line = raw.trim_end();
        if let Some(rest) = line.strip_prefix("pub struct ") {
            let name = rest
                .trim_end_matches(" {")
                .trim_end_matches(';')
                .to_string();
            current = Some(("struct", name));
            continue;
        }
        if let Some(rest) = line.strip_prefix("pub enum ") {
            current = Some(("enum", rest.trim_end_matches(" {").to_string()));
            continue;
        }
        if line == "}" {
            current = None;
            variant = None;
            continue;
        }
        let Some((kind, owner)) = &current else {
            continue;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") || trimmed.starts_with('#') {
            continue;
        }
        match *kind {
            "struct" => {
                if let Some(rest) = trimmed.strip_prefix("pub ")
                    && let Some((name, ty)) = rest.split_once(':')
                {
                    field(&mut out, owner, name.trim(), ty);
                }
            }
            _ => {
                let indent = line.len() - line.trim_start().len();
                if indent == 4 {
                    if trimmed == "}," {
                        variant = None;
                        continue;
                    }
                    let end = trimmed
                        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
                        .unwrap_or(trimmed.len());
                    let name = &trimmed[..end];
                    let rest = &trimmed[end..];
                    out.insert(format!("{owner}::{name}"));
                    if rest.starts_with(" {") {
                        variant = Some(format!("{owner}::{name}"));
                    } else if let Some(inner) = rest.strip_prefix('(') {
                        let inner = inner.trim_end_matches(',').trim_end_matches(')');
                        for (i, ty) in split_top(inner).iter().enumerate() {
                            field(&mut out, &format!("{owner}::{name}"), &i.to_string(), ty);
                        }
                    }
                } else if indent == 8
                    && let Some(v) = &variant
                    && let Some((name, ty)) = trimmed.split_once(':')
                {
                    field(&mut out, v, name.trim(), ty);
                }
            }
        }
    }
    out
}

/// Splits `a, B<c, d>, (e, f)` at top-level commas.
fn split_top(text: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut current = String::new();
    for c in text.chars() {
        match c {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => depth -= 1,
            _ => {}
        }
        if c == ',' && depth == 0 {
            parts.push(std::mem::take(&mut current));
        } else {
            current.push(c);
        }
    }
    if !current.trim().is_empty() {
        parts.push(current);
    }
    parts
}
