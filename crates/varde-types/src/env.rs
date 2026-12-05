// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! The declaration table: every type, function, constant and generic
//! parameter in the standard library and the user's file, with resolved
//! signatures. Bodies are checked afterwards (`body.rs`).

use std::collections::{BTreeMap, HashMap};

use varde_syntax::{
    Attr, Block, ConstDecl, Diagnostic, Expr, ExprKind, File, FnDecl, GenericParam, Ident,
    ItemKind, Member, MemberKind, Param, Span, Type, TypeExpr, TypeKind,
};

use crate::ty::{DeclId, FnTy, Prim, Ty, TyId, Types};

/// Which source a declaration came from. 0 is the standard library.
pub type FileId = usize;
pub const STD: FileId = 0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Struct,
    Class,
    Enum,
    Protocol,
    /// A capability handle (docs/spec.md §7): no constructor.
    Handle,
    App,
    Component,
    Service,
    Compiler,
}

#[derive(Debug, Clone)]
pub struct FieldInfo<'a> {
    pub name: String,
    pub ty: TyId,
    pub mutable: bool,
    pub weak: bool,
    pub state: bool,
    pub init: Option<&'a Expr>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct CaseInfo {
    pub name: String,
    pub fields: Vec<(Option<String>, TyId)>,
}

#[derive(Debug, Clone)]
pub struct TypeInfo<'a> {
    pub name: String,
    pub kind: Kind,
    pub generics: Vec<DeclId>,
    pub fields: Vec<FieldInfo<'a>>,
    pub cases: Vec<CaseInfo>,
    /// Methods, static functions, message handlers and constants by name.
    pub members: BTreeMap<String, DeclId>,
    pub conforms: Vec<TyId>,
    /// `uses name: Type` lines of an app or service.
    pub uses: Vec<(String, TyId, Span)>,
    pub views: Vec<&'a Block>,
    pub restart: Option<&'a Expr>,
    pub file: FileId,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct ParamInfo<'a> {
    pub name: String,
    pub ty: TyId,
    pub default: Option<&'a Expr>,
}

#[derive(Debug, Clone)]
pub struct FnInfo<'a> {
    pub name: String,
    /// The type, app or service the function belongs to.
    pub owner: Option<DeclId>,
    pub generics: Vec<DeclId>,
    pub params: Vec<ParamInfo<'a>>,
    pub ret: TyId,
    pub is_async: bool,
    pub blocking: bool,
    pub throws: bool,
    pub mutating: bool,
    pub is_static: bool,
    pub comptime: bool,
    /// Implemented by the compiler or runtime; the body is not checked.
    pub builtin: bool,
    pub message: bool,
    /// Read without parentheses: `liste.antall`.
    pub property: bool,
    /// For methods of an extension of one instantiation (`extend [Int]`):
    /// the only receiver type they apply to.
    pub receiver: Option<TyId>,
    pub body: Option<&'a Block>,
    pub file: FileId,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct ConstInfo<'a> {
    pub name: String,
    pub owner: Option<DeclId>,
    pub ty: Option<TyId>,
    pub value: &'a Expr,
    pub file: FileId,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum Decl<'a> {
    Type(TypeInfo<'a>),
    Fn(FnInfo<'a>),
    Const(ConstInfo<'a>),
    Generic { name: String, bounds: Vec<TyId> },
}

/// What a call, a property read or a function used as a value refers to,
/// for code generation. Keyed by the span of the call (or of the name).
#[derive(Debug, Clone, PartialEq)]
pub enum Res {
    /// A function or method, with the solved generic arguments of its
    /// owner and itself.
    Fn {
        id: DeclId,
        subst: Vec<(DeclId, TyId)>,
    },
    /// `Type(...)`: the memberwise constructor.
    Construct(TyId),
    /// `.case(...)`: an enum case with data.
    Case { ty: TyId, index: usize },
    /// `Int(x)`, `Float("1.5")`.
    Convert(TyId),
    /// A call of a function value (closure, field, local).
    Value,
}

/// One error, with the file it belongs to.
#[derive(Debug, Clone)]
pub struct Located {
    pub file: FileId,
    pub diagnostic: Diagnostic,
}

/// The whole program as the checker sees it.
pub struct Env<'a> {
    pub types: Types,
    pub decls: Vec<Decl<'a>>,
    /// Top-level names: types, functions and constants. Library names may
    /// have several spellings (English and Norwegian, D13).
    pub globals: BTreeMap<String, DeclId>,
    /// Names of modules imported by the user's file (`ui`, `tid`, ...).
    pub modules: Vec<String>,
    /// Imported modules that do not exist; names through them are not
    /// reported again.
    pub missing_modules: Vec<String>,
    pub errors: Vec<Located>,
    pub file: FileId,
    /// Library declarations the checker needs by name.
    pub known: BTreeMap<&'static str, DeclId>,
    /// Calls and references resolved for code generation.
    pub resolved: HashMap<(FileId, usize, usize), Res>,
}

fn attr<'b>(attrs: &'b [Attr], name: &str) -> Option<&'b Attr> {
    attrs.iter().find(|a| a.name.name == name)
}

/// The string literal arguments of an attribute, like `@alias("append")`.
fn attr_strings(a: &Attr) -> Vec<String> {
    a.args
        .iter()
        .filter_map(|arg| match &arg.value.kind {
            ExprKind::Str(parts) => match parts.as_slice() {
                [varde_syntax::StrPart::Text(t)] => Some(t.clone()),
                [] => Some(String::new()),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

impl<'a> Env<'a> {
    pub fn new() -> Self {
        Env {
            types: Types::new(),
            decls: Vec::new(),
            globals: BTreeMap::new(),
            modules: Vec::new(),
            missing_modules: Vec::new(),
            errors: Vec::new(),
            file: STD,
            known: BTreeMap::new(),
            resolved: HashMap::new(),
        }
    }

    /// Whether a standard-library attribute is present. These attributes
    /// (`@builtin`, `@handle`, `@alias`, `@property`) change what the checker
    /// trusts, so in the user's file they are an error and have no effect:
    /// otherwise `@builtin fn ond() -> Clock {}` would forge a handle.
    fn std_attr(&mut self, attrs: &[Attr], name: &str) -> bool {
        let Some(a) = attr(attrs, name) else {
            return false;
        };
        if self.file == STD {
            return true;
        }
        let span = a.name.span;
        self.error(span, format!("'@{name}' is only for the standard library"));
        false
    }

    fn std_aliases(&mut self, attrs: &[Attr]) -> Vec<String> {
        match attr(attrs, "alias") {
            Some(a) if self.std_attr(attrs, "alias") => attr_strings(a),
            _ => Vec::new(),
        }
    }

    pub fn error(&mut self, span: Span, message: impl Into<String>) {
        let diagnostic = Diagnostic::new(span, message);
        self.errors.push(Located {
            file: self.file,
            diagnostic,
        });
    }

    pub fn error_with(&mut self, diagnostic: Diagnostic) {
        self.errors.push(Located {
            file: self.file,
            diagnostic,
        });
    }

    pub fn add(&mut self, decl: Decl<'a>) -> DeclId {
        self.decls.push(decl);
        DeclId(self.decls.len() as u32 - 1)
    }

    pub fn decl(&self, id: DeclId) -> &Decl<'a> {
        &self.decls[id.0 as usize]
    }

    pub fn ty_info(&self, id: DeclId) -> Option<&TypeInfo<'a>> {
        match self.decl(id) {
            Decl::Type(t) => Some(t),
            _ => None,
        }
    }

    /// Whether `ty` is a class or an optional class: what a `weak` field
    /// may hold (spec §6).
    fn is_class_ref(&self, ty: TyId) -> bool {
        let ty = match self.types.get(ty) {
            Ty::Optional(t) => *t,
            _ => ty,
        };
        matches!(self.types.get(ty), Ty::Named(d, _)
            if self.ty_info(*d).is_some_and(|i| i.kind == Kind::Class))
    }

    pub fn ty_info_mut(&mut self, id: DeclId) -> Option<&mut TypeInfo<'a>> {
        match &mut self.decls[id.0 as usize] {
            Decl::Type(t) => Some(t),
            _ => None,
        }
    }

    pub fn fn_info(&self, id: DeclId) -> Option<&FnInfo<'a>> {
        match self.decl(id) {
            Decl::Fn(f) => Some(f),
            _ => None,
        }
    }

    pub fn decl_file(&self, id: DeclId) -> FileId {
        match self.decl(id) {
            Decl::Type(t) => t.file,
            Decl::Fn(f) => f.file,
            Decl::Const(c) => c.file,
            Decl::Generic { .. } => STD,
        }
    }

    pub fn name_of(&self, id: DeclId) -> String {
        match self.decl(id) {
            Decl::Type(t) => t.name.clone(),
            Decl::Fn(f) => f.name.clone(),
            Decl::Const(c) => c.name.clone(),
            Decl::Generic { name, .. } => name.clone(),
        }
    }

    pub fn show(&self, ty: TyId) -> String {
        self.types.show(ty, &|d| self.name_of(d))
    }

    fn global(&mut self, name: &str, id: DeclId, span: Span) {
        if let Some(&old) = self.globals.get(name)
            && old != id
        {
            // The user's own declarations hide library names.
            if self.decl_file(old) == STD && self.file != STD {
                self.globals.insert(name.to_string(), id);
                return;
            }
            self.error(span, format!("'{name}' is declared more than once"));
            return;
        }
        self.globals.insert(name.to_string(), id);
    }

    // ----- phase 1: declare names -----

    /// Creates the declarations of one file. Signatures are filled in by
    /// `resolve`, after every file is declared, so order does not matter.
    pub fn declare(&mut self, file: FileId, ast: &'a File) -> Vec<Pending<'a>> {
        self.file = file;
        let mut pending = Vec::new();
        if file != STD {
            for import in &ast.imports {
                let name = import
                    .alias
                    .as_ref()
                    .unwrap_or(import.path.last().unwrap_or(&import.path[0]));
                let root = import.path[0].name.as_str();
                if root != "tindr" && root != "varde" {
                    let span = import.path[0].span;
                    self.error(span, format!("module '{}' not found; only 'tindr' and 'varde' modules exist until packages arrive (V8)", import.path.iter().map(|i| i.name.as_str()).collect::<Vec<_>>().join(".")));
                    self.missing_modules.push(name.name.clone());
                }
                self.modules.push(name.name.clone());
            }
        }
        for item in &ast.items {
            let aliases: Vec<String> = self.std_aliases(&item.attrs);
            let builtin = self.std_attr(&item.attrs, "builtin");
            match &item.kind {
                ItemKind::Fn(f) => {
                    let id = self.declare_fn(f, None, builtin, false, item.span);
                    self.global(&f.name.name, id, f.name.span);
                    for a in &aliases {
                        self.global(a, id, f.name.span);
                    }
                    pending.push(Pending::Fn(id, f, None));
                }
                ItemKind::Const(c) => {
                    let id = self.declare_const(c, None);
                    self.global(&c.name.name, id, c.name.span);
                    pending.push(Pending::Const(id, c, None));
                }
                ItemKind::Type(t) => {
                    // Checked for every kind, so `@handle struct` in user code
                    // is reported too.
                    let handle = self.std_attr(&item.attrs, "handle");
                    let kind = match t.kind {
                        TypeKind::Struct => Kind::Struct,
                        TypeKind::Class if handle => Kind::Handle,
                        TypeKind::Class => Kind::Class,
                        TypeKind::Enum => Kind::Enum,
                    };
                    let id = self.declare_type(&t.name, kind, &t.generics, item.span);
                    for a in &aliases {
                        self.global(a, id, t.name.span);
                    }
                    pending.push(Pending::Type {
                        id,
                        generics: &t.generics,
                        conforms: &t.conforms,
                        cases: &t.cases,
                        members: &t.members,
                        params: &[],
                    });
                }
                ItemKind::Protocol(p) => {
                    let id = self.declare_type(&p.name, Kind::Protocol, &p.generics, item.span);
                    pending.push(Pending::Protocol(id, p));
                }
                ItemKind::Extend(e) => pending.push(Pending::Extend(e)),
                ItemKind::App(u)
                | ItemKind::Component(u)
                | ItemKind::Service(u)
                | ItemKind::Compiler(u) => {
                    let kind = match &item.kind {
                        ItemKind::App(_) => Kind::App,
                        ItemKind::Component(_) => Kind::Component,
                        ItemKind::Service(_) => Kind::Service,
                        _ => Kind::Compiler,
                    };
                    let id = self.declare_type(&u.name, kind, &u.generics, item.span);
                    pending.push(Pending::Type {
                        id,
                        generics: &u.generics,
                        conforms: &[],
                        cases: &[],
                        members: &u.members,
                        params: &u.params,
                    });
                }
            }
        }
        pending
    }

    fn declare_type(
        &mut self,
        name: &Ident,
        kind: Kind,
        generics: &[GenericParam],
        span: Span,
    ) -> DeclId {
        let generic_ids = generics
            .iter()
            .map(|g| {
                self.add(Decl::Generic {
                    name: g.name.name.clone(),
                    bounds: Vec::new(),
                })
            })
            .collect();
        let id = self.add(Decl::Type(TypeInfo {
            name: name.name.clone(),
            kind,
            generics: generic_ids,
            fields: Vec::new(),
            cases: Vec::new(),
            members: BTreeMap::new(),
            conforms: Vec::new(),
            uses: Vec::new(),
            views: Vec::new(),
            restart: None,
            file: self.file,
            span,
        }));
        self.global(&name.name, id, name.span);
        id
    }

    fn declare_fn(
        &mut self,
        f: &'a FnDecl,
        owner: Option<DeclId>,
        builtin: bool,
        message: bool,
        span: Span,
    ) -> DeclId {
        let generics = f
            .generics
            .iter()
            .map(|g| {
                self.add(Decl::Generic {
                    name: g.name.name.clone(),
                    bounds: Vec::new(),
                })
            })
            .collect();
        self.add(Decl::Fn(FnInfo {
            name: f.name.name.clone(),
            owner,
            generics,
            params: Vec::new(),
            ret: Types::VOID,
            is_async: f.mods.is_async,
            blocking: f.mods.blocking,
            throws: f.throws,
            mutating: f.mods.mutating,
            is_static: f.mods.is_static,
            comptime: f.mods.comptime,
            builtin,
            message,
            property: false,
            receiver: None,
            body: f.body.as_ref(),
            file: self.file,
            span,
        }))
    }

    fn declare_const(&mut self, c: &'a ConstDecl, owner: Option<DeclId>) -> DeclId {
        self.add(Decl::Const(ConstInfo {
            name: c.name.name.clone(),
            owner,
            ty: None,
            value: &c.value,
            file: self.file,
            span: c.name.span,
        }))
    }

    // ----- phase 2: resolve signatures -----

    pub fn resolve(&mut self, file: FileId, pending: Vec<Pending<'a>>) {
        self.file = file;
        for p in pending {
            match p {
                Pending::Fn(id, f, owner_generics) => {
                    self.resolve_fn(id, f, owner_generics.as_deref().unwrap_or(&[]))
                }
                Pending::Const(id, c, owner_generics) => {
                    if let Some(t) = &c.ty {
                        let ty = self.resolve_type(t, owner_generics.as_deref().unwrap_or(&[]));
                        if let Decl::Const(info) = &mut self.decls[id.0 as usize] {
                            info.ty = Some(ty);
                        }
                    }
                }
                Pending::Protocol(id, p) => {
                    let scope = self.generics_of(id);
                    self.resolve_bounds(&p.generics, &scope, &scope);
                    let conforms = p
                        .conforms
                        .iter()
                        .map(|t| self.resolve_type(t, &scope))
                        .collect();
                    let mut members = BTreeMap::new();
                    for (f, attrs) in p.fns.iter().zip(&p.fn_attrs) {
                        let builtin = f.body.is_none() || self.std_attr(attrs, "builtin");
                        let fid = self.declare_fn(f, Some(id), builtin, false, f.name.span);
                        self.resolve_fn(fid, f, &scope);
                        let aliases = self.std_aliases(attrs);
                        for n in std::iter::once(f.name.name.clone()).chain(aliases) {
                            members.insert(n, fid);
                        }
                    }
                    if let Some(t) = self.ty_info_mut(id) {
                        t.conforms = conforms;
                        t.members = members;
                    }
                }
                Pending::Type {
                    id,
                    generics,
                    conforms,
                    cases,
                    members,
                    params,
                } => {
                    let scope = self.generics_of(id);
                    self.resolve_bounds(generics, &scope, &scope);
                    let conforms = conforms
                        .iter()
                        .map(|t| self.resolve_type(t, &scope))
                        .collect();
                    let cases = cases
                        .iter()
                        .map(|c| CaseInfo {
                            name: c.name.name.clone(),
                            fields: c
                                .fields
                                .iter()
                                .map(|f| {
                                    (
                                        f.name.as_ref().map(|n| n.name.clone()),
                                        self.resolve_type(&f.ty, &scope),
                                    )
                                })
                                .collect(),
                        })
                        .collect();
                    // Component parameters behave like fields given by the caller.
                    let mut fields: Vec<FieldInfo<'a>> = params
                        .iter()
                        .map(|p| FieldInfo {
                            name: p.name.name.clone(),
                            ty: self.resolve_type(&p.ty, &scope),
                            mutable: false,
                            weak: false,
                            state: false,
                            init: p.default.as_ref(),
                            span: p.name.span,
                        })
                        .collect();
                    if let Some(t) = self.ty_info_mut(id) {
                        t.conforms = conforms;
                        t.cases = cases;
                    }
                    self.resolve_members(id, members, &scope, &mut fields);
                    if let Some(t) = self.ty_info_mut(id) {
                        t.fields = fields;
                    }
                }
                Pending::Extend(e) => self.resolve_extend(e),
            }
        }
    }

    fn generics_of(&self, id: DeclId) -> Vec<DeclId> {
        match self.decl(id) {
            Decl::Type(t) => t.generics.clone(),
            Decl::Fn(f) => f.generics.clone(),
            _ => Vec::new(),
        }
    }

    fn resolve_bounds(&mut self, ast: &[GenericParam], ids: &[DeclId], scope: &[DeclId]) {
        for (g, id) in ast.iter().zip(ids) {
            let mut bounds: Vec<TyId> = Vec::new();
            for b in &g.bounds {
                let t = self.resolve_type(b, scope);
                let protocol = matches!(self.types.get(t), Ty::Named(d, _)
                    if self.ty_info(*d).is_some_and(|i| i.kind == Kind::Protocol));
                if protocol {
                    bounds.push(t);
                } else if t != Types::ERROR {
                    // `T: T` or `T: Int`: only protocols can bound a type.
                    let shown = self.show(t);
                    self.error(
                        b.span,
                        format!("'{shown}' is not a protocol, so it cannot be a bound"),
                    );
                }
            }
            if let Decl::Generic { bounds: slot, .. } = &mut self.decls[id.0 as usize] {
                *slot = bounds;
            }
        }
    }

    fn resolve_fn(&mut self, id: DeclId, f: &'a FnDecl, outer: &[DeclId]) {
        let own = self.generics_of(id);
        let scope: Vec<DeclId> = outer.iter().chain(&own).copied().collect();
        self.resolve_bounds(&f.generics, &own, &scope);
        let params = f
            .params
            .iter()
            .map(|p| self.resolve_param(p, &scope))
            .collect();
        let ret = f
            .ret
            .as_ref()
            .map_or(Types::VOID, |t| self.resolve_type(t, &scope));
        if let Decl::Fn(info) = &mut self.decls[id.0 as usize] {
            info.params = params;
            info.ret = ret;
        }
    }

    fn resolve_param(&mut self, p: &'a Param, scope: &[DeclId]) -> ParamInfo<'a> {
        ParamInfo {
            name: p.name.name.clone(),
            ty: self.resolve_type(&p.ty, scope),
            default: p.default.as_ref(),
        }
    }

    fn resolve_members(
        &mut self,
        owner: DeclId,
        members: &'a [Member],
        scope: &[DeclId],
        fields: &mut Vec<FieldInfo<'a>>,
    ) {
        let mut table = BTreeMap::new();
        let mut uses = Vec::new();
        let mut views = Vec::new();
        let mut restart = None;
        for m in members {
            let builtin = self.std_attr(&m.attrs, "builtin");
            let aliases = self.std_aliases(&m.attrs);

            match &m.kind {
                MemberKind::Field(f) => {
                    let ty = match &f.ty {
                        Some(t) => self.resolve_type(t, scope),
                        // Inferred from the initial value when bodies are checked.
                        None => Types::ERROR,
                    };
                    if f.ty.is_none() && f.init.is_none() {
                        self.error(
                            f.name.span,
                            format!("field '{}' needs a type or an initial value", f.name.name),
                        );
                    }
                    // A weak field holds the object's weak cell (spec §6), so
                    // it must refer to a class; lowering would store a
                    // number in a pointer slot otherwise.
                    if f.weak && !self.is_class_ref(ty) {
                        self.error(
                            f.name.span,
                            format!(
                                "'{}' cannot be weak: only a reference to a class can be weak",
                                f.name.name
                            ),
                        );
                    }
                    if table.contains_key(&f.name.name)
                        || fields.iter().any(|x| x.name == f.name.name)
                    {
                        self.error(
                            f.name.span,
                            format!("'{}' is declared more than once in this type", f.name.name),
                        );
                    }
                    let state =
                        attr(&m.attrs, "tilstand").is_some() || attr(&m.attrs, "state").is_some();
                    fields.push(FieldInfo {
                        name: f.name.name.clone(),
                        ty,
                        mutable: f.mutable,
                        weak: f.weak,
                        state,
                        init: f.init.as_ref(),
                        span: f.name.span,
                    });
                }
                MemberKind::Fn(f) | MemberKind::Message(f) => {
                    let message = matches!(m.kind, MemberKind::Message(_));
                    let id = self.declare_fn(f, Some(owner), builtin, message, f.name.span);
                    self.resolve_fn(id, f, scope);
                    // A compiler unit is stateless: its functions are the ABI
                    // surface, so they never take an implicit `self`.
                    let compiler = self
                        .ty_info(owner)
                        .is_some_and(|t| t.kind == Kind::Compiler);
                    if compiler && let Decl::Fn(info) = &mut self.decls[id.0 as usize] {
                        info.is_static = true;
                    }
                    if self.std_attr(&m.attrs, "property")
                        && let Decl::Fn(info) = &mut self.decls[id.0 as usize]
                    {
                        info.property = true;
                    }
                    self.name_member(&mut table, fields, &f.name, &aliases, id);
                }
                MemberKind::Const(c) => {
                    let id = self.declare_const(c, Some(owner));
                    if let Some(t) = &c.ty {
                        let ty = self.resolve_type(t, scope);
                        if let Decl::Const(info) = &mut self.decls[id.0 as usize] {
                            info.ty = Some(ty);
                        }
                    }
                    self.name_member(&mut table, fields, &c.name, &aliases, id);
                }
                MemberKind::Uses(name, t) => {
                    let ty = self.resolve_type(t, scope);
                    let taken = uses
                        .iter()
                        .any(|(n, _, _): &(String, TyId, Span)| *n == name.name)
                        || table.contains_key(&name.name)
                        || fields.iter().any(|f| f.name == name.name);
                    if taken {
                        self.error(
                            name.span,
                            format!("'{}' is declared more than once in this type", name.name),
                        );
                    }
                    uses.push((name.name.clone(), ty, name.span));
                }
                MemberKind::View(b) => views.push(b),
                MemberKind::Restart(e) => restart = Some(e),
            }
        }
        if let Some(t) = self.ty_info_mut(owner) {
            t.members.extend(table);
            t.uses = uses;
            t.views = views;
            t.restart = restart;
        }
    }

    fn name_member(
        &mut self,
        table: &mut BTreeMap<String, DeclId>,
        fields: &[FieldInfo<'a>],
        name: &Ident,
        aliases: &[String],
        id: DeclId,
    ) {
        for n in std::iter::once(name.name.clone()).chain(aliases.iter().cloned()) {
            if table.insert(n.clone(), id).is_some() || fields.iter().any(|f| f.name == n) {
                self.error(
                    name.span,
                    format!("'{n}' is declared more than once in this type"),
                );
            }
        }
    }

    fn resolve_extend(&mut self, e: &'a varde_syntax::ExtendDecl) {
        // `extend [T]` and `extend Array` both reach the Array declaration;
        // generic arguments written in the target are the type's own.
        let target = self.resolve_type_lenient(&e.target);
        // Services and apps are closed: extending them would add code that
        // runs as their own (and may block) but can be called from outside.
        let closed = self
            .decl_of(target)
            .and_then(|(d, _)| self.ty_info(d))
            .is_some_and(|t| {
                matches!(
                    t.kind,
                    Kind::Service | Kind::App | Kind::Handle | Kind::Compiler
                )
            });
        let found = if closed { None } else { self.decl_of(target) };
        let Some((id, _)) = found else {
            self.error(
                e.target.span,
                format!("cannot extend '{}'", self.show(target)),
            );
            return;
        };
        let scope = self.generics_of(id);
        let conforms: Vec<TyId> = e
            .conforms
            .iter()
            .map(|t| self.resolve_type(t, &scope))
            .collect();
        for (t, c) in e.conforms.iter().zip(&conforms) {
            let protocol = matches!(self.types.get(*c), Ty::Named(d, _) if self.ty_info(*d).is_some_and(|i| i.kind == Kind::Protocol));
            if !protocol && *c != Types::ERROR {
                let (target, shown) = (self.show(target), self.show(*c));
                self.error(
                    t.span,
                    format!("'{target}' can only conform to protocols; '{shown}' is not one"),
                );
            }
        }
        // `extend [Int]` (not `extend Array`): its methods only apply to [Int].
        let concrete = !matches!(&e.target.kind, TypeExpr::Named { args, .. } if args.is_empty());
        let receiver = concrete.then(|| self.resolve_type(&e.target, &[]));
        let first_new = self.decls.len();
        let mut fields = Vec::new();
        self.resolve_members(id, &e.members, &scope, &mut fields);
        if let Some(r) = receiver {
            for d in &mut self.decls[first_new..] {
                if let Decl::Fn(f) = d
                    && f.owner == Some(id)
                {
                    f.receiver = Some(r);
                }
            }
        }
        for f in fields {
            self.error(f.span, "an extension cannot add stored fields");
        }
        if let Some(t) = self.ty_info_mut(id) {
            t.conforms.extend(conforms);
        }
    }

    /// The declaration behind a type, for member lookup, with its arguments.
    pub fn decl_of(&mut self, ty: TyId) -> Option<(DeclId, Vec<TyId>)> {
        let known = |env: &Self, n: &str| env.known.get(n).copied();
        match self.types.get(ty).clone() {
            Ty::Named(d, args) => Some((d, args)),
            Ty::Prim(p) => known(self, p.name()).map(|d| (d, vec![])),
            Ty::Array(t) => known(self, "Array").map(|d| (d, vec![t])),
            Ty::Dict(k, v) => known(self, "Dictionary").map(|d| (d, vec![k, v])),
            Ty::Optional(t) => known(self, "Optional").map(|d| (d, vec![t])),
            _ => None,
        }
    }

    /// For `extend` targets: `[Int]` names the Array declaration.
    fn resolve_type_lenient(&mut self, t: &Type) -> TyId {
        if let TypeExpr::Named { path, args } = &t.kind
            && args.is_empty()
            && let Some(&id) = self.globals.get(&path[0].name)
            && path.len() == 1
            && matches!(self.decl(id), Decl::Type(_))
        {
            let generics = self.generics_of(id);
            let args = generics
                .iter()
                .map(|g| self.types.intern(Ty::Param(*g)))
                .collect();
            return self.types.intern(Ty::Named(id, args));
        }
        self.resolve_type(t, &[])
    }

    /// Turns a written type into a type. `scope` holds the generic
    /// parameters that are visible.
    pub fn resolve_type(&mut self, t: &Type, scope: &[DeclId]) -> TyId {
        match &t.kind {
            TypeExpr::Array(e) => {
                let e = self.resolve_type(e, scope);
                self.types.array(e)
            }
            TypeExpr::Dict(k, v) => {
                let (k, v) = (self.resolve_type(k, scope), self.resolve_type(v, scope));
                self.types.intern(Ty::Dict(k, v))
            }
            TypeExpr::Optional(inner) => {
                let inner = self.resolve_type(inner, scope);
                self.types.optional(inner)
            }
            TypeExpr::Tuple(items) => {
                let items = items.iter().map(|i| self.resolve_type(i, scope)).collect();
                self.types.tuple(items)
            }
            TypeExpr::Fn {
                is_async,
                blocking,
                params,
                throws,
                ret,
            } => {
                let params = params.iter().map(|p| self.resolve_type(p, scope)).collect();
                let ret = self.resolve_type(ret, scope);
                self.types.func(FnTy {
                    params,
                    ret,
                    is_async: *is_async,
                    blocking: *blocking,
                    throws: *throws,
                })
            }
            TypeExpr::Named { path, args } => self.resolve_named(path, args, scope, t.span),
        }
    }

    fn resolve_named(
        &mut self,
        path: &[Ident],
        args: &[Type],
        scope: &[DeclId],
        span: Span,
    ) -> TyId {
        // `tid.Clock`, `tindr.fil.Dir`: a module prefix from an import.
        if path.len() > 1 && self.missing_modules.contains(&path[0].name) {
            return Types::ERROR;
        }
        let name = match path {
            [single] => single,
            [first, .., last]
                if self.modules.contains(&first.name)
                    || first.name == "tindr"
                    || first.name == "varde" =>
            {
                last
            }
            [first, ..] => {
                self.error(
                    first.span,
                    format!("unknown module '{}'; import it first", first.name),
                );
                return Types::ERROR;
            }
            [] => return Types::ERROR,
        };
        let args: Vec<TyId> = args.iter().map(|a| self.resolve_type(a, scope)).collect();
        if let Some(&g) = scope.iter().rev().find(|g| self.name_of(**g) == name.name) {
            if !args.is_empty() {
                self.error(
                    span,
                    format!("type parameter '{}' takes no type arguments", name.name),
                );
            }
            return self.types.intern(Ty::Param(g));
        }
        let fixed = |n: usize, env: &mut Self| {
            if args.len() != n {
                env.error(
                    span,
                    format!(
                        "wrong number of type arguments for '{}': expected {n}, found {}",
                        name.name,
                        args.len()
                    ),
                );
                return false;
            }
            true
        };
        match name.name.as_str() {
            "Void" if args.is_empty() => return Types::VOID,
            "Never" if args.is_empty() => return Types::NEVER,
            "Array" => {
                return if fixed(1, self) {
                    self.types.array(args[0])
                } else {
                    Types::ERROR
                };
            }
            "Optional" => {
                return if fixed(1, self) {
                    self.types.optional(args[0])
                } else {
                    Types::ERROR
                };
            }
            "Dictionary" => {
                return if fixed(2, self) {
                    self.types.intern(Ty::Dict(args[0], args[1]))
                } else {
                    Types::ERROR
                };
            }
            n => {
                if let Some(p) = Prim::ALL.iter().find(|p| p.name() == n) {
                    if !args.is_empty() {
                        self.error(span, format!("'{n}' takes no type arguments"));
                    }
                    return Types::prim(*p);
                }
            }
        }
        match self.globals.get(&name.name).copied() {
            Some(id) => match self.decl(id) {
                Decl::Type(info) => {
                    let expected = info.generics.len();
                    if args.len() != expected {
                        let tname = info.name.clone();
                        self.error(
                            span,
                            format!(
                                "wrong number of type arguments for '{tname}': expected {expected}, found {}",
                                args.len()
                            ),
                        );
                        return Types::ERROR;
                    }
                    self.types.intern(Ty::Named(id, args))
                }
                _ => {
                    self.error(name.span, format!("'{}' is not a type", name.name));
                    Types::ERROR
                }
            },
            None => {
                let hint = self.closest(&name.name, |d| matches!(d, Decl::Type(_)));
                let mut message = format!("unknown type '{}'", name.name);
                if let Some(h) = &hint {
                    message.push_str(&format!("; did you mean '{h}'?"));
                }
                let mut d = Diagnostic::new(name.span, message);
                if let Some(h) = hint {
                    d = d.suggest(name.span, h);
                }
                self.error_with(d);
                Types::ERROR
            }
        }
    }

    /// The global name closest to `word` among declarations that match.
    pub fn closest(&self, word: &str, keep: impl Fn(&Decl) -> bool) -> Option<String> {
        let mut best: Option<(usize, &String)> = None;
        for (name, id) in &self.globals {
            if !keep(self.decl(*id)) {
                continue;
            }
            if let Some(d) = crate::near(word, name)
                && best.is_none_or(|(b, n)| (d, name) < (b, n))
            {
                best = Some((d, name));
            }
        }
        best.map(|(_, n)| n.clone())
    }
}

impl Default for Env<'_> {
    fn default() -> Self {
        Self::new()
    }
}

/// Declarations waiting for their signatures.
pub enum Pending<'a> {
    Fn(DeclId, &'a FnDecl, Option<Vec<DeclId>>),
    Const(DeclId, &'a ConstDecl, Option<Vec<DeclId>>),
    Protocol(DeclId, &'a varde_syntax::ProtocolDecl),
    Type {
        id: DeclId,
        generics: &'a [GenericParam],
        conforms: &'a [Type],
        cases: &'a [varde_syntax::Case],
        members: &'a [Member],
        params: &'a [Param],
    },
    Extend(&'a varde_syntax::ExtendDecl),
}
