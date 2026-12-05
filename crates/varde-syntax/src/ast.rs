// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! The syntax tree (docs/spec.md, section 3).

use crate::Span;

#[derive(Debug, Clone, PartialEq)]
pub struct File {
    /// The file uses Norwegian keyword aliases.
    pub norwegian: bool,
    pub imports: Vec<Import>,
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Ident {
    pub name: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Import {
    pub path: Vec<Ident>,
    pub alias: Option<Ident>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Attr {
    pub name: Ident,
    pub args: Vec<Arg>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub attrs: Vec<Attr>,
    pub public: bool,
    pub kind: ItemKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ItemKind {
    Fn(FnDecl),
    Type(TypeDecl),
    Protocol(ProtocolDecl),
    Extend(ExtendDecl),
    Const(ConstDecl),
    App(UnitDecl),
    Component(UnitDecl),
    Service(UnitDecl),
    /// A compiler unit with the V9 memory ABI (V10.1).
    Compiler(UnitDecl),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FnMods {
    pub is_async: bool,
    pub blocking: bool,
    pub mutating: bool,
    pub is_static: bool,
    pub comptime: bool,
}

/// A function, a protocol requirement (no body) or a message handler.
#[derive(Debug, Clone, PartialEq)]
pub struct FnDecl {
    pub mods: FnMods,
    pub name: Ident,
    pub generics: Vec<GenericParam>,
    pub params: Vec<Param>,
    pub throws: bool,
    pub ret: Option<Type>,
    pub body: Option<Block>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GenericParam {
    pub name: Ident,
    pub bounds: Vec<Type>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    pub name: Ident,
    pub ty: Type,
    pub default: Option<Expr>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeKind {
    Struct,
    Class,
    Enum,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypeDecl {
    pub kind: TypeKind,
    pub name: Ident,
    pub generics: Vec<GenericParam>,
    pub conforms: Vec<Type>,
    /// Only enums have cases.
    pub cases: Vec<Case>,
    pub members: Vec<Member>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Case {
    pub name: Ident,
    pub fields: Vec<CaseField>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CaseField {
    pub name: Option<Ident>,
    pub ty: Type,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProtocolDecl {
    pub name: Ident,
    pub generics: Vec<GenericParam>,
    pub conforms: Vec<Type>,
    pub fns: Vec<FnDecl>,
    /// The attributes of each function in `fns`, in the same order.
    pub fn_attrs: Vec<Vec<Attr>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExtendDecl {
    pub target: Type,
    pub conforms: Vec<Type>,
    pub members: Vec<Member>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ConstDecl {
    pub name: Ident,
    pub ty: Option<Type>,
    pub value: Expr,
}

/// An `app`, `component` or `service`. Only components have parameters.
#[derive(Debug, Clone, PartialEq)]
pub struct UnitDecl {
    pub name: Ident,
    pub generics: Vec<GenericParam>,
    pub params: Vec<Param>,
    pub members: Vec<Member>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Member {
    pub attrs: Vec<Attr>,
    pub public: bool,
    pub kind: MemberKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum MemberKind {
    Field(Field),
    Fn(FnDecl),
    Const(ConstDecl),
    /// `uses name: HandleType`
    Uses(Ident, Type),
    /// `vis { ... }`
    View(Block),
    /// `melding name(...) { ... }`
    Message(FnDecl),
    /// `restart policy`
    Restart(Expr),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub weak: bool,
    pub mutable: bool,
    pub name: Ident,
    pub ty: Option<Type>,
    pub init: Option<Expr>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Type {
    pub kind: TypeExpr,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TypeExpr {
    Named {
        path: Vec<Ident>,
        args: Vec<Type>,
    },
    Array(Box<Type>),
    Dict(Box<Type>, Box<Type>),
    Tuple(Vec<Type>),
    Fn {
        is_async: bool,
        blocking: bool,
        params: Vec<Type>,
        throws: bool,
        ret: Box<Type>,
    },
    Optional(Box<Type>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    Let {
        mutable: bool,
        pattern: Pattern,
        ty: Option<Type>,
        init: Option<Expr>,
    },
    Return(Option<Expr>, Span),
    Break(Span),
    Continue(Span),
    Throw(Expr),
    While {
        conds: Vec<Cond>,
        body: Block,
    },
    For {
        pattern: Pattern,
        seq: Expr,
        body: Block,
    },
    Guard {
        conds: Vec<Cond>,
        body: Block,
    },
    Defer(Block),
    Assign {
        target: Expr,
        op: AssignOp,
        value: Expr,
    },
    Expr(Expr),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssignOp {
    Set,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Cond {
    Let(Pattern, Expr),
    Expr(Expr),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ExprKind {
    /// Placeholder for text the lexer could not read (only in files with errors).
    Error,
    Int(u64),
    Float(f64),
    Str(Vec<StrPart>),
    Bool(bool),
    Nil,
    SelfRef,
    Ident(String),
    Paren(Box<Expr>),
    Tuple(Vec<Expr>),
    Array(Vec<Expr>),
    Dict(Vec<(Expr, Expr)>),
    /// `.name` where the type comes from context.
    ImplicitMember(Ident),
    Unary(UnOp, Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    Cast {
        expr: Box<Expr>,
        ty: Type,
        optional: bool,
    },
    Is(Box<Expr>, Type),
    Call {
        callee: Box<Expr>,
        args: Vec<Arg>,
        trailing: Option<Box<Closure>>,
    },
    Index(Box<Expr>, Box<Expr>),
    /// `a.name`, or `a.0` for tuple fields.
    Member(Box<Expr>, Ident),
    /// `a?.name`
    OptMember(Box<Expr>, Ident),
    /// `a!`
    Force(Box<Expr>),
    If {
        conds: Vec<Cond>,
        then: Block,
        els: Option<Box<Expr>>,
    },
    Block(Block),
    Match {
        subject: Box<Expr>,
        arms: Vec<Arm>,
    },
    Do {
        body: Block,
        catches: Vec<(Option<Pattern>, Block)>,
    },
    Closure(Box<Closure>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum StrPart {
    Text(String),
    Expr(Expr),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
    BitNot,
    Await,
    Try,
    TryOpt,
    TryForce,
    Comptime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Coalesce,
    Or,
    And,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    RangeExcl,
    RangeIncl,
    BitOr,
    BitXor,
    BitAnd,
    Shl,
    Shr,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Arg {
    pub name: Option<Ident>,
    pub value: Expr,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Closure {
    pub params: Vec<ClosureParam>,
    pub ret: Option<Type>,
    pub body: Block,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ClosureParam {
    pub name: Ident,
    pub ty: Option<Type>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Arm {
    pub patterns: Vec<Pattern>,
    pub guard: Option<Expr>,
    pub body: Expr,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pattern {
    pub kind: PatternKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PatternKind {
    Wildcard,
    /// A number, string, `true`, `false` or `nil`.
    Literal(Box<Expr>),
    Range {
        low: Box<Expr>,
        high: Box<Expr>,
        inclusive: bool,
    },
    Bind(String),
    /// `.name(args)` or `Type.name(args)`
    Case {
        path: Vec<Ident>,
        name: Ident,
        args: Vec<PatArg>,
    },
    Tuple(Vec<Pattern>),
    Is(Type),
}

#[derive(Debug, Clone, PartialEq)]
pub struct PatArg {
    pub label: Option<Ident>,
    pub pattern: Pattern,
}
