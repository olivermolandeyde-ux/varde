// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Turns a Rust syntax tree into Varde code that builds the same arena
//! (plan v10.3 §8.2, "Dumperen bevises før parseren").
//!
//! The generated code only constructs values of the schema in
//! `compiler/ast.varde`; it does no parsing. Nodes are appended bottom-up
//! (children first, in declaration order), which is the numbering the
//! invariants in `ast_check.varde` require. Every struct is destructured with
//! all fields named and every enum is matched without `_`, like the Rust
//! dumper, so a schema change in `varde_syntax` does not build here until
//! the generator covers it.
//!
//! The helpers the generated code uses are in `PRELUDE`: `Bygger` collects
//! the nodes, and `xi`/`xb`/`xe`/`xp`/`xt` make typed ids, `xn` an `Ident`
//! and `xs` a `Span`.

use varde_syntax::{
    Arg, Arm, AssignOp, Attr, BinOp, Block, Case, CaseField, Closure, ClosureParam, Cond,
    ConstDecl, Expr, ExprKind, ExtendDecl, Field, File, FnDecl, FnMods, GenericParam, Ident,
    Import, Item, ItemKind, Member, MemberKind, Param, PatArg, Pattern, PatternKind, ProtocolDecl,
    Span, Stmt, StrPart, Type, TypeDecl, TypeExpr, TypeKind, UnOp, UnitDecl,
};

/// Helpers for the generated code. Part of every generated driver.
pub const PRELUDE: &str = "class Bygger {
    var nodes: [Node] = []

    fn n(s: Int, e: Int, kind: NodeKind) {
        self.nodes.leggTil(Node(span: Span(start: s, end: e), kind: kind))
    }
}

fn xi(n: Int) -> ItemId {
    ItemId(node: n)
}

fn xb(n: Int) -> BlockId {
    BlockId(node: n)
}

fn xe(n: Int) -> ExprId {
    ExprId(node: n)
}

fn xp(n: Int) -> PatId {
    PatId(node: n)
}

fn xt(n: Int) -> TypeId {
    TypeId(node: n)
}

fn xs(s: Int, e: Int) -> Span {
    Span(start: s, end: e)
}

fn xn(name: String, s: Int, e: Int) -> Ident {
    Ident(name: name, span: Span(start: s, end: e))
}
";

/// A Varde string literal for any text.
pub fn varde_string(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\0' => out.push_str("\\0"),
            c if (c as u32) < 0x20 || c as u32 == 0x7F => {
                out.push_str(&format!("\\u{{{:X}}}", c as u32))
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn b(v: bool) -> &'static str {
    if v { "true" } else { "false" }
}

fn span(s: &Span) -> String {
    let Span { start, end } = s;
    format!("xs({start}, {end})")
}

fn ident(i: &Ident) -> String {
    let Ident { name, span } = i;
    format!("xn({}, {}, {})", varde_string(name), span.start, span.end)
}

fn opt_ident(i: &Option<Ident>) -> String {
    i.as_ref().map_or("nil".to_string(), ident)
}

fn idents(list: &[Ident]) -> String {
    list_of(list.iter().map(ident))
}

fn list_of(items: impl Iterator<Item = String>) -> String {
    format!("[{}]", items.collect::<Vec<_>>().join(", "))
}

fn un_op(op: &UnOp) -> &'static str {
    match op {
        UnOp::Neg => "UnOp.neg",
        UnOp::Not => "UnOp.not",
        UnOp::BitNot => "UnOp.bitNot",
        UnOp::Await => "UnOp.awaitOp",
        UnOp::Try => "UnOp.tryOp",
        UnOp::TryOpt => "UnOp.tryOpt",
        UnOp::TryForce => "UnOp.tryForce",
        UnOp::Comptime => "UnOp.comptimeOp",
    }
}

fn bin_op(op: &BinOp) -> &'static str {
    match op {
        BinOp::Coalesce => "BinOp.coalesce",
        BinOp::Or => "BinOp.or",
        BinOp::And => "BinOp.and",
        BinOp::Eq => "BinOp.eq",
        BinOp::Ne => "BinOp.ne",
        BinOp::Lt => "BinOp.lt",
        BinOp::Le => "BinOp.le",
        BinOp::Gt => "BinOp.gt",
        BinOp::Ge => "BinOp.ge",
        BinOp::RangeExcl => "BinOp.rangeExcl",
        BinOp::RangeIncl => "BinOp.rangeIncl",
        BinOp::BitOr => "BinOp.bitOr",
        BinOp::BitXor => "BinOp.bitXor",
        BinOp::BitAnd => "BinOp.bitAnd",
        BinOp::Shl => "BinOp.shl",
        BinOp::Shr => "BinOp.shr",
        BinOp::Add => "BinOp.add",
        BinOp::Sub => "BinOp.sub",
        BinOp::Mul => "BinOp.mul",
        BinOp::Div => "BinOp.div",
        BinOp::Rem => "BinOp.rem",
    }
}

fn assign_op(op: &AssignOp) -> &'static str {
    match op {
        AssignOp::Set => "AssignOp.set",
        AssignOp::Add => "AssignOp.add",
        AssignOp::Sub => "AssignOp.sub",
        AssignOp::Mul => "AssignOp.mul",
        AssignOp::Div => "AssignOp.div",
        AssignOp::Rem => "AssignOp.rem",
    }
}

fn type_kind(kind: &TypeKind) -> &'static str {
    match kind {
        TypeKind::Struct => "TypeKind.structKind",
        TypeKind::Class => "TypeKind.classKind",
        TypeKind::Enum => "TypeKind.enumKind",
    }
}

/// Generates the node statements for one tree.
#[derive(Default)]
pub struct Generator {
    /// One `b.n(start, end, kind)` call per node, in id order.
    pub nodes: Vec<String>,
}

impl Generator {
    fn push(&mut self, s: &Span, kind: String) -> usize {
        let id = self.nodes.len();
        self.nodes
            .push(format!("b.n({}, {}, {kind})", s.start, s.end));
        id
    }

    fn opt_ty(&mut self, t: &Option<Type>) -> String {
        match t {
            Some(t) => format!("xt({})", self.ty(t)),
            None => "nil".to_string(),
        }
    }

    fn opt_expr(&mut self, e: Option<&Expr>) -> String {
        match e {
            Some(e) => format!("xe({})", self.expr(e)),
            None => "nil".to_string(),
        }
    }

    fn types(&mut self, list: &[Type]) -> String {
        let ids: Vec<String> = list.iter().map(|t| format!("xt({})", self.ty(t))).collect();
        format!("[{}]", ids.join(", "))
    }

    fn exprs(&mut self, list: &[Expr]) -> String {
        let ids: Vec<String> = list
            .iter()
            .map(|e| format!("xe({})", self.expr(e)))
            .collect();
        format!("[{}]", ids.join(", "))
    }

    fn pats(&mut self, list: &[Pattern]) -> String {
        let ids: Vec<String> = list
            .iter()
            .map(|p| format!("xp({})", self.pat(p)))
            .collect();
        format!("[{}]", ids.join(", "))
    }

    // ---- file

    /// `Ast(...)` for `file`, after the nodes are generated.
    pub fn file(&mut self, f: &File) -> String {
        let File {
            norwegian,
            imports,
            items,
        } = f;
        let imports = list_of(imports.iter().map(|i| {
            let Import { path, alias } = i;
            format!(
                "Import(path: {}, alias: {})",
                idents(path),
                opt_ident(alias)
            )
        }));
        let ids: Vec<String> = items
            .iter()
            .map(|i| format!("xi({})", self.item(i)))
            .collect();
        format!(
            "Ast(norwegian: {}, imports: {imports}, items: [{}], nodes: b.nodes)",
            b(*norwegian),
            ids.join(", ")
        )
    }

    fn attrs(&mut self, list: &[Attr]) -> String {
        let parts: Vec<String> = list
            .iter()
            .map(|a| {
                let Attr { name, args } = a;
                let args = self.args(args);
                format!("Attr(name: {}, args: {args})", ident(name))
            })
            .collect();
        format!("[{}]", parts.join(", "))
    }

    fn args(&mut self, list: &[Arg]) -> String {
        let parts: Vec<String> = list
            .iter()
            .map(|a| {
                let Arg { name, value } = a;
                let v = self.expr(value);
                format!("Arg(name: {}, value: xe({v}))", opt_ident(name))
            })
            .collect();
        format!("[{}]", parts.join(", "))
    }

    fn item(&mut self, item: &Item) -> usize {
        let Item {
            attrs,
            public,
            kind,
            span: s,
        } = item;
        let attrs = self.attrs(attrs);
        let kind = match kind {
            ItemKind::Fn(f) => format!("ItemKind.fnItem({})", self.fn_decl(f)),
            ItemKind::Type(t) => format!("ItemKind.typeItem({})", self.type_decl(t)),
            ItemKind::Protocol(p) => format!("ItemKind.protocolItem({})", self.protocol_decl(p)),
            ItemKind::Extend(e) => format!("ItemKind.extendItem({})", self.extend_decl(e)),
            ItemKind::Const(c) => format!("ItemKind.constItem({})", self.const_decl(c)),
            ItemKind::App(u) => format!("ItemKind.appItem({})", self.unit_decl(u)),
            ItemKind::Component(u) => format!("ItemKind.componentItem({})", self.unit_decl(u)),
            ItemKind::Service(u) => format!("ItemKind.serviceItem({})", self.unit_decl(u)),
            ItemKind::Compiler(u) => format!("ItemKind.compilerItem({})", self.unit_decl(u)),
        };
        self.push(
            s,
            format!(
                "NodeKind.itemNode(Item(attrs: {attrs}, public: {}, kind: {kind}))",
                b(*public)
            ),
        )
    }

    fn fn_decl(&mut self, f: &FnDecl) -> String {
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
        let generics = self.generics(generics);
        let params = self.params(params);
        let ret = self.opt_ty(ret);
        let body = match body {
            Some(blk) => format!("xb({})", self.block(blk)),
            None => "nil".to_string(),
        };
        format!(
            "FnDecl(mods: FnMods(is_async: {}, is_blocking: {}, is_mutating: {}, is_static: {}, is_comptime: {}), name: {}, generics: {generics}, params: {params}, is_throwing: {}, ret: {ret}, body: {body})",
            b(*is_async),
            b(*blocking),
            b(*mutating),
            b(*is_static),
            b(*comptime),
            ident(name),
            b(*throws)
        )
    }

    fn generics(&mut self, list: &[GenericParam]) -> String {
        let parts: Vec<String> = list
            .iter()
            .map(|g| {
                let GenericParam { name, bounds } = g;
                let bounds = self.types(bounds);
                format!("GenericParam(name: {}, bounds: {bounds})", ident(name))
            })
            .collect();
        format!("[{}]", parts.join(", "))
    }

    fn params(&mut self, list: &[Param]) -> String {
        let parts: Vec<String> = list
            .iter()
            .map(|p| {
                let Param { name, ty, default } = p;
                let t = self.ty(ty);
                let d = self.opt_expr(default.as_ref());
                format!("Param(name: {}, ty: xt({t}), default: {d})", ident(name))
            })
            .collect();
        format!("[{}]", parts.join(", "))
    }

    fn type_decl(&mut self, t: &TypeDecl) -> String {
        let TypeDecl {
            kind,
            name,
            generics,
            conforms,
            cases,
            members,
        } = t;
        let generics = self.generics(generics);
        let conforms = self.types(conforms);
        let cases: Vec<String> = cases
            .iter()
            .map(|c| {
                let Case { name, fields } = c;
                let fields: Vec<String> = fields
                    .iter()
                    .map(|f| {
                        let CaseField { name, ty } = f;
                        let t = self.ty(ty);
                        format!("CaseField(name: {}, ty: xt({t}))", opt_ident(name))
                    })
                    .collect();
                format!(
                    "Case(name: {}, fields: [{}])",
                    ident(name),
                    fields.join(", ")
                )
            })
            .collect();
        let members = self.members(members);
        format!(
            "TypeDecl(kind: {}, name: {}, generics: {generics}, conforms: {conforms}, cases: [{}], members: {members})",
            type_kind(kind),
            ident(name),
            cases.join(", ")
        )
    }

    fn protocol_decl(&mut self, p: &ProtocolDecl) -> String {
        let ProtocolDecl {
            name,
            generics,
            conforms,
            fns,
            fn_attrs,
        } = p;
        let generics = self.generics(generics);
        let conforms = self.types(conforms);
        let fns: Vec<String> = fns.iter().map(|f| self.fn_decl(f)).collect();
        let fn_attrs: Vec<String> = fn_attrs.iter().map(|a| self.attrs(a)).collect();
        format!(
            "ProtocolDecl(name: {}, generics: {generics}, conforms: {conforms}, fns: [{}], fn_attrs: [{}])",
            ident(name),
            fns.join(", "),
            fn_attrs.join(", ")
        )
    }

    fn extend_decl(&mut self, e: &ExtendDecl) -> String {
        let ExtendDecl {
            target,
            conforms,
            members,
        } = e;
        let target = self.ty(target);
        let conforms = self.types(conforms);
        let members = self.members(members);
        format!("ExtendDecl(target: xt({target}), conforms: {conforms}, members: {members})")
    }

    fn const_decl(&mut self, c: &ConstDecl) -> String {
        let ConstDecl { name, ty, value } = c;
        let ty = self.opt_ty(ty);
        let v = self.expr(value);
        format!("ConstDecl(name: {}, ty: {ty}, value: xe({v}))", ident(name))
    }

    fn unit_decl(&mut self, u: &UnitDecl) -> String {
        let UnitDecl {
            name,
            generics,
            params,
            members,
        } = u;
        let generics = self.generics(generics);
        let params = self.params(params);
        let members = self.members(members);
        format!(
            "UnitDecl(name: {}, generics: {generics}, params: {params}, members: {members})",
            ident(name)
        )
    }

    fn members(&mut self, list: &[Member]) -> String {
        let parts: Vec<String> = list.iter().map(|m| self.member(m)).collect();
        format!("[{}]", parts.join(", "))
    }

    fn member(&mut self, m: &Member) -> String {
        let Member {
            attrs,
            public,
            kind,
        } = m;
        let attrs = self.attrs(attrs);
        let kind = match kind {
            MemberKind::Field(f) => {
                let Field {
                    weak,
                    mutable,
                    name,
                    ty,
                    init,
                } = f;
                let ty = self.opt_ty(ty);
                let init = self.opt_expr(init.as_ref());
                format!(
                    "MemberKind.fieldMember(Field(is_weak: {}, mutable: {}, name: {}, ty: {ty}, init: {init}))",
                    b(*weak),
                    b(*mutable),
                    ident(name)
                )
            }
            MemberKind::Fn(f) => format!("MemberKind.fnMember({})", self.fn_decl(f)),
            MemberKind::Const(c) => format!("MemberKind.constMember({})", self.const_decl(c)),
            MemberKind::Uses(name, ty) => {
                let t = self.ty(ty);
                format!("MemberKind.usesMember(name: {}, ty: xt({t}))", ident(name))
            }
            MemberKind::View(body) => {
                format!("MemberKind.viewMember(body: xb({}))", self.block(body))
            }
            MemberKind::Message(f) => format!("MemberKind.messageMember({})", self.fn_decl(f)),
            MemberKind::Restart(policy) => {
                format!(
                    "MemberKind.restartMember(policy: xe({}))",
                    self.expr(policy)
                )
            }
        };
        format!(
            "Member(attrs: {attrs}, public: {}, kind: {kind})",
            b(*public)
        )
    }

    // ---- types

    fn ty(&mut self, t: &Type) -> usize {
        let Type { kind, span: s } = t;
        let kind = match kind {
            TypeExpr::Named { path, args } => {
                let args = self.types(args);
                format!("TypeExpr.namedType(path: {}, args: {args})", idents(path))
            }
            TypeExpr::Array(elem) => format!("TypeExpr.arrayType(elem: xt({}))", self.ty(elem)),
            TypeExpr::Dict(key, value) => {
                let k = self.ty(key);
                let v = self.ty(value);
                format!("TypeExpr.dictType(key: xt({k}), value: xt({v}))")
            }
            TypeExpr::Tuple(items) => format!("TypeExpr.tupleType(items: {})", self.types(items)),
            TypeExpr::Fn {
                is_async,
                blocking,
                params,
                throws,
                ret,
            } => {
                let params = self.types(params);
                let r = self.ty(ret);
                format!(
                    "TypeExpr.fnType(is_async: {}, is_blocking: {}, params: {params}, is_throwing: {}, ret: xt({r}))",
                    b(*is_async),
                    b(*blocking),
                    b(*throws)
                )
            }
            TypeExpr::Optional(inner) => {
                format!("TypeExpr.optionalType(inner: xt({}))", self.ty(inner))
            }
        };
        self.push(s, format!("NodeKind.typeNode({kind})"))
    }

    // ---- blocks and statements

    fn block(&mut self, blk: &Block) -> usize {
        let Block { stmts, span: s } = blk;
        let stmts: Vec<String> = stmts.iter().map(|st| self.stmt(st)).collect();
        self.push(
            s,
            format!("NodeKind.blockNode(Block(stmts: [{}]))", stmts.join(", ")),
        )
    }

    fn stmt(&mut self, st: &Stmt) -> String {
        match st {
            Stmt::Let {
                mutable,
                pattern,
                ty,
                init,
            } => {
                let p = self.pat(pattern);
                let ty = self.opt_ty(ty);
                let init = self.opt_expr(init.as_ref());
                format!(
                    "Stmt.letStmt(mutable: {}, pattern: xp({p}), ty: {ty}, init: {init})",
                    b(*mutable)
                )
            }
            Stmt::Return(value, s) => {
                let v = self.opt_expr(value.as_ref());
                format!("Stmt.returnStmt(value: {v}, span: {})", span(s))
            }
            Stmt::Break(s) => format!("Stmt.breakStmt(span: {})", span(s)),
            Stmt::Continue(s) => format!("Stmt.continueStmt(span: {})", span(s)),
            Stmt::Throw(value) => format!("Stmt.throwStmt(value: xe({}))", self.expr(value)),
            Stmt::While { conds, body } => {
                let conds = self.conds(conds);
                let body = self.block(body);
                format!("Stmt.whileStmt(conds: {conds}, body: xb({body}))")
            }
            Stmt::For { pattern, seq, body } => {
                let p = self.pat(pattern);
                let s = self.expr(seq);
                let body = self.block(body);
                format!("Stmt.forStmt(pattern: xp({p}), seq: xe({s}), body: xb({body}))")
            }
            Stmt::Guard { conds, body } => {
                let conds = self.conds(conds);
                let body = self.block(body);
                format!("Stmt.guardStmt(conds: {conds}, body: xb({body}))")
            }
            Stmt::Defer(body) => format!("Stmt.deferStmt(body: xb({}))", self.block(body)),
            Stmt::Assign { target, op, value } => {
                let t = self.expr(target);
                let v = self.expr(value);
                format!(
                    "Stmt.assignStmt(target: xe({t}), op: {}, value: xe({v}))",
                    assign_op(op)
                )
            }
            Stmt::Expr(e) => format!("Stmt.exprStmt(expr: xe({}))", self.expr(e)),
        }
    }

    fn conds(&mut self, list: &[Cond]) -> String {
        let parts: Vec<String> = list
            .iter()
            .map(|c| match c {
                Cond::Let(pattern, value) => {
                    let p = self.pat(pattern);
                    let v = self.expr(value);
                    format!("Cond.letCond(pattern: xp({p}), value: xe({v}))")
                }
                Cond::Expr(e) => format!("Cond.exprCond(expr: xe({}))", self.expr(e)),
            })
            .collect();
        format!("[{}]", parts.join(", "))
    }

    // ---- expressions

    fn expr(&mut self, e: &Expr) -> usize {
        let Expr { kind, span: s } = e;
        let kind = match kind {
            ExprKind::Error => "ExprKind.errorExpr".to_string(),
            ExprKind::Int(v) => format!("ExprKind.intLit(value: {v})"),
            ExprKind::Float(f) => format!("ExprKind.floatLit(bits: {})", f.to_bits()),
            ExprKind::Str(parts) => {
                let parts: Vec<String> = parts
                    .iter()
                    .map(|p| match p {
                        StrPart::Text(text) => format!("StrSeg.text({})", varde_string(text)),
                        StrPart::Expr(e) => format!("StrSeg.interp(expr: xe({}))", self.expr(e)),
                    })
                    .collect();
                format!("ExprKind.strLit(parts: [{}])", parts.join(", "))
            }
            ExprKind::Bool(v) => format!("ExprKind.boolLit(value: {})", b(*v)),
            ExprKind::Nil => "ExprKind.nilLit".to_string(),
            ExprKind::SelfRef => "ExprKind.selfRef".to_string(),
            ExprKind::Ident(name) => format!("ExprKind.identExpr(name: {})", varde_string(name)),
            ExprKind::Paren(inner) => format!("ExprKind.paren(inner: xe({}))", self.expr(inner)),
            ExprKind::Tuple(items) => format!("ExprKind.tupleExpr(items: {})", self.exprs(items)),
            ExprKind::Array(items) => format!("ExprKind.arrayExpr(items: {})", self.exprs(items)),
            ExprKind::Dict(pairs) => {
                let parts: Vec<String> = pairs
                    .iter()
                    .map(|(key, value)| {
                        let k = self.expr(key);
                        let v = self.expr(value);
                        format!("DictPair(key: xe({k}), value: xe({v}))")
                    })
                    .collect();
                format!("ExprKind.dictExpr(pairs: [{}])", parts.join(", "))
            }
            ExprKind::ImplicitMember(name) => {
                format!("ExprKind.implicitMember(name: {})", ident(name))
            }
            ExprKind::Unary(op, operand) => {
                let o = self.expr(operand);
                format!("ExprKind.unary(op: {}, operand: xe({o}))", un_op(op))
            }
            ExprKind::Binary(op, left, right) => {
                let l = self.expr(left);
                let r = self.expr(right);
                format!(
                    "ExprKind.binary(op: {}, left: xe({l}), right: xe({r}))",
                    bin_op(op)
                )
            }
            ExprKind::Cast { expr, ty, optional } => {
                let x = self.expr(expr);
                let t = self.ty(ty);
                format!(
                    "ExprKind.cast(expr: xe({x}), ty: xt({t}), optional: {})",
                    b(*optional)
                )
            }
            ExprKind::Is(expr, ty) => {
                let x = self.expr(expr);
                let t = self.ty(ty);
                format!("ExprKind.isExpr(expr: xe({x}), ty: xt({t}))")
            }
            ExprKind::Call {
                callee,
                args,
                trailing,
            } => {
                let c = self.expr(callee);
                let args = self.args(args);
                let trailing = match trailing {
                    Some(cl) => self.closure(cl),
                    None => "nil".to_string(),
                };
                format!("ExprKind.call(callee: xe({c}), args: {args}, trailing: {trailing})")
            }
            ExprKind::Index(base, index) => {
                let x = self.expr(base);
                let i = self.expr(index);
                format!("ExprKind.index(base: xe({x}), index: xe({i}))")
            }
            ExprKind::Member(base, name) => {
                let x = self.expr(base);
                format!("ExprKind.member(base: xe({x}), name: {})", ident(name))
            }
            ExprKind::OptMember(base, name) => {
                let x = self.expr(base);
                format!("ExprKind.optMember(base: xe({x}), name: {})", ident(name))
            }
            ExprKind::Force(inner) => format!("ExprKind.force(inner: xe({}))", self.expr(inner)),
            ExprKind::If { conds, then, els } => {
                let conds = self.conds(conds);
                let t = self.block(then);
                let els = self.opt_expr(els.as_deref());
                format!("ExprKind.ifExpr(conds: {conds}, then: xb({t}), els: {els})")
            }
            ExprKind::Block(blk) => format!("ExprKind.blockExpr(block: xb({}))", self.block(blk)),
            ExprKind::Match { subject, arms } => {
                let x = self.expr(subject);
                let arms: Vec<String> = arms.iter().map(|a| self.arm(a)).collect();
                format!(
                    "ExprKind.matchExpr(subject: xe({x}), arms: [{}])",
                    arms.join(", ")
                )
            }
            ExprKind::Do { body, catches } => {
                let body = self.block(body);
                let catches: Vec<String> = catches
                    .iter()
                    .map(|(pattern, blk)| {
                        let p = match pattern {
                            Some(p) => format!("xp({})", self.pat(p)),
                            None => "nil".to_string(),
                        };
                        let c = self.block(blk);
                        format!("Catch(pattern: {p}, body: xb({c}))")
                    })
                    .collect();
                format!(
                    "ExprKind.doExpr(body: xb({body}), catches: [{}])",
                    catches.join(", ")
                )
            }
            ExprKind::Closure(cl) => {
                format!("ExprKind.closureExpr(closure: {})", self.closure(cl))
            }
        };
        self.push(s, format!("NodeKind.exprNode({kind})"))
    }

    fn closure(&mut self, c: &Closure) -> String {
        let Closure { params, ret, body } = c;
        let params: Vec<String> = params
            .iter()
            .map(|p| {
                let ClosureParam { name, ty } = p;
                let t = self.opt_ty(ty);
                format!("ClosureParam(name: {}, ty: {t})", ident(name))
            })
            .collect();
        let ret = self.opt_ty(ret);
        let body = self.block(body);
        format!(
            "Closure(params: [{}], ret: {ret}, body: xb({body}))",
            params.join(", ")
        )
    }

    fn arm(&mut self, a: &Arm) -> String {
        let Arm {
            patterns,
            guard,
            body,
        } = a;
        let patterns = self.pats(patterns);
        let guard = self.opt_expr(guard.as_ref());
        let body = self.expr(body);
        format!("Arm(patterns: {patterns}, guard_expr: {guard}, body: xe({body}))")
    }

    // ---- patterns

    fn pat(&mut self, p: &Pattern) -> usize {
        let Pattern { kind, span: s } = p;
        let kind = match kind {
            PatternKind::Wildcard => "PatternKind.wildcardPat".to_string(),
            PatternKind::Literal(e) => {
                format!("PatternKind.literalPat(expr: xe({}))", self.expr(e))
            }
            PatternKind::Range {
                low,
                high,
                inclusive,
            } => {
                let l = self.expr(low);
                let h = self.expr(high);
                format!(
                    "PatternKind.rangePat(low: xe({l}), high: xe({h}), inclusive: {})",
                    b(*inclusive)
                )
            }
            PatternKind::Bind(name) => format!("PatternKind.bindPat(name: {})", varde_string(name)),
            PatternKind::Case { path, name, args } => {
                let args: Vec<String> = args
                    .iter()
                    .map(|a| {
                        let PatArg { label, pattern } = a;
                        let p = self.pat(pattern);
                        format!("PatArg(label: {}, pattern: xp({p}))", opt_ident(label))
                    })
                    .collect();
                format!(
                    "PatternKind.casePat(path: {}, name: {}, args: [{}])",
                    idents(path),
                    ident(name),
                    args.join(", ")
                )
            }
            PatternKind::Tuple(items) => {
                format!("PatternKind.tuplePat(items: {})", self.pats(items))
            }
            PatternKind::Is(ty) => format!("PatternKind.isPat(ty: xt({}))", self.ty(ty)),
        };
        self.push(s, format!("NodeKind.patNode({kind})"))
    }
}

/// Varde functions that build the arena of `file`: `fn {name}() -> Ast`
/// and helpers `{name}_k(b: Bygger)` with at most `chunk` nodes each, so no
/// generated function grows with the size of the file.
pub fn build_function(name: &str, file: &File, chunk: usize) -> String {
    let mut g = Generator::default();
    let ast = g.file(file);
    let mut out = String::new();
    let chunks: Vec<&[String]> = g.nodes.chunks(chunk.max(1)).collect();
    for (k, part) in chunks.iter().enumerate() {
        out.push_str(&format!("fn {name}_{k}(b: Bygger) {{\n"));
        for line in part.iter() {
            out.push_str("    ");
            out.push_str(line);
            out.push('\n');
        }
        out.push_str("}\n\n");
    }
    out.push_str(&format!("fn {name}() -> Ast {{\n    let b = Bygger()\n"));
    for k in 0..chunks.len() {
        out.push_str(&format!("    {name}_{k}(b)\n"));
    }
    out.push_str(&format!("    {ast}\n}}\n\n"));
    out
}
