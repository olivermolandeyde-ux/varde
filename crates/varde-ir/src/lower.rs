// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Lowers a type-checked program to the IR (docs/milestones/v4.md).
//!
//! Ownership follows D22: every expression leaves an owned (+1) value; the
//! receiver of a value (a variable, a callee) owns it. Variables are
//! released when their block ends, parameters when their function returns.
//! Runtime helpers borrow their arguments (D23).

use std::collections::{HashMap, HashSet, VecDeque};

use varde_rt::layout::{ARR_ELEMS, ARR_LEN, HEADER, RC, SLOT};
use varde_syntax::{
    Arg, Arm, AssignOp, BinOp, Block, Closure, Cond, Diagnostic, Expr, ExprKind, Ident, Pattern,
    PatternKind, Span, Stmt, StrPart, UnOp,
};
use varde_types::body::ExprTypes;
use varde_types::env::{Decl, Env, FileId, FnInfo, Kind, ParamInfo, Res};
use varde_types::ty::{DeclId, Prim, Ty, TyId, Types};
use varde_types::{Checked, USER, self_type};

#[path = "lower_async.rs"]
mod asyn;
#[path = "lower_compiler.rs"]
mod compiler;
#[path = "lower_service.rs"]
mod service;
#[path = "lower_ui.rs"]
mod ui;
#[path = "lower_wire.rs"]
mod wire;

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

/// Messages E0310-E0315 (D167).
pub const COMPTIME_DIVIDE: &str = "'comptime' code divided by zero when the compiler ran it";
pub const COMPTIME_OVERFLOW: &str = "'comptime' code overflowed a number when the compiler ran it";
pub const COMPTIME_CHECK: &str = "'comptime' code failed a check when the compiler ran it (an index out of range, a nil that was unwrapped, or a number that does not fit its type)";
pub const COMPTIME_THROWN: &str = "'comptime' code threw an error when the compiler ran it";
pub const COMPTIME_TOO_LONG: &str = "'comptime' code ran for more than 10000000 steps or called itself more than 250 deep; is there an endless loop or endless recursion?";
pub const COMPTIME_LOCAL: &str =
    "'comptime' code cannot use local variables or parameters; it runs before the program does";

/// Whether a lowering error was made by `comptime` code (E0310 to E0315).
pub fn is_comptime_error(message: &str) -> bool {
    [
        COMPTIME_DIVIDE,
        COMPTIME_OVERFLOW,
        COMPTIME_CHECK,
        COMPTIME_THROWN,
        COMPTIME_TOO_LONG,
        COMPTIME_LOCAL,
    ]
    .contains(&message)
}

fn comptime_failed(why: crate::comptime::Trap) -> &'static str {
    match why {
        crate::comptime::Trap::DivideByZero => COMPTIME_DIVIDE,
        crate::comptime::Trap::Overflow => COMPTIME_OVERFLOW,
        crate::comptime::Trap::Check => COMPTIME_CHECK,
        crate::comptime::Trap::Thrown => COMPTIME_THROWN,
    }
}

/// Whether the instructions read or write a local below `known`: one that
/// was there before the `comptime` expression began.
fn uses_local_below(body: &[Instr], known: u32) -> bool {
    body.iter().any(|i| match i {
        Instr::LocalGet(n) | Instr::LocalSet(n) | Instr::LocalTee(n) => *n < known,
        Instr::Block(_, b) | Instr::Loop(_, b) => uses_local_below(b, known),
        Instr::If(_, t, e) => uses_local_below(t, known) || uses_local_below(e, known),
        _ => false,
    })
}

/// Lowers the checked program to an optimised IR module whose export
/// `main` runs it.
pub fn lower(checked: &mut Checked<'_>) -> Result<Module, Diagnostic> {
    lower_with(checked, true)
}

/// `lower`, with the optimisations on or off (tests compare both).
pub fn lower_with(checked: &mut Checked<'_>, optimize: bool) -> Result<Module, Diagnostic> {
    lower_unit(checked, optimize, None)
}

/// `lower_with` for one unit of the file: an `app`, a `tjeneste` or
/// `main` (D29). Without a name, the only unit there is.
pub fn lower_unit(
    checked: &mut Checked<'_>,
    optimize: bool,
    unit: Option<&str>,
) -> Result<Module, Diagnostic> {
    let Checked { env, types, .. } = checked;
    let mut m = Module::default();
    let rt = Rt::new(&mut m);
    // The error being thrown (a protocol box of `Error`), or 0.
    let err = m.add_global(crate::ir::Global {
        name: "error".into(),
        ty: ValType::I32,
        mutable: true,
        init: Instr::I32Const(0),
    });
    let mut l = Lowerer {
        env,
        table: types,
        m,
        rt,
        instances: HashMap::new(),
        queue: VecDeque::new(),
        pre: HashMap::new(),
        hold_args: false,
        strings: HashMap::new(),
        failed: None,
        type_fns: HashMap::new(),
        box_drop: None,
        text_fns: HashMap::new(),
        cmp_fns: HashMap::new(),
        hash_fns: HashMap::new(),
        cmp_at_fns: HashMap::new(),
        eq_fns: HashMap::new(),
        handle_drops: HashMap::new(),
        arts: None,
        enc_fns: HashMap::new(),
        dec_fns: HashMap::new(),
        dec_pos: None,
        err_enc: None,
        err_dec: None,
        msg_calls: HashMap::new(),
        dirty: None,
        cbs: None,
        overrides: HashMap::new(),
        type_ids: Vec::new(),
        dispatch: HashMap::new(),
        conform_fns: HashMap::new(),
        err,
        proto_texts: Vec::new(),
        handler_count: 0,
        generation: None,
        comptimes: Vec::new(),
    };
    let target = l.pick_target(unit)?;
    let main_fn = match target {
        ui::Target::Main(main) => Some(l.instance(main, HashMap::new())),
        ui::Target::Unit(decl, Kind::App) => {
            l.app_entry(decl)?;
            None
        }
        ui::Target::Unit(decl, Kind::Compiler) => {
            l.compiler_entry(decl)?;
            None
        }
        ui::Target::Unit(decl, _) => {
            l.service_entry(decl)?;
            None
        }
    };
    // Dispatchers for protocol values need every type that is boxed, and
    // building them may need new functions: repeat until nothing changes.
    loop {
        while let Some((id, decl, subst)) = l.queue.pop_front() {
            l.function(id, decl, subst);
            if let Some(d) = l.failed.take() {
                return Err(d);
            }
        }
        let known = l.type_ids.len();
        l.build_dispatchers();
        if l.queue.is_empty() && l.type_ids.len() == known {
            break;
        }
    }
    if let Some(main_fn) = main_fn {
        let f = l.m.func_mut(main_fn);
        if !f.params.is_empty() || !f.results.is_empty() {
            return Err(Diagnostic::new(Span { start: 0, end: 0 }, NOT_YET));
        }
        f.export = Some(varde_rt::ENTRY.to_string());
    }
    l.rt.finish(&mut l.m);
    l.run_comptimes()?;
    if optimize {
        let checked = crate::opt::Checked {
            add: l.rt.add_ovf,
            sub: l.rt.sub_ovf,
            mul: l.rt.mul_ovf,
        };
        crate::opt::optimize(&mut l.m, checked);
    }
    // After optimisation, so the fingerprints describe the code that is
    // emitted, and every table slot is covered (D68).
    l.m.seal_table();
    Ok(l.m)
}

struct Lowerer<'c, 'a> {
    env: &'c mut Env<'a>,
    table: &'c ExprTypes,
    m: Module,
    rt: Rt,
    instances: HashMap<InstanceKey, FuncId>,
    queue: VecDeque<(FuncId, DeclId, HashMap<DeclId, TyId>)>,
    /// Operands of a write evaluated before its place (D115), by the
    /// address of their expression: an index (an `Int` local) or the class
    /// instance a field is written in (an owned local). `place` takes them.
    pre: HashMap<usize, u32>,
    /// Set for one `arguments` call: keep every argument in a local and
    /// return them, for the caller to put on the stack later (D115).
    hold_args: bool,
    strings: HashMap<String, u32>,
    /// The first construct that cannot be lowered yet.
    failed: Option<Diagnostic>,
    /// Per struct or class type: how to drop and how to copy its block.
    type_fns: HashMap<TyId, TypeFns>,
    /// Table index of the drop function of a box around a pointer.
    box_drop: Option<i32>,
    /// `text(value) -> String` per type; `true` for the quoted form used
    /// inside collections (D26).
    text_fns: HashMap<(TyId, bool), FuncId>,
    /// `cmp(a, b) -> -1 | 0 | 1` per type.
    cmp_fns: HashMap<TyId, FuncId>,
    hash_fns: HashMap<TyId, FuncId>,
    cmp_at_fns: HashMap<TyId, FuncId>,
    /// `eq(a, b) -> Bool` per type (structural, D28).
    eq_fns: HashMap<TyId, FuncId>,
    /// Table index of the close function per kind of handle.
    handle_drops: HashMap<&'static str, i32>,
    /// The shared async runtime, once something needs it.
    arts: Option<asyn::AsyncRt>,
    /// `enc(value) -> String` and `dec(String) -> value` per type (D32).
    enc_fns: HashMap<TyId, FuncId>,
    dec_fns: HashMap<TyId, FuncId>,
    /// Where decoding is in the string it reads.
    dec_pos: Option<crate::ir::GlobalId>,
    /// How a thrown error is written and read across a message.
    err_enc: Option<FuncId>,
    err_dec: Option<FuncId>,
    /// The function that calls a message, per message.
    msg_calls: HashMap<DeclId, FuncId>,
    /// Set when `@tilstand` is written (apps).
    dirty: Option<crate::ir::GlobalId>,
    /// The table of event handlers of the current picture (apps).
    cbs: Option<crate::ir::GlobalId>,
    /// `self` type of a protocol default method made for one type.
    overrides: HashMap<FuncId, TyId>,
    /// Types that occur inside protocol values; the index is the type id.
    type_ids: Vec<TyId>,
    /// Per protocol method: the function that calls the right
    /// implementation for a protocol value.
    dispatch: HashMap<DeclId, FuncId>,
    /// Per protocol: `conforms(type_id) -> Bool`.
    conform_fns: HashMap<DeclId, FuncId>,
    /// The error register (D27).
    err: crate::ir::GlobalId,
    /// Text functions of protocol values, rebuilt with the dispatchers.
    proto_texts: Vec<(TyId, bool, FuncId)>,
    /// How many event handlers are being lowered right now (D68). Only
    /// closures created directly as a handler are transient; a closure
    /// that merely appears in a `vis` block may be stored by a call.
    handler_count: usize,
    /// The picture number, bumped by every `render` (V8.4). Callback
    /// numbers carry it, so an event queued in an older picture is ignored
    /// instead of reaching another handler that took its table index.
    generation: Option<crate::ir::GlobalId>,
    /// The functions made for `comptime` expressions, run when the module
    /// is whole (D167): the function and the expression's span.
    comptimes: Vec<(FuncId, Span)>,
}

/// Where a thrown error goes from here.
#[derive(Debug, Clone, Copy)]
enum Handler {
    /// A `do` block or a `try?`: leave the scopes from `depth` up and
    /// branch to `label`.
    Jump {
        label: Label,
        depth: usize,
        /// Temporaries held from here up are released on the way.
        temps: usize,
    },
    /// `try!`: an error is a bug, trap.
    Trap,
}

#[derive(Debug, Clone, Copy)]
struct TypeFns {
    /// Table index of the drop function, or -1 if nothing to release.
    drop: i32,
    /// `unique(block) -> block`: the block itself if it has one owner,
    /// otherwise a copy (copy-on-write, D21).
    unique: FuncId,
}

/// A stored field of a struct or class instance.
#[derive(Debug, Clone)]
struct Slot<'a> {
    name: String,
    ty: TyId,
    repr: Repr,
    /// Holds a weak cell, not the object (spec §6).
    weak: bool,
    /// A `@tilstand` field: writing it asks for a new picture (D30).
    state: bool,
    offset: u32,
    init: Option<&'a Expr>,
}

/// Something that can be assigned to or mutated in place.
#[derive(Debug, Clone)]
enum Place<'a> {
    Local(Var),
    Field {
        /// Local holding the instance: a unique struct block (borrowed) or
        /// a class instance (owned when `owned`).
        parent: u32,
        owned: bool,
        /// The parent is a struct: its block is unique, so the field's
        /// value can be moved out and back.
        unique: bool,
        slot: Slot<'a>,
    },
    /// An element of a unique array: `addr` holds the address of its
    /// slot minus `ARR_ELEMS`.
    Elem {
        addr: u32,
        ty: TyId,
        repr: Repr,
    },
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
    /// `self` in a method: borrowed from the caller, never released here.
    self_var: Option<Var>,
    /// A `mut fn` gives its (possibly copied) `self` back as a last result.
    mut_self: bool,
    /// The type whose method this is, for its constants.
    owner: Option<DeclId>,
    /// Locals holding a cell (a `var` a closure captures): the value is in
    /// the cell's slot, shared with the closure (spec §6).
    cells: HashSet<u32>,
    /// Locals borrowed from a closure's environment: never released here.
    borrowed: HashSet<u32>,
    /// Names closures in this function use; a `var` with such a name
    /// lives in a cell.
    captured: HashSet<String>,
    /// The trailing closure of the call being lowered, for its last
    /// parameter.
    trailing: Option<&'a Closure>,
    /// Innermost last; empty: errors leave the function.
    handlers: Vec<Handler>,
    /// A receiver `chained_call` evaluated for the call it is about to
    /// make: local and type (owned).
    receiver: Option<(u32, TyId)>,
    /// Locals holding owned values half way through an expression that may
    /// still throw (see `hold`).
    temps: Vec<u32>,
    /// How many `try`, `try?` or `try!` surround the expression being
    /// lowered: under one, any call may throw, with or without its own `try`.
    try_depth: u32,
    /// While a `vis` block is lowered: where the next node goes (D30).
    view: Option<ViewState>,
    /// In an async function: its task and state (D31).
    async_ctx: Option<asyn::AsyncCtx>,
}

/// Where the next UI node goes: the parent's id (a local) and how many
/// children it has so far (a local), which together make the id.
#[derive(Debug, Clone, Copy)]
struct ViewState {
    parent: u32,
    count: u32,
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

/// The memory access for a value of `repr`.
fn mem(repr: Repr) -> Mem {
    match repr {
        Repr::I64 => Mem::I64,
        Repr::F64 => Mem::F64,
        _ => Mem::I32,
    }
}

/// Which argument goes to which parameter: positional ones in order,
/// labelled ones by name. The checker has made sure they keep the order
/// of the parameters.
fn match_args<'e>(names: &[&str], args: &'e [Arg]) -> Vec<Option<&'e Arg>> {
    let mut out = vec![None; names.len()];
    let mut next = 0;
    for arg in args {
        let at = match &arg.name {
            None => next,
            Some(label) => (next..names.len())
                .find(|&i| names[i] == label.name)
                .unwrap_or(next),
        };
        if let Some(slot) = out.get_mut(at) {
            *slot = Some(arg);
        }
        next = at + 1;
    }
    out
}

/// A function made for given generic arguments (and, for a protocol's
/// default method, a given `self` type).
type InstanceKey = (DeclId, Vec<(DeclId, TyId)>, Option<TyId>);

/// An enum case: its name and its (labelled) fields.
type Case = (String, Vec<(Option<String>, TyId)>);

/// Whether evaluating `e` may throw: only an expression with `try` can
/// (closures run later, so their bodies do not count). With `calls`, we are
/// under a `try` that covers the calls inside, so any call may throw.
fn has_try(e: &Expr, calls: bool) -> bool {
    match &e.kind {
        ExprKind::Unary(UnOp::Try, _) => true,
        ExprKind::Closure(_) => false,
        ExprKind::Str(parts) => parts
            .iter()
            .any(|p| matches!(p, StrPart::Expr(x) if has_try(x, calls))),
        ExprKind::Paren(x)
        | ExprKind::Unary(_, x)
        | ExprKind::Force(x)
        | ExprKind::Is(x, _)
        | ExprKind::Member(x, _)
        | ExprKind::OptMember(x, _) => has_try(x, calls),
        ExprKind::Cast { expr, .. } => has_try(expr, calls),
        ExprKind::Tuple(xs) | ExprKind::Array(xs) => xs.iter().any(|x| has_try(x, calls)),
        ExprKind::Dict(pairs) => pairs
            .iter()
            .any(|(k, v)| has_try(k, calls) || has_try(v, calls)),
        ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => has_try(a, calls) || has_try(b, calls),
        ExprKind::Call { callee, args, .. } => {
            calls || has_try(callee, calls) || args.iter().any(|a| has_try(&a.value, calls))
        }
        ExprKind::Int(_)
        | ExprKind::Float(_)
        | ExprKind::Bool(_)
        | ExprKind::Nil
        | ExprKind::Ident(_)
        | ExprKind::SelfRef
        | ExprKind::ImplicitMember(_)
        | ExprKind::Error => false,
        // Blocks, `if`, `match`, `do`: assume they may.
        _ => true,
    }
}

/// Names used inside the closures of a function body.
fn captured_names(body: &Block) -> HashSet<String> {
    let mut out = HashSet::new();
    walk_block(body, false, &mut out);
    out
}

/// Names (and `self`) used anywhere in a closure body.
fn closure_names(c: &Closure) -> HashSet<String> {
    let mut out = HashSet::new();
    walk_block(&c.body, true, &mut out);
    out
}

fn walk_block(b: &Block, inside: bool, out: &mut HashSet<String>) {
    for s in &b.stmts {
        match s {
            Stmt::Let { pattern, init, .. } => {
                walk_pattern(pattern, inside, out);
                if let Some(e) = init {
                    walk(e, inside, out);
                }
            }
            Stmt::Return(e, _) => {
                if let Some(e) = e {
                    walk(e, inside, out);
                }
            }
            Stmt::Break(_) | Stmt::Continue(_) => {}
            Stmt::Throw(e) | Stmt::Expr(e) => walk(e, inside, out),
            Stmt::While { conds, body } | Stmt::Guard { conds, body } => {
                walk_conds(conds, inside, out);
                walk_block(body, inside, out);
            }
            Stmt::For { pattern, seq, body } => {
                walk_pattern(pattern, inside, out);
                walk(seq, inside, out);
                walk_block(body, inside, out);
            }
            Stmt::Defer(b) => walk_block(b, inside, out),
            Stmt::Assign { target, value, .. } => {
                walk(target, inside, out);
                walk(value, inside, out);
            }
        }
    }
}

fn walk_conds(conds: &[Cond], inside: bool, out: &mut HashSet<String>) {
    for c in conds {
        match c {
            Cond::Expr(e) => walk(e, inside, out),
            Cond::Let(p, e) => {
                walk_pattern(p, inside, out);
                walk(e, inside, out);
            }
        }
    }
}

fn walk_pattern(p: &Pattern, inside: bool, out: &mut HashSet<String>) {
    match &p.kind {
        PatternKind::Literal(e) => walk(e, inside, out),
        PatternKind::Range { low, high, .. } => {
            walk(low, inside, out);
            walk(high, inside, out);
        }
        PatternKind::Tuple(ps) => ps.iter().for_each(|q| walk_pattern(q, inside, out)),
        PatternKind::Case { args, .. } => args
            .iter()
            .for_each(|a| walk_pattern(&a.pattern, inside, out)),
        _ => {}
    }
}

fn walk(e: &Expr, inside: bool, out: &mut HashSet<String>) {
    let mut go = |x: &Expr| walk(x, inside, out);
    match &e.kind {
        ExprKind::Ident(n) => {
            if inside {
                out.insert(n.clone());
            }
        }
        ExprKind::SelfRef => {
            if inside {
                out.insert("self".into());
            }
        }
        ExprKind::Str(parts) => {
            for part in parts {
                if let StrPart::Expr(x) = part {
                    go(x);
                }
            }
        }
        ExprKind::Paren(x)
        | ExprKind::Unary(_, x)
        | ExprKind::Force(x)
        | ExprKind::Is(x, _)
        | ExprKind::Member(x, _)
        | ExprKind::OptMember(x, _) => go(x),
        ExprKind::Cast { expr, .. } => go(expr),
        ExprKind::Tuple(xs) | ExprKind::Array(xs) => xs.iter().for_each(go),
        ExprKind::Dict(pairs) => {
            for (k, v) in pairs {
                go(k);
                go(v);
            }
        }
        ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => {
            go(a);
            go(b);
        }
        ExprKind::Call {
            callee,
            args,
            trailing,
        } => {
            go(callee);
            for a in args {
                go(&a.value);
            }
            if let Some(c) = trailing {
                walk_block(&c.body, true, out);
            }
        }
        ExprKind::If { conds, then, els } => {
            walk_conds(conds, inside, out);
            walk_block(then, inside, out);
            if let Some(x) = els {
                walk(x, inside, out);
            }
        }
        ExprKind::Block(b) => walk_block(b, inside, out),
        ExprKind::Match { subject, arms } => {
            go(subject);
            for arm in arms {
                arm.patterns
                    .iter()
                    .for_each(|p| walk_pattern(p, inside, out));
                if let Some(g) = &arm.guard {
                    walk(g, inside, out);
                }
                walk(&arm.body, inside, out);
            }
        }
        ExprKind::Do { body, catches } => {
            walk_block(body, inside, out);
            for (p, b) in catches {
                if let Some(p) = p {
                    walk_pattern(p, inside, out);
                }
                walk_block(b, inside, out);
            }
        }
        ExprKind::Closure(c) => walk_block(&c.body, true, out),
        _ => {}
    }
}

/// Where field `j` of an enum case is stored; slot 0 holds the case.
fn case_offset(j: usize) -> u32 {
    HEADER + SLOT * (j as u32 + 1)
}

/// Which case field each pattern argument is for: by label, else in order.
fn case_args<'e>(
    fields: &[(Option<String>, TyId)],
    args: &'e [varde_syntax::PatArg],
) -> Vec<(usize, &'e varde_syntax::PatArg)> {
    let mut out = Vec::new();
    for (i, a) in args.iter().enumerate() {
        let j = a
            .label
            .as_ref()
            .and_then(|l| {
                fields
                    .iter()
                    .position(|(n, _)| n.as_deref() == Some(&l.name))
            })
            .unwrap_or(i);
        if j < fields.len() {
            out.push((j, a));
        }
    }
    out
}

/// Where a statement is (for messages).
fn stmt_span(s: &Stmt) -> Span {
    match s {
        Stmt::Let { pattern, .. } => pattern.span,
        Stmt::Return(_, span) | Stmt::Break(span) | Stmt::Continue(span) => *span,
        Stmt::Throw(e) | Stmt::Expr(e) => e.span,
        Stmt::While { body, .. } | Stmt::Guard { body, .. } | Stmt::For { body, .. } => body.span,
        Stmt::Defer(b) => b.span,
        Stmt::Assign { target, .. } => target.span,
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
        if std::env::var("VARDE_DEBUG_NOT_YET").is_ok() {
            panic!("not yet at {span:?}");
        }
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
            Ty::Named(d, _) => match self.env.ty_info(*d) {
                // An enum whose cases carry no data is just its case number.
                Some(t) if t.kind == Kind::Enum && t.cases.iter().all(|c| c.fields.is_empty()) => {
                    Repr::I32
                }
                _ => Repr::Ptr,
            },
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

    /// `comptime expr` (D167). A number, `Bool` or `Char` becomes a function
    /// of its own that `run_comptimes` runs once the module is whole; the
    /// call is replaced by the value. Other types are still computed where
    /// they are used (docs/STUBS.md).
    fn comptime_expr(&mut self, f: &mut Fx<'a>, inner: &'a Expr, ty: TyId, span: Span) -> TyId {
        let Some(result) = self.repr(ty).val().filter(|_| self.repr(ty) != Repr::Ptr) else {
            return self.expr(f, inner);
        };
        let known = f.b.local_types().len() as u32;
        let (handlers, loops, temps) = (
            std::mem::take(&mut f.handlers),
            std::mem::take(&mut f.loops),
            std::mem::take(&mut f.temps),
        );
        f.b.open();
        self.expr(f, inner);
        let body = f.b.close();
        f.handlers = handlers;
        f.loops = loops;
        f.temps = temps;
        if uses_local_below(&body, known) {
            self.failed = Some(Diagnostic::new(span, COMPTIME_LOCAL));
            f.b.i64(0);
            return ty;
        }
        let func = Func {
            name: "comptime".to_string(),
            params: Vec::new(),
            results: vec![result],
            locals: f.b.local_types(),
            body,
            export: None,
        };
        let id = self.m.add_func(func);
        self.comptimes.push((id, span));
        f.b.call(id);
        ty
    }

    /// Runs the `comptime` functions and puts their values where they are
    /// called. The first one that fails ends the compilation.
    fn run_comptimes(&mut self) -> Result<(), Diagnostic> {
        if self.comptimes.is_empty() {
            return Ok(());
        }
        let mut values = Vec::new();
        {
            let mut machine = crate::comptime::Machine::new(&self.m, self.err);
            for (id, span) in &self.comptimes {
                match machine.run(*id) {
                    crate::comptime::Outcome::Value(c) => values.push((*id, c)),
                    crate::comptime::Outcome::Trap(why) => {
                        return Err(Diagnostic::new(*span, comptime_failed(why)));
                    }
                    crate::comptime::Outcome::TooLong => {
                        return Err(Diagnostic::new(*span, COMPTIME_TOO_LONG));
                    }
                    crate::comptime::Outcome::Unsupported => {}
                }
            }
        }
        for func in &mut self.m.funcs {
            crate::comptime::replace_calls(&mut func.body, &values);
        }
        Ok(())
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
        self.instance_as(id, subst, None)
    }

    /// `instance`, with `self` of type `over` for a protocol's default
    /// method used by a concrete type.
    fn instance_as(
        &mut self,
        id: DeclId,
        subst: HashMap<DeclId, TyId>,
        over: Option<TyId>,
    ) -> FuncId {
        let mut key: Vec<(DeclId, TyId)> = subst.iter().map(|(k, v)| (*k, *v)).collect();
        key.sort();
        if let Some(&f) = self.instances.get(&(id, key.clone(), over)) {
            return f;
        }
        let info = self
            .env
            .fn_info(id)
            .cloned()
            .expect("instance of a function");
        let self_repr = match over.or_else(|| self.self_ty(&info, &subst)) {
            Some(t) => self.repr(t),
            None => Repr::Void,
        };
        let mut params: Vec<ValType> = self_repr.val().into_iter().collect();
        for p in &info.params {
            let t = self.concrete(p.ty, &subst);
            params.extend(self.repr(t).val());
        }
        let ret = self.concrete(info.ret, &subst);
        let mut results: Vec<ValType> = self.repr(ret).val().into_iter().collect();
        if info.mutating {
            results.extend(self_repr.val());
        }
        // An async function, when called, gives its task.
        if Self::is_async_fn(&info) {
            results = vec![ValType::I32];
        }
        let f = self.m.add_func(Func {
            name: info.name.clone(),
            params,
            results,
            locals: vec![],
            body: vec![],
            export: None,
        });
        self.instances.insert((id, key, over), f);
        if let Some(t) = over {
            self.overrides.insert(f, t);
        }
        self.queue.push_back((f, id, subst));
        f
    }

    fn function(&mut self, id: FuncId, decl: DeclId, subst: HashMap<DeclId, TyId>) {
        let info = self.env.fn_info(decl).cloned().expect("function");
        if info.file != varde_types::env::STD {
            self.m.debug.0.push(crate::ir::DebugFunc {
                func: id,
                name: info.name.clone(),
                file: info.file,
                start: info.span.start,
                end: info.span.end,
                params: info.params.iter().map(|p| p.name.clone()).collect(),
            });
        }
        if Self::is_async_fn(&info) {
            self.async_function(id, decl, subst);
            return;
        }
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
            self_var: None,
            cells: HashSet::new(),
            borrowed: HashSet::new(),
            captured: HashSet::new(),
            trailing: None,
            handlers: Vec::new(),
            receiver: None,
            temps: Vec::new(),
            try_depth: 0,
            view: None,
            async_ctx: None,
            mut_self: info.mutating,
            owner: info.owner,
        };
        let Some(body) = info.body else {
            // Errors come in a later step; a function without a body is a
            // protocol requirement (docs/STUBS.md).
            self.not_yet(&f, info.span);
            return;
        };
        f.captured = captured_names(body);
        let mut index = 0;
        let st = match self.overrides.get(&id) {
            Some(t) => Some(*t),
            None => self.self_ty(&info, &f.subst),
        };
        if let Some(t) = st {
            let repr = self.repr(t);
            if repr != Repr::Void {
                f.self_var = Some(Var {
                    local: 0,
                    ty: t,
                    repr,
                });
                index = 1;
            }
        }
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
        if f.async_ctx.is_some() {
            self.async_exit(f, repr, false, tmp);
            return;
        }
        if let Some(l) = tmp {
            f.b.get(l);
        }
        if let Some(s) = f.self_var.filter(|_| f.mut_self) {
            f.b.get(s.local);
        }
        f.b.emit(Instr::Return);
    }

    /// The type of `self` in a method, if it has one.
    fn self_ty(&mut self, info: &FnInfo<'a>, subst: &HashMap<DeclId, TyId>) -> Option<TyId> {
        let owner = info.owner.filter(|_| !info.is_static)?;
        let t = match info.receiver {
            Some(r) => r,
            None => self_type(self.env, owner),
        };
        Some(self.concrete(t, subst))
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
            if v.repr == Repr::Ptr && !f.borrowed.contains(&v.local) {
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
        // An `await` in a condition becomes a `let` of its own (D31).
        let stmts: Vec<&'a Stmt> = if f.async_ctx.is_some() {
            b.stmts
                .iter()
                .flat_map(|s| asyn::hoist_awaits(s).unwrap_or_else(|| vec![s]))
                .collect()
        } else {
            b.stmts.iter().collect()
        };
        let n = stmts.len();
        for (i, s) in stmts.iter().copied().enumerate() {
            let tail = matches!((s, want), (Stmt::Expr(_), Some(_))) && i + 1 == n;
            // In an async function every statement runs only if the function
            // is running normally or resuming inside that statement (D31).
            if let Some(ctx) = f.async_ctx.clone()
                && !tail
            {
                let range = asyn::await_range(&ctx.numbers, s);
                if range.is_some() && !asyn::stmt_await_ok(s) {
                    // An `await` where resuming would repeat work: the
                    // user can put it in a `let` of its own.
                    self.not_yet(f, stmt_span(s));
                }
                f.b.get(ctx.state);
                f.b.op(Op::I32Eqz);
                if let Some((lo, hi)) = range {
                    f.b.get(ctx.state);
                    f.b.i32(lo as i32);
                    f.b.op(Op::I32GeU);
                    f.b.get(ctx.state);
                    f.b.i32(hi as i32);
                    f.b.op(Op::I32LeU);
                    f.b.op(Op::I32And);
                    f.b.op(Op::I32Or);
                }
                f.b.open();
                self.stmt(f, s);
                let body = f.b.close();
                f.b.emit(Instr::If(BlockType::Empty, body, vec![]));
                continue;
            }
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
            // `do` as a statement gives no value, whatever its body ends in.
            Stmt::Expr(Expr {
                kind: ExprKind::Do { body, catches },
                ..
            }) => self.do_expr(f, body, catches, Types::VOID) == Types::NEVER,
            Stmt::Expr(e) => {
                let t = self.expr(f, e);
                self.discard(f, t);
                t == Types::NEVER
            }
            Stmt::Let {
                pattern,
                init,
                mutable,
                ..
            } => {
                let ty = self.type_at(f, pattern.span);
                if let PatternKind::Bind(name) = &pattern.kind
                    && *mutable
                    && f.captured.contains(name)
                {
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
                    self.bind_cell(f, name, ty);
                    return false;
                }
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
                // The variables of `while let`, fresh in every round.
                f.scopes.push(Scope::default());
                // Resuming inside the body: no test, straight into it.
                let awaits = self.awaits_in_block(f, body).is_some();
                let started = self.rewind_guard_start(f, awaits);
                self.cond_tests(f, conds, exit);
                self.rewind_guard_end(f, started);
                f.loops.push(LoopCtx {
                    exit,
                    next: again,
                    break_from: depth,
                    continue_from: depth,
                });
                self.block_stmts(f, body);
                f.loops.pop();
                self.pop_scope(f);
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
                let awaits = self.awaits_in_block(f, body).is_some();
                let started = self.rewind_guard_start(f, awaits);
                self.cond_tests(f, conds, fail);
                f.b.br(ok);
                self.rewind_guard_end(f, started);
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
                let t = self.expr(f, e);
                let et = self.error_type();
                self.coerce(f, t, et, e.span);
                f.b.global_set(self.err);
                self.propagate(f);
                true
            }
        }
    }

    /// Branches to `fail` unless every condition holds.
    /// Branches to `fail` unless every condition holds. The variables of
    /// `let` conditions go into the innermost scope.
    fn cond_tests(&mut self, f: &mut Fx<'a>, conds: &'a [Cond], fail: Label) {
        // Declared (and zeroed) first, so a failing condition can release
        // what the ones before it bound.
        let mark = f.scopes.last().map_or(0, |s| s.vars.len());
        for c in conds {
            if let Cond::Let(p, _) = c {
                self.declare_binds(f, p);
            }
        }
        let declared: Vec<Var> = f
            .scopes
            .last()
            .map(|s| s.vars[mark..].iter().map(|(_, v)| *v).collect())
            .unwrap_or_default();
        let passed = f.b.open();
        let failed = f.b.open();
        for c in conds {
            match c {
                Cond::Expr(e) => {
                    self.expr(f, e);
                    f.b.op(Op::I32Eqz);
                    f.b.br_if(failed);
                }
                Cond::Let(p, e) => self.cond_let(f, p, e, failed),
            }
        }
        f.b.br(passed);
        f.close_block(BlockType::Empty);
        self.unbind(f, &declared);
        f.b.br(fail);
        f.close_block(BlockType::Empty);
    }

    /// Releases bound variables on a failure path and zeroes them, so the
    /// scope's own cleanup finds nothing more to release.
    fn unbind(&mut self, f: &mut Fx<'a>, vars: &[Var]) {
        for v in vars.iter().filter(|v| v.repr == Repr::Ptr) {
            f.b.get(v.local);
            f.b.call(self.rt.release);
            f.b.i32(0);
            f.b.set(v.local);
        }
    }

    /// `let pattern = e` as a condition. On an optional value whose
    /// pattern is for the wrapped type, the value must not be nil.
    fn cond_let(&mut self, f: &mut Fx<'a>, p: &'a Pattern, e: &'a Expr, failed: Label) {
        let st = self.expr(f, e);
        let Some(vt) = self.repr(st).val() else {
            return;
        };
        let s = f.b.local(vt);
        f.b.set(s);
        let pt = self.type_at(f, p.span);
        let ok = f.b.open();
        let bad = f.b.open();
        let (v, vty) = match self.optional_inner(st) {
            Some(inner) if inner == pt || matches!(p.kind, PatternKind::Bind(_)) => {
                f.b.get(s);
                f.b.op(Op::I32Eqz);
                f.b.br_if(bad);
                (self.unwrap_into(f, s, inner), inner)
            }
            _ => (s, st),
        };
        self.test(f, p, v, vty, bad);
        f.b.br(ok);
        f.close_block(BlockType::Empty);
        f.b.get(s);
        self.discard(f, st);
        f.b.br(failed);
        f.close_block(BlockType::Empty);
        self.bind(f, p, v, vty);
        f.b.get(s);
        self.discard(f, st);
    }

    /// Creates the variables a pattern binds, in the innermost scope,
    /// holding nothing yet.
    fn declare_binds(&mut self, f: &mut Fx<'a>, p: &'a Pattern) {
        match &p.kind {
            PatternKind::Bind(name) => {
                let ty = self.type_at(f, p.span);
                let repr = self.repr(ty);
                if let Some(t) = repr.val() {
                    let local = f.b.local(t);
                    if repr == Repr::Ptr {
                        f.b.i32(0);
                        f.b.set(local);
                    }
                    f.bind(name, Var { local, ty, repr });
                }
            }
            PatternKind::Tuple(ps) => {
                for q in ps {
                    self.declare_binds(f, q);
                }
            }
            PatternKind::Case { args, .. } => {
                for a in args {
                    self.declare_binds(f, &a.pattern);
                }
            }
            _ => {}
        }
    }

    /// The value inside the optional in local `o` (not nil), borrowed,
    /// in a new local.
    fn unwrap_into(&mut self, f: &mut Fx<'a>, o: u32, inner: TyId) -> u32 {
        let repr = self.repr(inner);
        let t = repr.val().unwrap_or(ValType::I32);
        let v = f.b.local(t);
        f.b.get(o);
        if self.opt_boxed(inner) {
            f.b.load(mem(repr), HEADER);
        }
        f.b.set(v);
        v
    }

    /// Whether `T?` is a box around the value (D21): for anything that is
    /// not a pointer, and for `T??`, where nil and `.some(nil)` differ.
    fn opt_boxed(&self, inner: TyId) -> bool {
        self.repr(inner) != Repr::Ptr || self.optional_inner(inner).is_some()
    }

    /// Replaces the owned optional on the stack (not nil) by its owned
    /// value.
    fn unwrap_owned(&mut self, f: &mut Fx<'a>, inner: TyId) {
        if !self.opt_boxed(inner) {
            return;
        }
        let o = f.b.local(ValType::I32);
        f.b.set(o);
        let v = self.unwrap_into(f, o, inner);
        f.b.get(v);
        if self.repr(inner) == Repr::Ptr {
            f.b.get(v);
            f.b.call(self.rt.retain);
        }
        f.b.get(o);
        f.b.call(self.rt.release);
    }

    /// The cases of an enum type with their field types made concrete.
    fn enum_cases(&mut self, ty: TyId) -> Option<Vec<Case>> {
        let Ty::Named(d, args) = self.env.types.get(ty).clone() else {
            return None;
        };
        let info = self.env.ty_info(d).filter(|t| t.kind == Kind::Enum)?;
        let subst: HashMap<DeclId, TyId> = info.generics.iter().copied().zip(args).collect();
        let cases = info.cases.clone();
        Some(
            cases
                .into_iter()
                .map(|c| {
                    let fields = c
                        .fields
                        .into_iter()
                        .map(|(l, t)| (l, self.concrete(t, &subst)))
                        .collect();
                    (c.name, fields)
                })
                .collect(),
        )
    }

    /// Fails to `fail` unless the borrowed value in local `v` (of type
    /// `ty`) matches. Binds nothing and runs no code with effects.
    fn test(&mut self, f: &mut Fx<'a>, p: &'a Pattern, v: u32, ty: TyId, fail: Label) {
        if let Some((x, concrete)) = self.unbox_for(f, p, v, ty, Some(fail)) {
            return self.test(f, p, x, concrete, fail);
        }
        match &p.kind {
            PatternKind::Wildcard | PatternKind::Bind(_) => {}
            PatternKind::Literal(e) if matches!(e.kind, ExprKind::Nil) => {
                f.b.get(v);
                f.b.br_if(fail);
            }
            PatternKind::Literal(e) => {
                let (v, ty) = match self.optional_inner(ty) {
                    Some(inner) => {
                        f.b.get(v);
                        f.b.op(Op::I32Eqz);
                        f.b.br_if(fail);
                        (self.unwrap_into(f, v, inner), inner)
                    }
                    None => (v, ty),
                };
                self.owned_copy(f, v, ty);
                let t = self.expr(f, e);
                self.coerce(f, t, ty, e.span);
                self.compare(f, BinOp::Eq, ty, e.span);
                f.b.op(Op::I32Eqz);
                f.b.br_if(fail);
            }
            PatternKind::Range {
                low,
                high,
                inclusive,
            } => {
                for (bound, op) in [
                    (low, BinOp::Ge),
                    (high, if *inclusive { BinOp::Le } else { BinOp::Lt }),
                ] {
                    self.owned_copy(f, v, ty);
                    let t = self.expr(f, bound);
                    self.coerce(f, t, ty, bound.span);
                    self.compare(f, op, ty, bound.span);
                    f.b.op(Op::I32Eqz);
                    f.b.br_if(fail);
                }
            }
            PatternKind::Tuple(ps) => {
                let Some(slots) = self.slots(ty) else {
                    self.not_yet(f, p.span);
                    return;
                };
                for (q, slot) in ps.iter().zip(slots) {
                    let x = self.field_into(f, v, slot.repr, slot.offset);
                    self.test(f, q, x, slot.ty, fail);
                }
            }
            PatternKind::Case { name, args, .. } => {
                if let Some(inner) = self.optional_inner(ty) {
                    f.b.get(v);
                    if name.name == "none" {
                        f.b.br_if(fail);
                        return;
                    }
                    f.b.op(Op::I32Eqz);
                    f.b.br_if(fail);
                    if let Some(a) = args.first() {
                        let x = self.unwrap_into(f, v, inner);
                        self.test(f, &a.pattern, x, inner, fail);
                    }
                    return;
                }
                let Some(cases) = self.enum_cases(ty) else {
                    self.not_yet(f, p.span);
                    return;
                };
                let Some(index) = cases.iter().position(|c| c.0 == name.name) else {
                    self.not_yet(f, p.span);
                    return;
                };
                f.b.get(v);
                if self.repr(ty) == Repr::Ptr {
                    f.b.load(Mem::I32, HEADER);
                }
                f.b.i32(index as i32);
                f.b.op(Op::I32Ne);
                f.b.br_if(fail);
                let fields = &cases[index].1;
                for (j, a) in case_args(fields, args) {
                    let ft = fields[j].1;
                    let x = self.field_into(f, v, self.repr(ft), case_offset(j));
                    self.test(f, &a.pattern, x, ft, fail);
                }
            }
            PatternKind::Is(t) => match self.resolve_type(t) {
                Some(target) if self.is_protocol(ty) => {
                    self.proto_is(f, v, target);
                    f.b.op(Op::I32Eqz);
                    f.b.br_if(fail);
                }
                _ => self.not_yet(f, p.span),
            },
        }
    }

    /// A case pattern on a protocol value (`catch .tom`): the value inside
    /// the box, borrowed, after checking (with `fail`) that it is of the
    /// pattern's type.
    fn unbox_for(
        &mut self,
        f: &mut Fx<'a>,
        p: &'a Pattern,
        v: u32,
        ty: TyId,
        fail: Option<Label>,
    ) -> Option<(u32, TyId)> {
        if !matches!(p.kind, PatternKind::Case { .. } | PatternKind::Literal(_))
            || !self.is_protocol(ty)
        {
            return None;
        }
        let pt = self.type_at(f, p.span);
        if self.is_protocol(pt) || pt == Types::ERROR {
            return None;
        }
        if let Some(fail) = fail {
            self.proto_is(f, v, pt);
            f.b.op(Op::I32Eqz);
            f.b.br_if(fail);
        }
        let repr = self.repr(pt);
        let x = f.b.local(repr.val().unwrap_or(ValType::I32));
        if repr != Repr::Void {
            f.b.get(v);
            f.b.load(mem(repr), HEADER + SLOT);
            f.b.set(x);
        }
        Some((x, pt))
    }

    /// Fills the variables a matched pattern binds (declared before),
    /// from the borrowed value in local `v`.
    fn bind(&mut self, f: &mut Fx<'a>, p: &'a Pattern, v: u32, ty: TyId) {
        if let Some((x, concrete)) = self.unbox_for(f, p, v, ty, None) {
            return self.bind(f, p, x, concrete);
        }
        match &p.kind {
            PatternKind::Bind(name) => {
                if let Some(var) = f.lookup(name) {
                    self.owned_copy(f, v, var.ty);
                    f.b.set(var.local);
                }
            }
            PatternKind::Tuple(ps) => {
                let slots = self.slots(ty).unwrap_or_default();
                for (q, slot) in ps.iter().zip(slots) {
                    let x = self.field_into(f, v, slot.repr, slot.offset);
                    self.bind(f, q, x, slot.ty);
                }
            }
            PatternKind::Case { args, name, .. } => {
                if let Some(inner) = self.optional_inner(ty) {
                    if let Some(a) = args.first() {
                        let x = self.unwrap_into(f, v, inner);
                        self.bind(f, &a.pattern, x, inner);
                    }
                    return;
                }
                let cases = self.enum_cases(ty).unwrap_or_default();
                let Some(index) = cases.iter().position(|c| c.0 == name.name) else {
                    return;
                };
                let fields = &cases[index].1;
                for (j, a) in case_args(fields, args) {
                    let ft = fields[j].1;
                    let x = self.field_into(f, v, self.repr(ft), case_offset(j));
                    self.bind(f, &a.pattern, x, ft);
                }
            }
            _ => {}
        }
    }

    /// Loads a field of the borrowed instance in `v` into a new local
    /// (borrowed too).
    fn field_into(&mut self, f: &mut Fx<'a>, v: u32, repr: Repr, offset: u32) -> u32 {
        let t = repr.val().unwrap_or(ValType::I32);
        let x = f.b.local(t);
        if repr != Repr::Void {
            f.b.get(v);
            f.b.load(mem(repr), offset);
            f.b.set(x);
        }
        x
    }

    /// Pushes an owned copy of the borrowed value in local `v`.
    fn owned_copy(&mut self, f: &mut Fx<'a>, v: u32, ty: TyId) {
        let repr = self.repr(ty);
        if repr == Repr::Void {
            return;
        }
        f.b.get(v);
        if repr == Repr::Ptr {
            f.b.get(v);
            f.b.call(self.rt.retain);
        }
    }

    /// `match subject { arms }`: the first arm whose pattern (and guard)
    /// holds gives the value.
    fn match_expr(&mut self, f: &mut Fx<'a>, subject: &'a Expr, arms: &'a [Arm], ty: TyId) -> TyId {
        // In an async function an `await` in an arm is resumed into (D31):
        // the subject is not evaluated again, and the arm is chosen by where
        // the `await` is.
        let arm_ranges: Vec<Option<(u32, u32)>> = arms
            .iter()
            .map(|a| self.awaits_in_expr(f, &a.body))
            .collect();
        let awaits = arm_ranges.iter().any(Option::is_some);
        let subject_guard = self.rewind_guard_start(f, awaits);
        let st = self.expr(f, subject);
        let vt = self.repr(st).val().unwrap_or(ValType::I32);
        let s = f.b.local(vt);
        if self.repr(st) == Repr::Void {
            f.b.i32(0);
        }
        f.b.set(s);
        self.rewind_guard_end(f, subject_guard);
        // The subject lives in a scope of its own, released on every exit.
        f.scopes.push(Scope::default());
        if self.repr(st) == Repr::Ptr {
            f.bind(
                "",
                Var {
                    local: s,
                    ty: st,
                    repr: Repr::Ptr,
                },
            );
        }
        let repr = self.repr(ty);
        let want = (repr != Repr::Void).then_some(ty);
        let end = f.b.open();
        let mut all_never = true;
        for (k, arm) in arms.iter().enumerate() {
            let next = f.b.open();
            f.scopes.push(Scope::default());
            let declare_guard = self.rewind_guard_start(f, awaits);
            if let Some(first) = arm.patterns.first() {
                self.declare_binds(f, first);
            }
            self.rewind_guard_end(f, declare_guard);
            let declared: Vec<Var> = f
                .scopes
                .last()
                .map(|sc| sc.vars.iter().map(|(_, v)| *v).collect())
                .unwrap_or_default();
            let matched = f.b.open();
            if awaits && let Some(state) = f.async_ctx.as_ref().map(|c| c.state) {
                // Resuming: this arm if the `await` is in it, else the next.
                f.b.get(state);
                f.b.open();
                self.state_in(f, arm_ranges[k]);
                f.b.br_if(matched);
                f.b.br(next);
                let resuming = f.b.close();
                f.b.emit(Instr::If(BlockType::Empty, resuming, vec![]));
            }
            for p in &arm.patterns {
                let attempt = f.b.open();
                self.test(f, p, s, st, attempt);
                self.bind(f, p, s, st);
                f.b.br(matched);
                f.close_block(BlockType::Empty);
            }
            f.b.br(next);
            f.close_block(BlockType::Empty);
            if let Some(g) = &arm.guard {
                let guard_started = self.rewind_guard_start(f, awaits);
                let ok = f.b.open();
                self.expr(f, g);
                f.b.br_if(ok);
                self.unbind(f, &declared);
                f.b.br(next);
                f.close_block(BlockType::Empty);
                self.rewind_guard_end(f, guard_started);
            }
            let t = self.expr(f, &arm.body);
            if t == Types::NEVER {
                f.scopes.pop();
            } else {
                all_never = false;
                match want {
                    Some(w) => self.coerce(f, t, w, arm.body.span),
                    None => self.discard(f, t),
                }
                self.pop_scope(f);
                f.b.br(end);
            }
            f.close_block(BlockType::Empty);
        }
        // The checker proved the arms cover every value.
        f.b.trap();
        f.close_block(repr.block());
        self.pop_scope(f);
        if all_never {
            f.b.trap();
            Types::NEVER
        } else {
            want.unwrap_or(Types::VOID)
        }
    }

    fn for_loop(&mut self, f: &mut Fx<'a>, pattern: &'a Pattern, seq: &'a Expr, body: &'a Block) {
        enum Kind {
            Range {
                i: u32,
                end: u32,
                inclusive: bool,
            },
            Text {
                s: u32,
                at: u32,
            },
            Array {
                a: u32,
                at: u32,
                elem: TyId,
            },
            /// A `Range` value: whether the end is included is known only
            /// when the program runs.
            RangeValue {
                i: u32,
                end: u32,
                incl: u32,
            },
            /// A type that conforms to `Sequence`: its own `neste` is called
            /// on a copy until it gives nil (D162).
            Iter {
                it: Option<u32>,
                next: FuncId,
            },
        }
        let elem = self.type_at(f, pattern.span);
        let seq_ty = self.type_at(f, seq.span);
        // The scope of the loop itself: the sequence and the counters.
        f.scopes.push(Scope::default());
        let outer = f.scopes.len();
        // Resuming inside the body: the sequence and counters are in the
        // frame already, and the head has run for this element.
        let awaits = self.awaits_in_block(f, body).is_some();
        let init_guard = self.rewind_guard_start(f, awaits);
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
            _ if self.is_range(seq_ty) && self.repr(elem) == Repr::I64 => {
                let r = f.b.local(ValType::I32);
                self.expr(f, seq);
                f.b.set(r);
                let (i, end, incl) = self.range_parts(f, r);
                f.b.get(r);
                f.b.call(self.rt.release);
                Kind::RangeValue { i, end, incl }
            }
            _ if self.arr_elem(seq_ty).is_some() => {
                let elem = self.arr_elem(seq_ty).unwrap_or(Types::ERROR);
                let a = f.b.local(ValType::I32);
                self.expr(f, seq);
                f.b.set(a);
                f.bind(
                    "",
                    Var {
                        local: a,
                        ty: seq_ty,
                        repr: Repr::Ptr,
                    },
                );
                // Set every time: the loop may itself be inside a loop.
                let at = f.b.local(ValType::I32);
                f.b.i32(0);
                f.b.set(at);
                Kind::Array { a, at, elem }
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
                f.b.i32(0);
                f.b.set(at);
                Kind::Text { s, at }
            }
            _ if let Some((impl_id, impl_subst)) = self.find_impl(seq_ty, "neste") => {
                let next = self.instance(impl_id, impl_subst);
                let repr = self.repr(seq_ty);
                let it = repr.val().map(|t| f.b.local(t));
                self.expr(f, seq);
                if let Some(l) = it {
                    f.b.set(l);
                    // The iterator is released with the loop's scope.
                    if repr == Repr::Ptr {
                        f.bind(
                            "",
                            Var {
                                local: l,
                                ty: seq_ty,
                                repr,
                            },
                        );
                    }
                }
                Kind::Iter { it, next }
            }
            _ => {
                self.not_yet(f, seq.span);
                f.scopes.pop();
                return;
            }
        };
        self.rewind_guard_end(f, init_guard);
        let unsigned = self.prim(elem) == Some(Prim::UInt64);
        let exit = f.b.open();
        let again = f.b.open();
        let head_guard = self.rewind_guard_start(f, awaits);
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
            Kind::RangeValue { i, end, incl } => {
                // Past the end, or at it when it is not included.
                f.b.get(i);
                f.b.get(end);
                f.b.op(if unsigned { Op::I64GtU } else { Op::I64GtS });
                f.b.get(incl);
                f.b.op(Op::I32Eqz);
                f.b.get(i);
                f.b.get(end);
                f.b.op(Op::I64Eq);
                f.b.op(Op::I32And);
                f.b.op(Op::I32Or);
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
            Kind::Iter { it, next } => {
                // The iterator goes into the call and comes back changed,
                // after the element (or nil).
                if let Some(l) = it {
                    f.b.get(l);
                }
                f.b.call(next);
                if let Some(l) = it {
                    f.b.set(l);
                }
                let o = f.b.local(ValType::I32);
                f.b.tee(o);
                f.b.op(Op::I32Eqz);
                f.b.br_if(exit);
                f.b.get(o);
                self.unwrap_owned(f, elem);
            }
            Kind::Array { a, at, elem } => {
                f.b.get(at);
                f.b.get(a);
                f.b.load(Mem::I32, ARR_LEN);
                f.b.op(Op::I32GeU);
                f.b.br_if(exit);
                let x = f.b.local(self.repr(elem).val().unwrap_or(ValType::I32));
                Self::elem_at(f, a, at, Self::compact(elem));
                f.b.load(self.elem_mem(elem).0, ARR_ELEMS);
                f.b.set(x);
                f.b.get(at);
                f.b.i32(1);
                f.b.op(Op::I32Add);
                f.b.set(at);
                self.owned_copy(f, x, elem);
            }
        }
        f.scopes.push(Scope::default());
        self.bind_pattern(f, pattern, elem);
        self.rewind_guard_end(f, head_guard);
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
        if let Kind::RangeValue { i, end, incl } = kind {
            f.b.get(incl);
            f.b.get(i);
            f.b.get(end);
            f.b.op(Op::I64Eq);
            f.b.op(Op::I32And);
            f.b.br_if(exit);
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
                // `let (x, y) = ...`: always matches (the checker made sure).
                let Some(t) = self.repr(ty).val() else { return };
                let s = f.b.local(t);
                f.b.set(s);
                self.declare_binds(f, p);
                self.bind(f, p, s, ty);
                f.b.get(s);
                self.discard(f, ty);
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
        let bin = match op {
            AssignOp::Set => None,
            AssignOp::Add => Some(BinOp::Add),
            AssignOp::Sub => Some(BinOp::Sub),
            AssignOp::Mul => Some(BinOp::Mul),
            AssignOp::Div => Some(BinOp::Div),
            AssignOp::Rem => Some(BinOp::Rem),
        };
        if let ExprKind::Index(base, index) = &target.kind
            && let bt = self.type_at(f, base.span)
            && matches!(self.env.types.get(bt), Ty::Dict(..))
        {
            if bin.is_some() {
                self.not_yet(f, target.span);
            } else {
                self.dict_set(f, target, base, index, value);
            }
            return;
        }
        if self.writes_element(f, target) {
            self.assign_element(f, target, bin, value);
            return;
        }
        let Some(place) = self.place(f, Some(target)) else {
            self.not_yet(f, target.span);
            return;
        };
        let ty = self.place_ty(&place);
        let Some(vt) = self.repr(ty).val() else {
            self.end_place(f, &place);
            return;
        };
        let v = f.b.local(vt);
        // A throwing value must not leak the instance the place holds.
        let mark = f.temps.len();
        if let Place::Field {
            parent,
            owned: true,
            ..
        } = &place
            && self.may_throw(f, value)
        {
            f.temps.push(*parent);
        }
        if let Some(bin) = bin {
            self.take(f, &place);
            let held = self.hold(f, ty, self.may_throw(f, value));
            // The place still owns the old value unless `take` copied it;
            // only a copy is released by the error path (else the value
            // is released twice).
            if let Some(h) = held
                && !Self::take_copies(&place)
                && let Some(i) = f.temps.iter().rposition(|t| *t == h)
            {
                f.temps.remove(i);
            }
            let t = self.expr(f, value);
            self.coerce(f, t, ty, value.span);
            if held.is_some() {
                let r = f.b.local(vt);
                f.b.set(r);
                Self::unhold(f, held);
                f.b.get(r);
            }
            f.temps.truncate(mark);
            self.arith(f, bin, ty, target.span);
            f.b.set(v);
            self.put(f, &place, v, false);
        } else {
            let t = self.expr(f, value);
            self.coerce(f, t, ty, value.span);
            f.temps.truncate(mark);
            f.b.set(v);
            // The old value goes after the new one exists: `s = s + "x"`.
            self.put(f, &place, v, true);
        }
        self.end_place(f, &place);
    }

    /// A write into an array element (D115): the indices and the class
    /// instances on the way, then the value, then the place, so no Varde
    /// code runs between computing the element's address and the write.
    /// A compound assignment reads the old value after the new operand.
    fn assign_element(
        &mut self,
        f: &mut Fx<'a>,
        target: &'a Expr,
        bin: Option<BinOp>,
        value: &'a Expr,
    ) {
        let ty = self.type_at(f, target.span);
        let owned = self.pre_place(f, target);
        let operand = match self.repr(ty).val() {
            Some(_) => {
                let t = self.expr(f, value);
                self.coerce(f, t, ty, value.span);
                self.hold(f, ty, true)
            }
            None => None,
        };
        let found = self.place(f, Some(target));
        self.end_pre(f, target, &owned);
        let Some(place) = found else {
            self.not_yet(f, target.span);
            return;
        };
        let Some(vt) = self.repr(ty).val() else {
            self.end_place(f, &place);
            return;
        };
        let v = f.b.local(vt);
        if let Some(bin) = bin {
            self.take(f, &place);
            Self::unhold(f, operand);
            self.arith(f, bin, ty, target.span);
            f.b.set(v);
            self.put(f, &place, v, false);
        } else {
            Self::unhold(f, operand);
            f.b.set(v);
            // The old value goes after the new one exists: `s = s + "x"`.
            self.put(f, &place, v, true);
        }
        self.end_place(f, &place);
    }

    /// Whether the place `target` names is (inside) an array element, so a
    /// write through it uses an address into the array's block.
    fn writes_element(&mut self, f: &Fx<'a>, target: &'a Expr) -> bool {
        match &target.kind {
            ExprKind::Paren(inner) => self.writes_element(f, inner),
            ExprKind::Member(base, _) => {
                let bt = self.type_at(f, base.span);
                !self.is_class(bt) && self.writes_element(f, base)
            }
            ExprKind::Index(base, _) => {
                let bt = self.type_at(f, base.span);
                matches!(self.env.types.get(bt), Ty::Array(_))
            }
            _ => false,
        }
    }

    /// Evaluates the Varde code inside the place `target` names, left to
    /// right, before the place itself (D115): every array index, and the
    /// class instance a field is written in. `place` then runs no Varde
    /// code between computing an element's address and the write, so the
    /// code cannot move or free the block the address points into. Returns
    /// the owned instance locals; they wait in `f.temps` until `place`
    /// takes them (`end_pre`).
    fn pre_place(&mut self, f: &mut Fx<'a>, target: &'a Expr) -> Vec<u32> {
        let mut owned = Vec::new();
        self.pre_walk(f, target, &mut owned);
        owned
    }

    fn pre_walk(&mut self, f: &mut Fx<'a>, target: &'a Expr, owned: &mut Vec<u32>) {
        match &target.kind {
            ExprKind::Paren(inner) => self.pre_walk(f, inner, owned),
            ExprKind::Member(base, _) => {
                let bt = self.type_at(f, base.span);
                if self.is_class(bt) {
                    self.expr(f, base);
                    let l = f.b.local(ValType::I32);
                    f.b.set(l);
                    f.temps.push(l);
                    owned.push(l);
                    self.pre.insert(key(base), l);
                } else {
                    self.pre_walk(f, base, owned);
                }
            }
            ExprKind::Index(base, index) => {
                let bt = self.type_at(f, base.span);
                if !matches!(self.env.types.get(bt), Ty::Array(_)) {
                    return;
                }
                self.pre_walk(f, base, owned);
                self.expr(f, index);
                let l = f.b.local(ValType::I64);
                f.b.set(l);
                self.pre.insert(key(index), l);
            }
            _ => {}
        }
    }

    /// The owned instance locals of `pre_place` stop waiting in `f.temps`:
    /// the place now owns them (or, if `place` failed, they are released).
    fn end_pre(&mut self, f: &mut Fx<'a>, target: &'a Expr, owned: &[u32]) {
        for l in owned {
            if let Some(i) = f.temps.iter().rposition(|t| t == l) {
                f.temps.remove(i);
            }
        }
        // Anything `place` did not take (it gave up on the target).
        let mut left = Vec::new();
        Self::pre_keys(target, &mut left);
        for k in left {
            if let Some(l) = self.pre.remove(&k)
                && owned.contains(&l)
            {
                f.b.get(l);
                f.b.call(self.rt.release);
            }
        }
    }

    fn pre_keys(target: &'a Expr, out: &mut Vec<usize>) {
        match &target.kind {
            ExprKind::Paren(inner) => Self::pre_keys(inner, out),
            ExprKind::Member(base, _) => {
                out.push(key(base));
                Self::pre_keys(base, out);
            }
            ExprKind::Index(base, index) => {
                out.push(key(index));
                Self::pre_keys(base, out);
            }
            _ => {}
        }
    }

    fn place_ty(&self, p: &Place<'a>) -> TyId {
        match p {
            Place::Local(v) => v.ty,
            Place::Field { slot, .. } => slot.ty,
            Place::Elem { ty, .. } => *ty,
        }
    }

    /// Finds the place `target` names (`None`: `self`), evaluating the
    /// instances on the way. Struct instances on the way are made unique,
    /// so writing to them cannot be seen through other copies.
    fn place(&mut self, f: &mut Fx<'a>, target: Option<&'a Expr>) -> Option<Place<'a>> {
        let Some(target) = target else {
            return f.self_var.map(Place::Local);
        };
        match &target.kind {
            ExprKind::SelfRef => f.self_var.map(Place::Local),
            ExprKind::Paren(inner) => self.place(f, Some(inner)),
            ExprKind::Ident(name) => {
                if let Some(v) = f.lookup(name) {
                    if f.cells.contains(&v.local) {
                        return Some(self.cell_place(v));
                    }
                    return Some(Place::Local(v));
                }
                let sv = f.self_var?;
                let slot = self.slot(sv.ty, name)?;
                self.field_place(f, Place::Local(sv), slot)
            }
            ExprKind::Member(base, name) => {
                let bt = self.type_at(f, base.span);
                let slot = self.slot(bt, &name.name)?;
                if self.is_class(bt) {
                    // A class instance is shared; write into it directly.
                    let parent = match self.pre.remove(&key(base)) {
                        Some(l) => l,
                        None => {
                            self.expr(f, base);
                            let parent = f.b.local(ValType::I32);
                            f.b.set(parent);
                            parent
                        }
                    };
                    return Some(Place::Field {
                        parent,
                        owned: true,
                        unique: false,
                        slot,
                    });
                }
                let base_place = self.place(f, Some(base))?;
                self.field_place(f, base_place, slot)
            }
            ExprKind::Index(base, index) => {
                let bt = self.type_at(f, base.span);
                let Ty::Array(elem) = self.env.types.get(bt).clone() else {
                    return None;
                };
                let base_place = self.place(f, Some(base))?;
                self.unique_at(f, &base_place, bt);
                self.end_place(f, &base_place);
                let arr = f.b.local(ValType::I32);
                f.b.set(arr);
                match self.pre.remove(&key(index)) {
                    Some(l) => f.b.get(l),
                    None => {
                        self.expr(f, index);
                    }
                }
                let addr = self.elem_addr(f, arr, elem);
                Some(Place::Elem {
                    addr,
                    ty: elem,
                    repr: self.repr(elem),
                })
            }
            _ => None,
        }
    }

    /// With the index (i64) on the stack: traps unless it is inside the
    /// array in local `arr`, and returns a local with the element's
    /// address minus `ARR_ELEMS`.
    fn elem_addr(&mut self, f: &mut Fx<'a>, arr: u32, elem: TyId) -> u32 {
        let i = f.b.local(ValType::I64);
        f.b.tee(i);
        f.b.get(arr);
        f.b.load(Mem::I32, ARR_LEN);
        f.b.op(Op::I64ExtendI32U);
        f.b.op(Op::I64GeU);
        f.b.if_(|b| b.trap());
        let addr = f.b.local(ValType::I32);
        f.b.get(arr);
        f.b.get(i);
        f.b.op(Op::I32WrapI64);
        if !Self::compact(elem) {
            f.b.i32(8);
            f.b.op(Op::I32Mul);
        }
        f.b.op(Op::I32Add);
        f.b.set(addr);
        addr
    }

    /// The value in a cell, as a place.
    fn cell_place(&mut self, v: Var) -> Place<'a> {
        Place::Field {
            parent: v.local,
            owned: false,
            unique: false,
            slot: Slot {
                name: String::new(),
                ty: v.ty,
                repr: self.repr(v.ty),
                weak: false,
                state: false,
                offset: HEADER,
                init: None,
            },
        }
    }

    /// Puts the owned value on the stack in a new cell bound to `name`.
    fn bind_cell(&mut self, f: &mut Fx<'a>, name: &str, ty: TyId) {
        let repr = self.repr(ty);
        let Some(vt) = repr.val() else { return };
        let v = f.b.local(vt);
        f.b.set(v);
        let drop = if repr == Repr::Ptr {
            // Same as a box: release the one slot.
            f.b.i32(0);
            self.box_ptr(f);
            let c = f.b.local(ValType::I32);
            f.b.set(c);
            f.b.get(c);
            f.b.get(v);
            f.b.store(Mem::I32, HEADER);
            f.b.get(c);
            None
        } else {
            Some(())
        };
        if drop.is_some() {
            f.b.get(v);
            self.box_scalar(f, repr);
        }
        let c = f.b.local(ValType::I32);
        f.b.set(c);
        f.cells.insert(c);
        f.bind(
            name,
            Var {
                local: c,
                ty,
                repr: Repr::Ptr,
            },
        );
    }

    /// The field `slot` of the instance at `base`.
    fn field_place(
        &mut self,
        f: &mut Fx<'a>,
        base: Place<'a>,
        slot: Slot<'a>,
    ) -> Option<Place<'a>> {
        let base_ty = self.place_ty(&base);
        let class = self.is_class(base_ty);
        if class {
            // Our own reference to the shared instance.
            match &base {
                Place::Local(v) => self.read_var(f, *v),
                Place::Field { parent, slot, .. } => {
                    f.b.get(*parent);
                    self.load_field(f, slot);
                }
                Place::Elem { addr, .. } => {
                    f.b.get(*addr);
                    f.b.load(Mem::I32, ARR_ELEMS);
                    let v = f.b.local(ValType::I32);
                    f.b.tee(v);
                    f.b.get(v);
                    f.b.call(self.rt.retain);
                }
            }
        } else {
            // Borrowed from `base`, which owns the unique block.
            self.unique_at(f, &base, base_ty);
        }
        self.end_place(f, &base);
        let parent = f.b.local(ValType::I32);
        f.b.set(parent);
        Some(Place::Field {
            parent,
            owned: class,
            unique: !class,
            slot,
        })
    }

    /// Makes the struct block at `p` unique and leaves it on the stack
    /// (borrowed: `p` still owns it).
    fn unique_at(&mut self, f: &mut Fx<'a>, p: &Place<'a>, ty: TyId) {
        let v = f.b.local(ValType::I32);
        // A field of a class instance (`self.xs[i] = v`,
        // `self.decls[i].n += 1`): `take` would copy the field's reference,
        // so the block would have two owners and `arr_reserve` or `unique`
        // would copy it on every write. Both take over the reference they
        // are given and run no Varde code, so the field hands over its own
        // reference here and the result is stored back raw: nothing can
        // read the field in between. The field ends up holding a block with
        // one owner, as before; it is the same block when nothing else
        // shares it (D114, stage0 probe `stage0_class_field_element_store_cost`).
        let steal = matches!(
            p,
            Place::Field { unique: false, slot, .. } if !slot.weak && slot.repr == Repr::Ptr
        );
        if steal && let Place::Field { parent, slot, .. } = p {
            f.b.get(*parent);
            f.b.load(Mem::I32, slot.offset);
        } else {
            self.take(f, p);
        }
        // Arrays and dictionaries (lists of pairs) share one layout.
        if let Some(elem) = self.arr_elem(ty) {
            f.b.i32(0);
            f.b.i32(i32::from(self.repr(elem) == Repr::Ptr));
            f.b.call(self.rt.arr_reserve);
        } else {
            let unique = self.type_fns(ty).unique;
            f.b.call(unique);
        }
        f.b.tee(v);
        if steal {
            self.put_raw(f, p, v);
        } else {
            self.put(f, p, v, false);
        }
    }

    /// Whether `take` makes a copy (a retained reference) of the value:
    /// a field of a shared class instance, or a weak one.
    fn take_copies(p: &Place<'a>) -> bool {
        matches!(p, Place::Field { unique, slot, .. } if !*unique || slot.weak)
    }

    /// Moves the value out of the place, leaving it to be `put` back. A
    /// field of a shared class instance cannot be moved: it is copied.
    fn take(&mut self, f: &mut Fx<'a>, p: &Place<'a>) {
        match p {
            Place::Local(v) => f.b.get(v.local),
            Place::Field {
                parent,
                unique,
                slot,
                ..
            } => {
                f.b.get(*parent);
                if *unique && !slot.weak {
                    f.b.load(mem(slot.repr), slot.offset);
                } else {
                    self.load_field(f, slot);
                }
            }
            Place::Elem { addr, ty, .. } => {
                f.b.get(*addr);
                f.b.load(self.elem_mem(*ty).0, ARR_ELEMS);
            }
        }
    }

    /// Stores the owned value in local `v` into the place; `release` says
    /// whether the old value is still there (not taken) and must go.
    fn put(&mut self, f: &mut Fx<'a>, p: &Place<'a>, v: u32, release: bool) {
        match p {
            Place::Local(var) => {
                if release && var.repr == Repr::Ptr {
                    f.b.get(var.local);
                    f.b.call(self.rt.release);
                }
                f.b.get(v);
                f.b.set(var.local);
            }
            Place::Field {
                parent,
                unique,
                slot,
                ..
            } => {
                let moved = *unique && !slot.weak && !release;
                f.b.get(*parent);
                f.b.get(v);
                self.store_field(f, slot, !moved);
                self.mark_dirty(f, slot);
            }
            Place::Elem { addr, ty, repr } => {
                if release && *repr == Repr::Ptr {
                    f.b.get(*addr);
                    f.b.load(Mem::I32, ARR_ELEMS);
                    f.b.call(self.rt.release);
                }
                if let Some(t) = repr.val() {
                    let _ = t;
                    f.b.get(*addr);
                    f.b.get(v);
                    f.b.store(self.elem_mem(*ty).1, ARR_ELEMS);
                }
            }
        }
    }

    /// Writing a `@tilstand` field asks for a new picture (D30).
    fn mark_dirty(&mut self, f: &mut Fx<'a>, slot: &Slot<'a>) {
        if slot.state
            && let Some(d) = self.dirty
        {
            f.b.i32(1);
            f.b.global_set(d);
        }
    }

    /// Stores the block in local `v` into the place as it is: no release
    /// of what is there, no conversion. For a block that `unique_at`
    /// already stored there and that `arr_reserve` may since have moved.
    fn put_raw(&mut self, f: &mut Fx<'a>, p: &Place<'a>, v: u32) {
        match p {
            Place::Local(var) => {
                f.b.get(v);
                f.b.set(var.local);
            }
            Place::Field { parent, slot, .. } => {
                f.b.get(*parent);
                f.b.get(v);
                f.b.store(mem(slot.repr), slot.offset);
                self.mark_dirty(f, slot);
            }
            Place::Elem { addr, ty, .. } => {
                f.b.get(*addr);
                f.b.get(v);
                f.b.store(self.elem_mem(*ty).1, ARR_ELEMS);
            }
        }
    }

    fn end_place(&mut self, f: &mut Fx<'a>, p: &Place<'a>) {
        if let Place::Field {
            parent,
            owned: true,
            ..
        } = p
        {
            f.b.get(*parent);
            f.b.call(self.rt.release);
        }
    }

    // ----- instances -----

    fn is_class(&self, ty: TyId) -> bool {
        match self.env.types.get(ty) {
            // Apps, components and services are shared like classes.
            Ty::Named(d, _) => self.env.ty_info(*d).is_some_and(|t| {
                matches!(
                    t.kind,
                    Kind::Class | Kind::App | Kind::Component | Kind::Service
                )
            }),
            _ => false,
        }
    }

    /// The stored fields of a struct or class type, in order.
    fn slots(&mut self, ty: TyId) -> Option<Vec<Slot<'a>>> {
        let (decl, args) = match self.env.types.get(ty).clone() {
            Ty::Named(d, a) => (d, a),
            // A tuple is laid out like a struct with fields 0, 1, ...
            Ty::Tuple(items) => {
                return Some(
                    items
                        .into_iter()
                        .enumerate()
                        .map(|(i, t)| Slot {
                            name: i.to_string(),
                            ty: t,
                            repr: self.repr(t),
                            weak: false,
                            state: false,
                            offset: HEADER + SLOT * i as u32,
                            init: None,
                        })
                        .collect(),
                );
            }
            _ => return None,
        };
        let info = self.env.ty_info(decl)?;
        if !matches!(
            info.kind,
            Kind::Struct | Kind::Class | Kind::App | Kind::Component | Kind::Service
        ) {
            return None;
        }
        let subst: HashMap<DeclId, TyId> = info.generics.iter().copied().zip(args).collect();
        let mut fields: Vec<_> = info
            .fields
            .iter()
            .map(|fi| (fi.name.clone(), fi.ty, fi.weak, fi.state, fi.init))
            .collect();
        // The handles an app or service asked for (`uses`) are stored
        // after its fields.
        fields.extend(
            info.uses
                .iter()
                .map(|(n, t, _)| (n.clone(), *t, false, false, None)),
        );
        let mut slots = Vec::new();
        for (i, (name, t, weak, state, init)) in fields.into_iter().enumerate() {
            let ty = self.concrete(t, &subst);
            slots.push(Slot {
                name,
                ty,
                repr: if weak { Repr::Ptr } else { self.repr(ty) },
                weak,
                state,
                offset: HEADER + SLOT * i as u32,
                init,
            });
        }
        Some(slots)
    }

    fn slot(&mut self, ty: TyId, name: &str) -> Option<Slot<'a>> {
        self.slots(ty)?.into_iter().find(|s| s.name == name)
    }

    /// Replaces the borrowed instance on the stack by the field's value
    /// (owned).
    fn load_field(&mut self, f: &mut Fx<'a>, slot: &Slot<'a>) {
        f.b.load(mem(slot.repr), slot.offset);
        if slot.weak {
            f.b.call(self.rt.weak_get);
        } else if slot.repr == Repr::Ptr {
            let v = f.b.local(ValType::I32);
            f.b.tee(v);
            f.b.get(v);
            f.b.call(self.rt.retain);
        }
    }

    /// Stores the owned value on top into the field of the borrowed
    /// instance below it, releasing the old value if `release_old`.
    fn store_field(&mut self, f: &mut Fx<'a>, slot: &Slot<'a>, release_old: bool) {
        let Some(t) = slot.repr.val() else {
            f.b.drop_value();
            return;
        };
        let v = f.b.local(t);
        let p = f.b.local(ValType::I32);
        f.b.set(v);
        f.b.set(p);
        if slot.weak {
            // A weak field holds the object's cell, not the object.
            f.b.get(v);
            f.b.call(self.rt.weak_of);
            f.b.get(v);
            f.b.call(self.rt.release);
            f.b.set(v);
        }
        if release_old && slot.repr == Repr::Ptr {
            f.b.get(p);
            f.b.load(Mem::I32, slot.offset);
            f.b.call(self.rt.release);
        }
        f.b.get(p);
        f.b.get(v);
        f.b.store(mem(slot.repr), slot.offset);
    }

    /// The drop and copy functions of a struct or class type, made on
    /// first use.
    fn type_fns(&mut self, ty: TyId) -> TypeFns {
        if let Some(t) = self.type_fns.get(&ty) {
            return *t;
        }
        let slots = self.slots(ty).unwrap_or_default();
        let ptrs: Vec<u32> = slots
            .iter()
            .filter(|s| s.repr == Repr::Ptr)
            .map(|s| s.offset)
            .collect();
        let size = SLOT as i32 * slots.len() as i32;
        let drop = if ptrs.is_empty() {
            -1
        } else {
            let mut b = FuncBuilder::new(&[ValType::I32], &[]);
            for &o in &ptrs {
                b.get(0);
                b.load(Mem::I32, o);
                b.call(self.rt.release);
            }
            let id = self.m.add_func(b.finish("drop", None));
            self.m.table_index(id) as i32
        };
        // unique(p): p if it has one owner; else a copy that owns its own
        // references, and p loses ours.
        let mut b = FuncBuilder::new(&[ValType::I32], &[ValType::I32]);
        let (rc, q) = (b.local(ValType::I32), b.local(ValType::I32));
        b.get(0);
        b.load(Mem::I32, RC);
        b.tee(rc);
        b.i32(1);
        b.op(Op::I32LeU);
        b.if_(|b| {
            b.get(0);
            b.emit(Instr::Return);
        });
        b.i32(size);
        b.i32(drop);
        b.call(self.rt.alloc);
        b.tee(q);
        b.i32(HEADER as i32);
        b.op(Op::I32Add);
        b.get(0);
        b.i32(HEADER as i32);
        b.op(Op::I32Add);
        b.i32(size);
        b.emit(Instr::MemoryCopy);
        for &o in &ptrs {
            b.get(q);
            b.load(Mem::I32, o);
            b.call(self.rt.retain);
        }
        b.get(0);
        b.get(rc);
        b.i32(1);
        b.op(Op::I32Sub);
        b.store(Mem::I32, RC);
        b.get(q);
        let unique = self.m.add_func(b.finish("unique", None));
        let fns = TypeFns { drop, unique };
        self.type_fns.insert(ty, fns);
        fns
    }

    /// `Type(field: value, ...)`: a new instance; fields without an
    /// argument get their default, computed here (D20).
    fn construct(&mut self, f: &mut Fx<'a>, ty: TyId, args: &'a [Arg], span: Span) -> TyId {
        let Some(slots) = self.slots(ty) else {
            self.not_yet(f, span);
            self.zero(f, ty);
            return ty;
        };
        let (file, subst) = match self.env.types.get(ty).clone() {
            Ty::Named(d, a) => {
                let info = self.env.ty_info(d).expect("type");
                (info.file, info.generics.iter().copied().zip(a).collect())
            }
            _ => (f.file, HashMap::new()),
        };
        let names: Vec<&str> = slots.iter().map(|s| s.name.as_str()).collect();
        let given = match_args(&names, args);
        let mut values = Vec::new();
        // A field value that throws: the ones before it are released.
        let track = args.iter().any(|a| self.may_throw(f, &a.value));
        let mark = f.temps.len();
        let trailing = f.trailing.take();
        let trailing_slot = trailing.and_then(|_| {
            given
                .iter()
                .zip(&slots)
                .rposition(|(g, s)| g.is_none() && matches!(self.env.types.get(s.ty), Ty::Fn(_)))
        });
        for (j, (slot, arg)) in slots.iter().zip(given).enumerate() {
            if let Some(c) = trailing.filter(|_| trailing_slot == Some(j)) {
                self.closure(f, c, slot.ty);
                let local = self.stash(f, slot.repr, track);
                values.push(local);
                continue;
            }
            let t = match (arg, slot.init) {
                (Some(a), _) => self.expr(f, &a.value),
                (None, Some(init)) => self.foreign(f, file, subst.clone(), init),
                (None, None) => {
                    self.zero(f, slot.ty);
                    slot.ty
                }
            };
            self.coerce(f, t, slot.ty, span);
            let local = self.stash(f, slot.repr, track);
            values.push(local);
        }
        self.alloc_instance(f, ty, &slots, values);
        f.temps.truncate(mark);
        ty
    }

    /// A new block for an instance of `ty` with the owned field values in
    /// the locals `values`; leaves it on the stack.
    fn alloc_instance(
        &mut self,
        f: &mut Fx<'a>,
        ty: TyId,
        slots: &[Slot<'a>],
        values: Vec<Option<u32>>,
    ) {
        let fns = self.type_fns(ty);
        let p = f.b.local(ValType::I32);
        f.b.i32(SLOT as i32 * slots.len() as i32);
        f.b.i32(fns.drop);
        f.b.call(self.rt.alloc);
        f.b.set(p);
        for (slot, v) in slots.iter().zip(values) {
            if let Some(v) = v {
                f.b.get(p);
                f.b.get(v);
                self.store_field(f, slot, false);
            }
        }
        f.b.get(p);
    }

    /// An enum value: `.punkt`, `.sirkel(radius: 1.0)`, or `.none`.
    fn case_value(
        &mut self,
        f: &mut Fx<'a>,
        ty: TyId,
        name: &str,
        args: &'a [Arg],
        span: Span,
    ) -> TyId {
        if let Some(inner) = self.optional_inner(ty) {
            match (name, args.first()) {
                ("none", _) => {
                    f.b.i32(0);
                    return ty;
                }
                // `.some(x)`: the value, wrapped.
                ("some", Some(a)) => {
                    let t = self.expr(f, &a.value);
                    self.coerce(f, t, inner, a.value.span);
                    self.coerce(f, inner, ty, span);
                    return ty;
                }
                _ => {}
            }
        }
        let cases = self.enum_cases(ty);
        let Some((index, fields)) = cases.and_then(|cs| {
            cs.into_iter()
                .enumerate()
                .find(|(_, c)| c.0 == name)
                .map(|(i, c)| (i, c.1))
        }) else {
            self.not_yet(f, span);
            self.zero(f, ty);
            return ty;
        };
        if self.repr(ty) == Repr::I32 {
            f.b.i32(index as i32);
            return ty;
        }
        let names: Vec<&str> = fields
            .iter()
            .map(|(l, _)| l.as_deref().unwrap_or(""))
            .collect();
        let given = match_args(&names, args);
        let mut values = Vec::new();
        let track = args.iter().any(|a| self.may_throw(f, &a.value));
        let mark = f.temps.len();
        for ((_, ft), arg) in fields.iter().zip(given) {
            match arg {
                Some(a) => {
                    let t = self.expr(f, &a.value);
                    self.coerce(f, t, *ft, a.value.span);
                }
                None => self.zero(f, *ft),
            }
            let l = self.stash(f, self.repr(*ft), track);
            values.push(l);
        }
        f.temps.truncate(mark);
        let drop = self.enum_drop(ty);
        let width = self
            .enum_cases(ty)
            .map_or(0, |cs| cs.iter().map(|c| c.1.len()).max().unwrap_or(0));
        let p = f.b.local(ValType::I32);
        f.b.i32(SLOT as i32 * (width as i32 + 1));
        f.b.i32(drop);
        f.b.call(self.rt.alloc);
        f.b.tee(p);
        f.b.i32(index as i32);
        f.b.store(Mem::I32, HEADER);
        for (j, ((_, ft), v)) in fields.iter().zip(values).enumerate() {
            if let Some(v) = v {
                f.b.get(p);
                f.b.get(v);
                f.b.store(mem(self.repr(*ft)), case_offset(j));
            }
        }
        f.b.get(p);
        ty
    }

    /// The drop function of an enum with data: releases the pointer
    /// fields of whichever case the value is.
    fn enum_drop(&mut self, ty: TyId) -> i32 {
        if let Some(t) = self.type_fns.get(&ty) {
            return t.drop;
        }
        let cases = self.enum_cases(ty).unwrap_or_default();
        let mut b = FuncBuilder::new(&[ValType::I32], &[]);
        let mut any = false;
        for (i, (_, fields)) in cases.iter().enumerate() {
            let ptrs: Vec<usize> = (0..fields.len())
                .filter(|j| self.repr(fields[*j].1) == Repr::Ptr)
                .collect();
            if ptrs.is_empty() {
                continue;
            }
            any = true;
            b.get(0);
            b.load(Mem::I32, HEADER);
            b.i32(i as i32);
            b.op(Op::I32Eq);
            let release = self.rt.release;
            b.if_(|b| {
                for j in ptrs {
                    b.get(0);
                    b.load(Mem::I32, case_offset(j));
                    b.call(release);
                }
            });
        }
        let drop = if any {
            let id = self.m.add_func(b.finish("drop_enum", None));
            self.m.table_index(id) as i32
        } else {
            -1
        };
        // Enum values are never changed in place, so they need no copy.
        let unique = FuncId(u32::MAX);
        self.type_fns.insert(ty, TypeFns { drop, unique });
        drop
    }

    /// A constant declared in a type: `Rektangel.KANTER`.
    fn member_const(&self, owner: DeclId, name: &str) -> Option<(FileId, &'a Expr)> {
        let id = *self.env.ty_info(owner)?.members.get(name)?;
        match self.env.decl(id) {
            Decl::Const(c) => Some((c.file, c.value)),
            _ => None,
        }
    }

    // ----- collections -----

    /// The element type of an array; a dictionary is an array of
    /// `(key, value)` pairs in insertion order.
    fn arr_elem(&mut self, ty: TyId) -> Option<TyId> {
        match self.env.types.get(ty).clone() {
            Ty::Array(e) => Some(e),
            Ty::Dict(k, v) => Some(self.env.types.tuple(vec![k, v])),
            _ => None,
        }
    }

    /// The drop index for arrays of `elem`.
    fn arr_drop(&mut self, elem: TyId) -> i32 {
        if self.repr(elem) == Repr::Ptr {
            self.m.table_index(self.rt.arr_ptr_drop) as i32
        } else if Self::compact(elem) {
            -2
        } else {
            -1
        }
    }

    /// A function context for a helper the compiler writes itself.
    fn scratch(params: &[ValType], results: &[ValType]) -> Fx<'a> {
        Fx {
            b: FuncBuilder::new(params, results),
            subst: HashMap::new(),
            scopes: vec![Scope::default()],
            loops: Vec::new(),
            ret: Types::VOID,
            file: USER,
            self_var: None,
            cells: HashSet::new(),
            borrowed: HashSet::new(),
            captured: HashSet::new(),
            trailing: None,
            handlers: Vec::new(),
            receiver: None,
            temps: Vec::new(),
            try_depth: 0,
            view: None,
            async_ctx: None,
            mut_self: false,
            owner: None,
        }
    }

    /// A counting loop `for i in 0..<n`: `n` is an i32 local; `body` sees
    /// the counter local.
    fn count_loop(
        &mut self,
        f: &mut Fx<'a>,
        n: u32,
        body: &mut dyn FnMut(&mut Self, &mut Fx<'a>, u32),
    ) {
        let i = f.b.local(ValType::I32);
        f.b.i32(0);
        f.b.set(i);
        let exit = f.b.open();
        let again = f.b.open();
        f.b.get(i);
        f.b.get(n);
        f.b.op(Op::I32GeU);
        f.b.br_if(exit);
        body(self, f, i);
        f.b.get(i);
        f.b.i32(1);
        f.b.op(Op::I32Add);
        f.b.set(i);
        f.b.br(again);
        f.close_loop();
        f.close_block(BlockType::Empty);
    }

    /// Pushes the address of element `i` (an i32 local) of the array in
    /// local `a`, minus `ARR_ELEMS`.
    fn elem_at(f: &mut Fx<'a>, a: u32, i: u32, compact: bool) {
        f.b.get(a);
        f.b.get(i);
        if !compact {
            f.b.i32(8);
            f.b.op(Op::I32Mul);
        }
        f.b.op(Op::I32Add);
    }

    /// Arrays of `Bool` keep one byte per element, every other array eight
    /// (D151). The drop word of the block says which kind it is (`-2`).
    fn compact(elem: TyId) -> bool {
        elem == Types::prim(Prim::Bool)
    }

    /// Bytes between two elements of an array of `elem`.
    fn stride(elem: TyId) -> u32 {
        if Self::compact(elem) { 1 } else { 8 }
    }

    /// The load and the store of an element of an array of `elem`.
    fn elem_mem(&self, elem: TyId) -> (Mem, Mem) {
        if Self::compact(elem) {
            (Mem::I32U8, Mem::I32Store8)
        } else {
            let m = mem(self.repr(elem));
            (m, m)
        }
    }

    fn push_str(&mut self, f: &mut Fx<'a>, s: &str) {
        let a = self.string_literal(s);
        f.b.i32(a as i32);
    }

    /// `acc = acc + s` for a literal `s`.
    fn append_str(&mut self, f: &mut Fx<'a>, acc: u32, s: &str) {
        self.push_str(f, s);
        self.concat_into(f, acc);
    }

    /// `acc = acc + text(v)` for the borrowed value in local `v`.
    fn append_text(&mut self, f: &mut Fx<'a>, acc: u32, v: u32, ty: TyId, quoted: bool) {
        let text = self.text_fn(ty, quoted);
        if self.repr(ty) != Repr::Void {
            f.b.get(v);
        }
        f.b.call(text);
        self.concat_into(f, acc);
    }

    /// `text(value) -> String` for a borrowed value of `ty` (D26).
    fn text_fn(&mut self, ty: TyId, quoted: bool) -> FuncId {
        let quoted = quoted && self.prim(ty) == Some(Prim::String);
        if let Some(&id) = self.text_fns.get(&(ty, quoted)) {
            return id;
        }
        let params: Vec<ValType> = self.repr(ty).val().into_iter().collect();
        let id = self.m.add_func(Func {
            name: "text".into(),
            params: params.clone(),
            results: vec![ValType::I32],
            locals: vec![],
            body: vec![],
            export: None,
        });
        self.text_fns.insert((ty, quoted), id);
        if self.is_protocol(ty) {
            // Depends on the types boxed; built with the dispatchers.
            self.proto_texts.push((ty, quoted, id));
            return id;
        }
        let mut f = Self::scratch(&params, &[ValType::I32]);
        let acc = f.b.local(ValType::I32);
        let v = 0;
        let name_of = |this: &Self, d: DeclId| this.env.name_of(d);
        match self.env.types.get(ty).clone() {
            Ty::Prim(Prim::String) if quoted => {
                self.push_str(&mut f, "\"");
                f.b.set(acc);
                self.owned_copy(&mut f, v, ty);
                self.concat_into(&mut f, acc);
                self.append_str(&mut f, acc, "\"");
            }
            Ty::Prim(_) => {
                self.owned_copy(&mut f, v, ty);
                self.text_of(&mut f, ty, Span { start: 0, end: 0 });
                f.b.set(acc);
            }
            Ty::Optional(inner) => {
                self.push_str(&mut f, "nil");
                f.b.set(acc);
                f.b.get(v);
                f.b.open();
                let x = self.unwrap_into(&mut f, v, inner);
                self.push_str(&mut f, "");
                f.b.set(acc);
                self.append_text(&mut f, acc, x, inner, quoted);
                let then = f.b.close();
                f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
            }
            Ty::Array(_) | Ty::Dict(..) => {
                let dict = matches!(self.env.types.get(ty), Ty::Dict(..));
                let elem = self.arr_elem(ty).unwrap_or(Types::ERROR);
                let n = f.b.local(ValType::I32);
                f.b.get(v);
                f.b.load(Mem::I32, ARR_LEN);
                f.b.set(n);
                self.push_str(&mut f, "[");
                f.b.set(acc);
                let slots = self.slots(elem).unwrap_or_default();
                self.count_loop(&mut f, n, &mut |this, f, i| {
                    f.b.get(i);
                    f.b.open();
                    this.append_str(f, acc, ", ");
                    let then = f.b.close();
                    f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
                    let x = f.b.local(this.repr(elem).val().unwrap_or(ValType::I32));
                    Self::elem_at(f, v, i, Self::compact(elem));
                    f.b.load(this.elem_mem(elem).0, ARR_ELEMS);
                    f.b.set(x);
                    if dict {
                        for (k, slot) in slots.iter().enumerate() {
                            if k == 1 {
                                this.append_str(f, acc, ": ");
                            }
                            let y = this.field_into(f, x, slot.repr, slot.offset);
                            this.append_text(f, acc, y, slot.ty, true);
                        }
                    } else {
                        this.append_text(f, acc, x, elem, true);
                    }
                });
                if dict {
                    // `[:]` for an empty dictionary.
                    f.b.get(n);
                    f.b.op(Op::I32Eqz);
                    f.b.open();
                    self.append_str(&mut f, acc, ":");
                    let then = f.b.close();
                    f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
                }
                self.append_str(&mut f, acc, "]");
            }
            Ty::Tuple(_) => {
                self.push_str(&mut f, "(");
                f.b.set(acc);
                self.append_fields(&mut f, acc, v, ty, false);
                self.append_str(&mut f, acc, ")");
            }
            Ty::Named(d, _) => {
                let info = self.env.ty_info(d).map(|t| t.kind);
                let name = name_of(self, d);
                match info {
                    Some(Kind::Struct) => {
                        self.push_str(&mut f, &format!("{name}("));
                        f.b.set(acc);
                        self.append_fields(&mut f, acc, v, ty, true);
                        self.append_str(&mut f, acc, ")");
                    }
                    Some(Kind::Enum) => {
                        let cases = self.enum_cases(ty).unwrap_or_default();
                        self.push_str(&mut f, "");
                        f.b.set(acc);
                        let simple = self.repr(ty) == Repr::I32;
                        for (i, (cname, fields)) in cases.iter().enumerate() {
                            f.b.get(v);
                            if !simple {
                                f.b.load(Mem::I32, HEADER);
                            }
                            f.b.i32(i as i32);
                            f.b.op(Op::I32Eq);
                            f.b.open();
                            self.append_str(&mut f, acc, cname);
                            if !fields.is_empty() {
                                self.append_str(&mut f, acc, "(");
                                for (j, (label, ft)) in fields.iter().enumerate() {
                                    if j > 0 {
                                        self.append_str(&mut f, acc, ", ");
                                    }
                                    if let Some(l) = label {
                                        self.append_str(&mut f, acc, &format!("{l}: "));
                                    }
                                    let x =
                                        self.field_into(&mut f, v, self.repr(*ft), case_offset(j));
                                    self.append_text(&mut f, acc, x, *ft, true);
                                }
                                self.append_str(&mut f, acc, ")");
                            }
                            let then = f.b.close();
                            f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
                        }
                    }
                    // A class (or anything else shared) shows its type: its
                    // fields may lead back to itself.
                    _ => {
                        self.push_str(&mut f, &name);
                        f.b.set(acc);
                    }
                }
            }
            _ => {
                self.push_str(&mut f, "?");
                f.b.set(acc);
            }
        }
        f.b.get(acc);
        *self.m.func_mut(id) = f.b.finish("text", None);
        id
    }

    /// `a, b` or `x: a, y: b` for the fields of the instance in `v`.
    fn append_fields(&mut self, f: &mut Fx<'a>, acc: u32, v: u32, ty: TyId, labels: bool) {
        let slots = self.slots(ty).unwrap_or_default();
        for (i, slot) in slots.iter().enumerate() {
            if i > 0 {
                self.append_str(f, acc, ", ");
            }
            if labels {
                self.append_str(f, acc, &format!("{}: ", slot.name));
            }
            let x = if slot.weak {
                // A weak field reads like an optional.
                let x = f.b.local(ValType::I32);
                f.b.get(v);
                self.load_field(f, slot);
                f.b.set(x);
                x
            } else {
                self.field_into(f, v, slot.repr, slot.offset)
            };
            self.append_text(f, acc, x, slot.ty, true);
            if slot.weak {
                f.b.get(x);
                f.b.call(self.rt.release);
            }
        }
    }

    /// `cmp(a, b) -> -1 | 0 | 1` for borrowed values of `ty`: numbers by
    /// value, text by code point, tuples and structs field by field, nil
    /// first.
    fn cmp_fn(&mut self, ty: TyId) -> FuncId {
        if let Some(&id) = self.cmp_fns.get(&ty) {
            return id;
        }
        let vt = self.repr(ty).val().unwrap_or(ValType::I32);
        let id = self.m.add_func(Func {
            name: "cmp".into(),
            params: vec![vt, vt],
            results: vec![ValType::I32],
            locals: vec![],
            body: vec![],
            export: None,
        });
        self.cmp_fns.insert(ty, id);
        let mut f = Self::scratch(&[vt, vt], &[ValType::I32]);
        // (a > b) - (a < b) for scalars.
        let scalar = |f: &mut Fx<'a>, gt: Op, lt: Op| {
            f.b.get(0);
            f.b.get(1);
            f.b.op(gt);
            f.b.get(0);
            f.b.get(1);
            f.b.op(lt);
            f.b.op(Op::I32Sub);
        };
        match (self.env.types.get(ty).clone(), self.repr(ty)) {
            (Ty::Prim(Prim::UInt64), _) => scalar(&mut f, Op::I64GtU, Op::I64LtU),
            (_, Repr::I64) => scalar(&mut f, Op::I64GtS, Op::I64LtS),
            (_, Repr::F64) => scalar(&mut f, Op::F64Gt, Op::F64Lt),
            (_, Repr::I32) => scalar(&mut f, Op::I32GtU, Op::I32LtU),
            (Ty::Prim(Prim::String), _) => {
                f.b.get(0);
                f.b.get(1);
                f.b.call(self.rt.str_cmp);
            }
            (Ty::Optional(inner), _) => {
                // nil < anything; two values compare as the values.
                let (x, y) = (f.b.local(vt), f.b.local(vt));
                f.b.get(0);
                f.b.op(Op::I32Eqz);
                f.b.get(1);
                f.b.op(Op::I32Eqz);
                f.b.op(Op::I32Or);
                f.b.open();
                f.b.get(0);
                f.b.op(Op::I32Eqz);
                f.b.op(Op::I32Eqz);
                f.b.get(1);
                f.b.op(Op::I32Eqz);
                f.b.op(Op::I32Eqz);
                f.b.op(Op::I32Sub);
                let then = f.b.close();
                f.b.open();
                let a = self.unwrap_into(&mut f, 0, inner);
                let b = self.unwrap_into(&mut f, 1, inner);
                let _ = (x, y);
                let c = self.cmp_fn(inner);
                f.b.get(a);
                f.b.get(b);
                f.b.call(c);
                let els = f.b.close();
                f.b.emit(Instr::If(BlockType::Value(ValType::I32), then, els));
            }
            (Ty::Named(d, _), _) if self.kind_of(d) == Some(Kind::Enum) => {
                // The case first (declaration order), then its payload.
                let cases = self.enum_cases(ty).unwrap_or_default();
                let r = f.b.local(ValType::I32);
                let (t0, t1) = (f.b.local(ValType::I32), f.b.local(ValType::I32));
                f.b.get(0);
                f.b.load(Mem::I32, HEADER);
                f.b.set(t0);
                f.b.get(1);
                f.b.load(Mem::I32, HEADER);
                f.b.set(t1);
                let done = f.b.open();
                f.b.get(t0);
                f.b.get(t1);
                f.b.op(Op::I32GtU);
                f.b.get(t0);
                f.b.get(t1);
                f.b.op(Op::I32LtU);
                f.b.op(Op::I32Sub);
                f.b.tee(r);
                f.b.br_if(done);
                for (i, (_, fields)) in cases.iter().enumerate() {
                    for (j, (_, ft)) in fields.iter().enumerate() {
                        let rp = self.repr(*ft);
                        let a = self.field_into(&mut f, 0, rp, case_offset(j));
                        let b = self.field_into(&mut f, 1, rp, case_offset(j));
                        let c = self.cmp_fn(*ft);
                        f.b.get(t0);
                        f.b.i32(i as i32);
                        f.b.op(Op::I32Eq);
                        f.b.open();
                        f.b.get(a);
                        f.b.get(b);
                        f.b.call(c);
                        f.b.set(r);
                        let then = f.b.close();
                        f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
                        f.b.get(r);
                        f.b.br_if(done);
                    }
                }
                f.close_block(BlockType::Empty);
                f.b.get(r);
            }
            _ => {
                // Field by field; the first difference decides.
                let slots = self.slots(ty).unwrap_or_default();
                let r = f.b.local(ValType::I32);
                let done = f.b.open();
                for slot in &slots {
                    let a = self.field_into(&mut f, 0, slot.repr, slot.offset);
                    let b = self.field_into(&mut f, 1, slot.repr, slot.offset);
                    let c = self.cmp_fn(slot.ty);
                    f.b.get(a);
                    f.b.get(b);
                    f.b.call(c);
                    f.b.tee(r);
                    f.b.br_if(done);
                }
                f.close_block(BlockType::Empty);
                f.b.get(r);
            }
        }
        *self.m.func_mut(id) = f.b.finish("cmp", None);
        id
    }

    /// An array literal; for a dictionary literal each item is a key
    /// and a value, stored as a pair.
    fn array_of(&mut self, f: &mut Fx<'a>, elem: TyId, items: &[(Option<&'a Expr>, &'a Expr)]) {
        let drop = self.arr_drop(elem);
        let a = f.b.local(ValType::I32);
        f.b.i32(items.len() as i32);
        f.b.i32(drop);
        f.b.call(self.rt.arr_alloc);
        f.b.set(a);
        let repr = self.repr(elem);
        let slots = self.slots(elem).unwrap_or_default();
        // An element may throw: the array so far is released on that path,
        // so its length must always cover what is stored.
        let throws = items
            .iter()
            .any(|(k, v)| self.may_throw(f, v) || k.is_some_and(|k| self.may_throw(f, k)));
        let mark = f.temps.len();
        if throws {
            f.temps.push(a);
        }
        for (i, (key, value)) in items.iter().enumerate() {
            f.b.get(a);
            match key {
                Some(k) => {
                    let mut locals = Vec::new();
                    let inner_mark = f.temps.len();
                    for (x, slot) in [k, value].into_iter().zip(&slots) {
                        let t = self.expr(f, x);
                        self.coerce(f, t, slot.ty, x.span);
                        let l = self.stash(f, slot.repr, throws);
                        locals.push(l);
                    }
                    self.alloc_instance(f, elem, &slots, locals);
                    f.temps.truncate(inner_mark);
                }
                None => {
                    let t = self.expr(f, value);
                    self.coerce(f, t, elem, value.span);
                }
            }
            if repr == Repr::Void {
                f.b.drop_value();
            } else {
                f.b.store(
                    self.elem_mem(elem).1,
                    ARR_ELEMS + Self::stride(elem) * i as u32,
                );
            }
            if throws {
                f.b.get(a);
                f.b.i32(i as i32 + 1);
                f.b.store(Mem::I32, ARR_LEN);
            }
        }
        f.temps.truncate(mark);
        f.b.get(a);
        f.b.i32(items.len() as i32);
        f.b.store(Mem::I32, ARR_LEN);
        f.b.get(a);
    }

    /// `a[i]` on an array (traps outside it) or `d[k]` on a dictionary
    /// (nil if the key is missing).
    ///
    /// With `default`, the fused `d[k] ?? default` (D148): `ty` is the value
    /// type, the value comes out without an optional box, and the default is
    /// evaluated only when the key is missing.
    fn index(
        &mut self,
        f: &mut Fx<'a>,
        base: &'a Expr,
        index: &'a Expr,
        ty: TyId,
        default: Option<&'a Expr>,
    ) -> TyId {
        let bt = self.type_at(f, base.span);
        match self.env.types.get(bt).clone() {
            Ty::Array(elem) => {
                self.expr(f, base);
                let a = f.b.local(ValType::I32);
                f.b.set(a);
                // The index may throw: the array is released on that path.
                let mark = f.temps.len();
                if self.may_throw(f, index) {
                    f.temps.push(a);
                }
                self.expr(f, index);
                f.temps.truncate(mark);
                let addr = self.elem_addr(f, a, elem);
                let x = f.b.local(self.repr(elem).val().unwrap_or(ValType::I32));
                f.b.get(addr);
                f.b.load(self.elem_mem(elem).0, ARR_ELEMS);
                f.b.set(x);
                self.owned_copy(f, x, elem);
                f.b.get(a);
                f.b.call(self.rt.release);
                elem
            }
            Ty::Dict(key, value) => {
                self.expr(f, base);
                let d = f.b.local(ValType::I32);
                f.b.set(d);
                let mark = f.temps.len();
                if self.may_throw(f, index) {
                    f.temps.push(d);
                }
                let t = self.expr(f, index);
                f.temps.truncate(mark);
                self.coerce(f, t, key, index.span);
                let k = f.b.local(self.repr(key).val().unwrap_or(ValType::I32));
                f.b.set(k);
                let found = self.dict_find(f, d, k, key);
                let pair = self.arr_elem(bt).unwrap_or(Types::ERROR);
                let slots = self.slots(pair).unwrap_or_default();
                f.b.get(found);
                f.b.i32(0);
                f.b.op(Op::I32GeS);
                f.b.open();
                let p = f.b.local(ValType::I32);
                Self::elem_at(f, d, found, false);
                f.b.load(Mem::I32, ARR_ELEMS);
                f.b.set(p);
                if let Some(vs) = slots.get(1) {
                    let x = self.field_into(f, p, vs.repr, vs.offset);
                    self.owned_copy(f, x, value);
                }
                self.coerce(f, value, ty, index.span);
                let then = f.b.close();
                f.b.open();
                if let Some(default) = default {
                    let td = self.expr(f, default);
                    self.coerce(f, td, ty, default.span);
                } else {
                    self.zero(f, ty);
                }
                let els = f.b.close();
                f.b.emit(Instr::If(self.repr(ty).block(), then, els));
                for (l, t) in [(k, key), (d, bt)] {
                    if self.repr(t) == Repr::Ptr {
                        f.b.get(l);
                        f.b.call(self.rt.release);
                    }
                }
                ty
            }
            _ => {
                self.not_yet(f, index.span);
                self.zero(f, ty);
                ty
            }
        }
    }

    /// Whether keys of type `key` have a hash index: `Some(true)` for a
    /// `String`, `Some(false)` for an integer, `None` for the rest.
    fn hashed_key(&mut self, key: TyId) -> Option<bool> {
        match (self.env.types.get(key).clone(), self.repr(key)) {
            (Ty::Prim(Prim::String), _) => Some(true),
            (Ty::Prim(_), Repr::I64) => Some(false),
            _ => None,
        }
    }

    /// Whether a key of type `key` (not an integer or a string) is hashed
    /// with a per-type function: it is a 32-bit value (D160).
    fn general_key(&mut self, key: TyId) -> bool {
        self.hashed_key(key).is_none() && matches!(self.repr(key), Repr::I32 | Repr::Ptr)
    }

    /// The `kind` the runtime's index functions take for keys of type
    /// `key`: 1 for a string, 0 for an integer, `2 + t` where `t` is the
    /// table entry of the hash function otherwise (D160). `None` for a key
    /// without an index.
    fn index_kind(&mut self, key: TyId) -> Option<i32> {
        if let Some(string) = self.hashed_key(key) {
            return Some(i32::from(string));
        }
        if self.general_key(key) {
            let hash = self.hash_fn(key);
            return Some(2 + self.m.table_index(hash) as i32);
        }
        None
    }

    /// `hash(a) -> i32` for a borrowed value of `ty`: the same value hashes
    /// the same whenever `eq_fn` says two are equal (D160).
    fn hash_fn(&mut self, ty: TyId) -> FuncId {
        if let Some(&id) = self.hash_fns.get(&ty) {
            return id;
        }
        let vt = self.repr(ty).val().unwrap_or(ValType::I32);
        let id = self.m.add_func(Func {
            name: "hash".into(),
            params: vec![vt],
            results: vec![ValType::I32],
            locals: vec![],
            body: vec![],
            export: None,
        });
        self.hash_fns.insert(ty, id);
        let mut f = Self::scratch(&[vt], &[ValType::I32]);
        match (self.env.types.get(ty).clone(), self.repr(ty)) {
            (_, Repr::I64) => {
                f.b.get(0);
                f.b.call(self.rt.hash_int);
            }
            (_, Repr::I32) => {
                f.b.get(0);
                f.b.op(Op::I64ExtendI32U);
                f.b.call(self.rt.hash_int);
            }
            (_, Repr::F64) => {
                // 0.0 and -0.0 are equal: they hash alike.
                f.b.get(0);
                f.b.f64(0.0);
                f.b.op(Op::F64Eq);
                f.b.open();
                f.b.i64(0);
                let then = f.b.close();
                f.b.open();
                f.b.get(0);
                f.b.op(Op::I64ReinterpretF64);
                let els = f.b.close();
                f.b.emit(Instr::If(BlockType::Value(ValType::I64), then, els));
                f.b.call(self.rt.hash_int);
            }
            (Ty::Prim(Prim::String), _) => {
                f.b.get(0);
                f.b.call(self.rt.hash_str);
            }
            (Ty::Optional(inner), _) => {
                // nil is 0; a value hashes as the value.
                f.b.get(0);
                f.b.op(Op::I32Eqz);
                f.b.open();
                f.b.i32(0);
                let then = f.b.close();
                f.b.open();
                let a = self.unwrap_into(&mut f, 0, inner);
                let h = self.hash_fn(inner);
                f.b.get(a);
                f.b.call(h);
                let els = f.b.close();
                f.b.emit(Instr::If(BlockType::Value(ValType::I32), then, els));
            }
            (Ty::Named(d, _), _) if self.kind_of(d) == Some(Kind::Enum) => {
                // The case, then the payload of that case.
                let cases = self.enum_cases(ty).unwrap_or_default();
                let (tag, h) = (f.b.local(ValType::I32), f.b.local(ValType::I32));
                f.b.get(0);
                f.b.load(Mem::I32, HEADER);
                f.b.tee(tag);
                f.b.set(h);
                for (i, (_, fields)) in cases.iter().enumerate() {
                    for (j, (_, ft)) in fields.iter().enumerate() {
                        let rp = self.repr(*ft);
                        let a = self.field_into(&mut f, 0, rp, case_offset(j));
                        let hf = self.hash_fn(*ft);
                        f.b.get(tag);
                        f.b.i32(i as i32);
                        f.b.op(Op::I32Eq);
                        f.b.open();
                        f.b.get(h);
                        f.b.i32(0x0100_0193);
                        f.b.op(Op::I32Mul);
                        f.b.get(a);
                        f.b.call(hf);
                        f.b.op(Op::I32Xor);
                        f.b.set(h);
                        let then = f.b.close();
                        f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
                    }
                }
                f.b.get(h);
            }
            _ => {
                // Field by field.
                let slots = self.slots(ty).unwrap_or_default();
                let h = f.b.local(ValType::I32);
                f.b.i32(0x811C_9DC5_u32 as i32);
                f.b.set(h);
                for slot in &slots {
                    let a = self.field_into(&mut f, 0, slot.repr, slot.offset);
                    let hf = self.hash_fn(slot.ty);
                    f.b.get(h);
                    f.b.i32(0x0100_0193);
                    f.b.op(Op::I32Mul);
                    f.b.get(a);
                    f.b.call(hf);
                    f.b.op(Op::I32Xor);
                    f.b.set(h);
                }
                f.b.get(h);
            }
        }
        *self.m.func_mut(id) = f.b.finish("hash", None);
        id
    }

    /// The position (i32 local) of key `k` (borrowed, local) in the
    /// dictionary in local `d`, or -1.
    fn dict_find(&mut self, f: &mut Fx<'a>, d: u32, k: u32, key: TyId) -> u32 {
        // An `Int` or `String` key goes through the dictionary's hash index
        // (D145); other keys are searched one by one.
        if let Some(string) = self.hashed_key(key) {
            let found = f.b.local(ValType::I32);
            f.b.get(d);
            f.b.get(k);
            f.b.call(if string {
                self.rt.dict_find_str
            } else {
                self.rt.dict_find_int
            });
            f.b.set(found);
            return found;
        }
        // Any other key that is one 32-bit value (a `Bool`, a `Char`, a
        // struct, an enum, an optional) hashes with a function made for its
        // type (D160).
        if self.general_key(key) {
            let hash = self.hash_fn(key);
            let eq = self.eq_fn(key);
            let found = f.b.local(ValType::I32);
            f.b.get(d);
            f.b.get(k);
            f.b.i32(self.m.table_index(hash) as i32);
            f.b.i32(self.m.table_index(eq) as i32);
            f.b.call(self.rt.dict_find_gen);
            f.b.set(found);
            return found;
        }
        let cmp = self.cmp_fn(key);
        let krepr = self.repr(key);
        let found = f.b.local(ValType::I32);
        f.b.i32(-1);
        f.b.set(found);
        let n = f.b.local(ValType::I32);
        f.b.get(d);
        f.b.load(Mem::I32, ARR_LEN);
        f.b.set(n);
        let done = f.b.open();
        self.count_loop(f, n, &mut |_, f, i| {
            Self::elem_at(f, d, i, false);
            f.b.load(Mem::I32, ARR_ELEMS);
            f.b.load(mem(krepr), HEADER);
            f.b.get(k);
            f.b.call(cmp);
            f.b.op(Op::I32Eqz);
            f.b.open();
            f.b.get(i);
            f.b.set(found);
            f.b.br(done);
            let then = f.b.close();
            f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
        });
        f.close_block(BlockType::Empty);
        found
    }

    /// `d[k] = v` (or `= nil`, which removes the key).
    fn dict_set(
        &mut self,
        f: &mut Fx<'a>,
        target: &'a Expr,
        base: &'a Expr,
        index: &'a Expr,
        value: &'a Expr,
    ) {
        let bt = self.type_at(f, base.span);
        let Ty::Dict(key, vty) = self.env.types.get(bt).clone() else {
            self.not_yet(f, target.span);
            return;
        };
        let pair = self.arr_elem(bt).unwrap_or(Types::ERROR);
        let slots = self.slots(pair).unwrap_or_default();
        // The new value first, as for every assignment. A value that cannot be
        // nil is stored as it is, with no optional box around it (D148).
        let direct = !matches!(value.kind, ExprKind::Nil)
            && self.type_at(f, value.span) == vty
            && self.repr(vty) != Repr::Void
            && slots.len() > 1;
        let opt = self.env.types.optional(vty);
        let o = f.b.local(ValType::I32);
        let x = f.b.local(self.repr(vty).val().unwrap_or(ValType::I32));
        if direct {
            let t = self.expr(f, value);
            self.coerce(f, t, vty, value.span);
            f.b.set(x);
        } else {
            let t = self.expr(f, value);
            self.coerce(f, t, opt, value.span);
            f.b.set(o);
        }
        // While the key may throw, the error path releases the new value
        // and the instance the place holds.
        let mark = f.temps.len();
        let key_throws = self.may_throw(f, index);
        if key_throws && (!direct || self.repr(vty) == Repr::Ptr) {
            f.temps.push(if direct { x } else { o });
        }
        let Some(place) = self.place(f, Some(base)) else {
            f.temps.truncate(mark);
            self.not_yet(f, target.span);
            return;
        };
        if key_throws
            && let Place::Field {
                parent,
                owned: true,
                ..
            } = &place
        {
            f.temps.push(*parent);
        }
        self.unique_at(f, &place, bt);
        let d = f.b.local(ValType::I32);
        f.b.set(d);
        let t = self.expr(f, index);
        self.coerce(f, t, key, index.span);
        f.temps.truncate(mark);
        let k = f.b.local(self.repr(key).val().unwrap_or(ValType::I32));
        f.b.set(k);
        let found = self.dict_find(f, d, k, key);
        let n = f.b.local(ValType::I32);
        f.b.get(d);
        f.b.load(Mem::I32, ARR_LEN);
        f.b.set(n);
        // nil: remove the pair, moving the rest down.
        if !direct {
            f.b.get(o);
            f.b.op(Op::I32Eqz);
            f.b.open();
        }
        if !direct {
            f.b.get(found);
            f.b.i32(0);
            f.b.op(Op::I32GeS);
            f.b.open();
            Self::elem_at(f, d, found, false);
            f.b.load(Mem::I32, ARR_ELEMS);
            f.b.call(self.rt.release);
            Self::elem_at(f, d, found, false);
            f.b.i32(ARR_ELEMS as i32);
            f.b.op(Op::I32Add);
            Self::elem_at(f, d, found, false);
            f.b.i32(ARR_ELEMS as i32 + 8);
            f.b.op(Op::I32Add);
            f.b.get(n);
            f.b.get(found);
            f.b.op(Op::I32Sub);
            f.b.i32(1);
            f.b.op(Op::I32Sub);
            f.b.i32(8);
            f.b.op(Op::I32Mul);
            f.b.emit(Instr::MemoryCopy);
            f.b.get(d);
            f.b.get(n);
            f.b.i32(1);
            f.b.op(Op::I32Sub);
            f.b.store(Mem::I32, ARR_LEN);
            // The pairs moved down: the hash index no longer matches.
            f.b.get(d);
            f.b.call(self.rt.dict_forget);
            let then = f.b.close();
            f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
            if self.repr(key) == Repr::Ptr {
                f.b.get(k);
                f.b.call(self.rt.release);
            }
        }
        let removing = if direct { Vec::new() } else { f.b.close() };
        if !direct {
            f.b.open();
            // A value: a new pair, in the old one's place or at the end.
            let v = self.unwrap_into(f, o, vty);
            self.owned_copy(f, v, vty);
            f.b.set(x);
            f.b.get(o);
            f.b.call(self.rt.release);
        }
        // An existing pair that only this dictionary holds is updated in
        // place: no new pair, no hash-index change (the key stays).
        let inplace = f.b.local(ValType::I32);
        let pair_ptr = f.b.local(ValType::I32);
        f.b.i32(0);
        f.b.set(inplace);
        f.b.get(found);
        f.b.i32(0);
        f.b.op(Op::I32GeS);
        f.b.open();
        Self::elem_at(f, d, found, false);
        f.b.load(Mem::I32, ARR_ELEMS);
        f.b.tee(pair_ptr);
        f.b.load(Mem::I32, RC);
        f.b.i32(1);
        f.b.op(Op::I32Eq);
        f.b.set(inplace);
        let then = f.b.close();
        f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
        f.b.get(inplace);
        f.b.open();
        if let Some(vs) = slots.get(1) {
            f.b.get(pair_ptr);
            f.b.get(x);
            self.store_field(f, vs, true);
        }
        if self.repr(key) == Repr::Ptr {
            f.b.get(k);
            f.b.call(self.rt.release);
        }
        let in_place = f.b.close();
        f.b.open();
        self.alloc_instance(f, pair, &slots, vec![Some(k), Some(x)]);
        f.b.set(pair_ptr);
        f.b.get(found);
        f.b.i32(0);
        f.b.op(Op::I32LtS);
        f.b.open();
        // Append: grow first (the block may move).
        f.b.get(d);
        f.b.get(n);
        f.b.i32(1);
        f.b.op(Op::I32Add);
        f.b.i32(1);
        f.b.call(self.rt.arr_reserve);
        f.b.set(d);
        f.b.get(n);
        f.b.set(found);
        f.b.get(d);
        f.b.get(n);
        f.b.i32(1);
        f.b.op(Op::I32Add);
        f.b.store(Mem::I32, ARR_LEN);
        let then = f.b.close();
        f.b.open();
        Self::elem_at(f, d, found, false);
        f.b.load(Mem::I32, ARR_ELEMS);
        f.b.call(self.rt.release);
        let els = f.b.close();
        f.b.emit(Instr::If(BlockType::Empty, then, els));
        Self::elem_at(f, d, found, false);
        f.b.get(pair_ptr);
        f.b.store(Mem::I32, ARR_ELEMS);
        // A new pair at the end goes into the hash index too.
        if let Some(kind) = self.index_kind(key) {
            f.b.get(found);
            f.b.get(n);
            f.b.op(Op::I32Eq);
            f.b.open();
            f.b.get(d);
            f.b.i32(kind);
            f.b.call(self.rt.dict_added);
            let then = f.b.close();
            f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
        }
        let appending = f.b.close();
        f.b.emit(Instr::If(BlockType::Empty, in_place, appending));
        if !direct {
            let adding = f.b.close();
            f.b.emit(Instr::If(BlockType::Empty, removing, adding));
        }
        // The block may have moved: store it back where it lives, without
        // releasing what is there (the same block, or one already freed).
        self.put_raw(f, &place, d);
        self.end_place(f, &place);
    }

    /// Array and dictionary methods. `self` (owned) and the arguments are
    /// on the stack; a `mut fn` leaves its result and then `self`.
    /// Returns false for the ones that need closures (not lowered yet).
    fn collection_builtin(
        &mut self,
        f: &mut Fx<'a>,
        name: &str,
        self_ty: Option<TyId>,
        ret: TyId,
    ) -> bool {
        let Some(st) = self_ty else { return false };
        let Some(elem) = self.arr_elem(st) else {
            return false;
        };
        let repr = self.repr(elem);
        let ptrs = i32::from(repr == Repr::Ptr);
        let vt = repr.val().unwrap_or(ValType::I32);
        let compact = Self::compact(elem);
        let (eload, estore) = self.elem_mem(elem);
        let len = |f: &mut Fx<'a>, a: u32| {
            f.b.get(a);
            f.b.load(Mem::I32, ARR_LEN);
        };
        let release = self.rt.release;
        let drop_a = |f: &mut Fx<'a>, a: u32| {
            f.b.get(a);
            f.b.call(release);
        };
        match name {
            "antall" | "erTom" => {
                let a = f.b.local(ValType::I32);
                f.b.set(a);
                len(f, a);
                if name == "antall" {
                    f.b.op(Op::I64ExtendI32U);
                } else {
                    f.b.op(Op::I32Eqz);
                }
                drop_a(f, a);
            }
            "første" | "siste" => {
                let a = f.b.local(ValType::I32);
                f.b.set(a);
                len(f, a);
                f.b.open();
                let i = f.b.local(ValType::I32);
                if name == "første" {
                    f.b.i32(0);
                } else {
                    len(f, a);
                    f.b.i32(1);
                    f.b.op(Op::I32Sub);
                }
                f.b.set(i);
                let x = f.b.local(vt);
                Self::elem_at(f, a, i, compact);
                f.b.load(eload, ARR_ELEMS);
                f.b.set(x);
                self.owned_copy(f, x, elem);
                self.coerce(f, elem, ret, Span { start: 0, end: 0 });
                let then = f.b.close();
                f.b.open();
                f.b.i32(0);
                let els = f.b.close();
                f.b.emit(Instr::If(BlockType::Value(ValType::I32), then, els));
                drop_a(f, a);
            }
            "leggTil" => {
                let (a, x) = (f.b.local(ValType::I32), f.b.local(vt));
                if repr != Repr::Void {
                    f.b.set(x);
                }
                f.b.set(a);
                f.b.get(a);
                len(f, a);
                f.b.i32(1);
                f.b.op(Op::I32Add);
                f.b.i32(ptrs);
                f.b.call(self.rt.arr_reserve);
                f.b.set(a);
                let n = f.b.local(ValType::I32);
                len(f, a);
                f.b.set(n);
                if repr != Repr::Void {
                    Self::elem_at(f, a, n, compact);
                    f.b.get(x);
                    f.b.store(estore, ARR_ELEMS);
                }
                f.b.get(a);
                f.b.get(n);
                f.b.i32(1);
                f.b.op(Op::I32Add);
                f.b.store(Mem::I32, ARR_LEN);
                f.b.get(a);
            }
            "fjernSiste" => {
                let a = f.b.local(ValType::I32);
                f.b.i32(0);
                f.b.i32(ptrs);
                f.b.call(self.rt.arr_reserve);
                f.b.set(a);
                let r = f.b.local(ValType::I32);
                f.b.i32(0);
                f.b.set(r);
                len(f, a);
                f.b.open();
                let n = f.b.local(ValType::I32);
                len(f, a);
                f.b.i32(1);
                f.b.op(Op::I32Sub);
                f.b.tee(n);
                f.b.set(n);
                f.b.get(a);
                f.b.get(n);
                f.b.store(Mem::I32, ARR_LEN);
                // The element moves out to the caller.
                Self::elem_at(f, a, n, compact);
                f.b.load(eload, ARR_ELEMS);
                self.coerce(f, elem, ret, Span { start: 0, end: 0 });
                f.b.set(r);
                let then = f.b.close();
                f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
                f.b.get(r);
                f.b.get(a);
            }
            "fjernAlle" => {
                f.b.call(release);
                f.b.i32(0);
                let drop = self.arr_drop(elem);
                f.b.i32(drop);
                f.b.call(self.rt.arr_alloc);
            }
            "sortert" => {
                let a = f.b.local(ValType::I32);
                f.b.set(a);
                let c = self.arr_copy(f, a, elem);
                self.sort_in_place(f, c, elem);
                drop_a(f, a);
                f.b.get(c);
            }
            "nummerert" => {
                let a = f.b.local(ValType::I32);
                f.b.set(a);
                let pair = self.arr_elem(ret).unwrap_or(Types::ERROR);
                let slots = self.slots(pair).unwrap_or_default();
                let n = f.b.local(ValType::I32);
                len(f, a);
                f.b.set(n);
                let c = f.b.local(ValType::I32);
                f.b.get(n);
                let drop = self.arr_drop(pair);
                f.b.i32(drop);
                f.b.call(self.rt.arr_alloc);
                f.b.tee(c);
                f.b.get(n);
                f.b.store(Mem::I32, ARR_LEN);
                self.count_loop(f, n, &mut |this, f, i| {
                    let k = f.b.local(ValType::I64);
                    f.b.get(i);
                    f.b.op(Op::I64ExtendI32U);
                    f.b.set(k);
                    let x = f.b.local(vt);
                    Self::elem_at(f, a, i, compact);
                    f.b.load(eload, ARR_ELEMS);
                    f.b.set(x);
                    this.owned_copy(f, x, elem);
                    let y = f.b.local(vt);
                    if repr != Repr::Void {
                        f.b.set(y);
                    }
                    Self::elem_at(f, c, i, false);
                    this.alloc_instance(f, pair, &slots, vec![Some(k), repr.val().map(|_| y)]);
                    f.b.store(Mem::I32, ARR_ELEMS);
                });
                drop_a(f, a);
                f.b.get(c);
            }
            "verdier" | "nøkler" => {
                let a = f.b.local(ValType::I32);
                f.b.set(a);
                let slots = self.slots(elem).unwrap_or_default();
                let Some(slot) = slots.get(usize::from(name == "verdier")).cloned() else {
                    return false;
                };
                let n = f.b.local(ValType::I32);
                len(f, a);
                f.b.set(n);
                let c = f.b.local(ValType::I32);
                f.b.get(n);
                let drop = self.arr_drop(slot.ty);
                f.b.i32(drop);
                f.b.call(self.rt.arr_alloc);
                f.b.tee(c);
                f.b.get(n);
                f.b.store(Mem::I32, ARR_LEN);
                self.count_loop(f, n, &mut |this, f, i| {
                    let p = f.b.local(ValType::I32);
                    Self::elem_at(f, a, i, false);
                    f.b.load(Mem::I32, ARR_ELEMS);
                    f.b.set(p);
                    let x = this.field_into(f, p, slot.repr, slot.offset);
                    Self::elem_at(f, c, i, Self::compact(slot.ty));
                    this.owned_copy(f, x, slot.ty);
                    f.b.store(this.elem_mem(slot.ty).1, ARR_ELEMS);
                });
                drop_a(f, a);
                f.b.get(c);
            }
            "map" | "filter" | "flatMap" | "alle" | "fold" => {
                let c = f.b.local(ValType::I32);
                f.b.set(c);
                let out_ty = if name == "fold" || name == "alle" {
                    ret
                } else {
                    self.arr_elem(ret).unwrap_or(Types::ERROR)
                };
                let acc = f.b.local(self.repr(ret).val().unwrap_or(ValType::I32));
                if name == "fold" && self.repr(out_ty) != Repr::Void {
                    f.b.set(acc);
                }
                let a = f.b.local(ValType::I32);
                f.b.set(a);
                // The function's type, for the indirect call.
                let fret = match name {
                    "map" => out_ty,
                    "flatMap" => ret,
                    "fold" => ret,
                    _ => Types::prim(Prim::Bool),
                };
                let fparams = if name == "fold" {
                    vec![ret, elem]
                } else {
                    vec![elem]
                };
                let fn_ty = self.env.types.func(varde_types::ty::FnTy {
                    params: fparams,
                    ret: fret,
                    is_async: false,
                    blocking: false,
                    throws: false,
                });
                match name {
                    "fold" => {}
                    "alle" => {
                        f.b.i32(1);
                        f.b.set(acc);
                    }
                    _ => {
                        f.b.i32(0);
                        let drop = self.arr_drop(out_ty);
                        f.b.i32(drop);
                        f.b.call(self.rt.arr_alloc);
                        f.b.set(acc);
                    }
                }
                let n = f.b.local(ValType::I32);
                len(f, a);
                f.b.set(n);
                let done = f.b.open();
                self.count_loop(f, n, &mut |this, f, i| {
                    let x = f.b.local(vt);
                    Self::elem_at(f, a, i, compact);
                    f.b.load(eload, ARR_ELEMS);
                    f.b.set(x);
                    if name == "fold" {
                        // The accumulator moves into the call and back.
                        if this.repr(ret) != Repr::Void {
                            f.b.get(acc);
                        }
                    }
                    this.owned_copy(f, x, elem);
                    this.call_value(f, c, fn_ty);
                    match name {
                        "map" => {
                            let y = f.b.local(this.repr(out_ty).val().unwrap_or(ValType::I32));
                            if this.repr(out_ty) != Repr::Void {
                                f.b.set(y);
                            }
                            this.arr_push(f, acc, y, out_ty);
                        }
                        "filter" => {
                            f.b.open();
                            let y = f.b.local(vt);
                            this.owned_copy(f, x, elem);
                            if repr != Repr::Void {
                                f.b.set(y);
                            }
                            this.arr_push(f, acc, y, elem);
                            let then = f.b.close();
                            f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
                        }
                        "flatMap" => {
                            let r = f.b.local(ValType::I32);
                            f.b.set(r);
                            let m = f.b.local(ValType::I32);
                            f.b.get(r);
                            f.b.load(Mem::I32, ARR_LEN);
                            f.b.set(m);
                            let orepr = this.repr(out_ty);
                            this.count_loop(f, m, &mut |this, f, k| {
                                let y = f.b.local(orepr.val().unwrap_or(ValType::I32));
                                Self::elem_at(f, r, k, Self::compact(out_ty));
                                f.b.load(this.elem_mem(out_ty).0, ARR_ELEMS);
                                f.b.set(y);
                                this.owned_copy(f, y, out_ty);
                                let z = f.b.local(orepr.val().unwrap_or(ValType::I32));
                                if orepr != Repr::Void {
                                    f.b.set(z);
                                }
                                this.arr_push(f, acc, z, out_ty);
                            });
                            f.b.get(r);
                            f.b.call(this.rt.release);
                        }
                        "alle" => {
                            f.b.op(Op::I32Eqz);
                            f.b.open();
                            f.b.i32(0);
                            f.b.set(acc);
                            f.b.br(done);
                            let then = f.b.close();
                            f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
                        }
                        _ => {
                            if this.repr(ret) != Repr::Void {
                                f.b.set(acc);
                            }
                        }
                    }
                });
                f.close_block(BlockType::Empty);
                drop_a(f, a);
                drop_a(f, c);
                if self.repr(ret) != Repr::Void {
                    f.b.get(acc);
                }
            }
            "sammen" => {
                let (a, sep) = (f.b.local(ValType::I32), f.b.local(ValType::I32));
                f.b.set(sep);
                f.b.set(a);
                let acc = f.b.local(ValType::I32);
                self.push_str(f, "");
                f.b.set(acc);
                let n = f.b.local(ValType::I32);
                len(f, a);
                f.b.set(n);
                self.count_loop(f, n, &mut |this, f, i| {
                    f.b.get(i);
                    f.b.open();
                    this.read_var(
                        f,
                        Var {
                            local: sep,
                            ty: Types::prim(Prim::String),
                            repr: Repr::Ptr,
                        },
                    );
                    this.concat_into(f, acc);
                    let then = f.b.close();
                    f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
                    let x = f.b.local(vt);
                    Self::elem_at(f, a, i, compact);
                    f.b.load(eload, ARR_ELEMS);
                    f.b.set(x);
                    this.append_text(f, acc, x, elem, false);
                });
                drop_a(f, a);
                drop_a(f, sep);
                f.b.get(acc);
            }
            _ => return false,
        }
        true
    }

    fn is_range(&self, ty: TyId) -> bool {
        match self.env.types.get(ty) {
            Ty::Named(d, _) => self.env.known.get("Range") == Some(d),
            _ => false,
        }
    }

    /// Start, end and whether the end is included, from the `Range`
    /// block in local `r` (borrowed), as new locals.
    fn range_parts(&mut self, f: &mut Fx<'a>, r: u32) -> (u32, u32, u32) {
        let (i, end, incl) = (
            f.b.local(ValType::I64),
            f.b.local(ValType::I64),
            f.b.local(ValType::I32),
        );
        for (l, m, off) in [
            (i, Mem::I64, HEADER),
            (end, Mem::I64, HEADER + SLOT),
            (incl, Mem::I32, HEADER + 2 * SLOT),
        ] {
            f.b.get(r);
            f.b.load(m, off);
            f.b.set(l);
        }
        (i, end, incl)
    }

    /// Appends the owned value in local `v` to the array in local `a`
    /// (which may move).
    fn arr_push(&mut self, f: &mut Fx<'a>, a: u32, v: u32, elem: TyId) {
        let repr = self.repr(elem);
        let n = f.b.local(ValType::I32);
        f.b.get(a);
        f.b.load(Mem::I32, ARR_LEN);
        f.b.set(n);
        f.b.get(a);
        f.b.get(n);
        f.b.i32(1);
        f.b.op(Op::I32Add);
        f.b.i32(i32::from(repr == Repr::Ptr));
        f.b.call(self.rt.arr_reserve);
        f.b.set(a);
        if repr != Repr::Void {
            Self::elem_at(f, a, n, Self::compact(elem));
            f.b.get(v);
            f.b.store(self.elem_mem(elem).1, ARR_ELEMS);
        }
        f.b.get(a);
        f.b.get(n);
        f.b.i32(1);
        f.b.op(Op::I32Add);
        f.b.store(Mem::I32, ARR_LEN);
    }

    /// A new array (+1) of `n` elements copied from the borrowed array
    /// in local `a`, owning its own references.
    fn arr_copy(&mut self, f: &mut Fx<'a>, a: u32, elem: TyId) -> u32 {
        let n = f.b.local(ValType::I32);
        f.b.get(a);
        f.b.load(Mem::I32, ARR_LEN);
        f.b.set(n);
        let c = f.b.local(ValType::I32);
        f.b.get(n);
        let drop = self.arr_drop(elem);
        f.b.i32(drop);
        f.b.call(self.rt.arr_alloc);
        f.b.tee(c);
        f.b.get(n);
        f.b.store(Mem::I32, ARR_LEN);
        f.b.get(c);
        f.b.i32(ARR_ELEMS as i32);
        f.b.op(Op::I32Add);
        f.b.get(a);
        f.b.i32(ARR_ELEMS as i32);
        f.b.op(Op::I32Add);
        f.b.get(n);
        if !Self::compact(elem) {
            f.b.i32(8);
            f.b.op(Op::I32Mul);
        }
        f.b.emit(Instr::MemoryCopy);
        if self.repr(elem) == Repr::Ptr {
            self.count_loop(f, n, &mut |this, f, i| {
                Self::elem_at(f, c, i, false);
                f.b.load(Mem::I32, ARR_ELEMS);
                f.b.call(this.rt.retain);
            });
        }
        c
    }

    /// Sorts the unique array in local `c` in place (insertion sort).
    fn sort_in_place(&mut self, f: &mut Fx<'a>, c: u32, elem: TyId) {
        // A stable merge sort in the runtime, O(n log n) (D160); it compares
        // through a function that takes the addresses of two elements.
        if self.repr(elem) == Repr::Void {
            return;
        }
        let cmp = self.cmp_at_fn(elem);
        f.b.get(c);
        f.b.i32(Self::stride(elem) as i32);
        f.b.i32(self.m.table_index(cmp) as i32);
        f.b.call(self.rt.sort);
    }

    /// `cmp_at(a, b) -> -1 | 0 | 1` for the addresses of two elements of an
    /// array of `elem`.
    fn cmp_at_fn(&mut self, elem: TyId) -> FuncId {
        if let Some(&id) = self.cmp_at_fns.get(&elem) {
            return id;
        }
        let cmp = self.cmp_fn(elem);
        let (eload, _) = self.elem_mem(elem);
        let mut f = Self::scratch(&[ValType::I32, ValType::I32], &[ValType::I32]);
        f.b.get(0);
        f.b.load(eload, 0);
        f.b.get(1);
        f.b.load(eload, 0);
        f.b.call(cmp);
        let id = self.m.add_func(f.b.finish("cmp_at", None));
        self.cmp_at_fns.insert(elem, id);
        id
    }

    fn read_var(&mut self, f: &mut Fx<'a>, var: Var) {
        if f.cells.contains(&var.local) {
            let repr = self.repr(var.ty);
            f.b.get(var.local);
            f.b.load(mem(repr), HEADER);
            if repr == Repr::Ptr {
                let v = f.b.local(ValType::I32);
                f.b.tee(v);
                f.b.get(v);
                f.b.call(self.rt.retain);
            }
            return;
        }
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
        if self.is_protocol(to) && !self.is_protocol(from) {
            self.box_proto(f, from);
            return;
        }
        let Some(inner) = self.optional_inner(to) else {
            return;
        };
        if self.repr(from) == Repr::Void || self.layers(from) >= self.layers(to) {
            return;
        }
        // `Int` into `Int??` goes through `Int?` first.
        self.coerce(f, from, inner, span);
        let _ = span;
        match self.repr(inner) {
            Repr::Ptr if self.optional_inner(inner).is_none() => {}
            Repr::Ptr => self.box_ptr(f),
            repr => self.box_scalar(f, repr),
        }
    }

    /// How many `?` wrap a type: 0 for `Int`, 2 for `Int??`.
    fn layers(&self, mut t: TyId) -> usize {
        let mut n = 0;
        while let Some(i) = self.optional_inner(t) {
            n += 1;
            t = i;
        }
        n
    }

    /// Puts the owned pointer (or nil) on the stack in a box that owns it:
    /// `T??` where `.some(nil)` is not nil.
    fn box_ptr(&mut self, f: &mut Fx<'a>) {
        let drop = match self.box_drop {
            Some(d) => d,
            None => {
                let mut b = FuncBuilder::new(&[ValType::I32], &[]);
                b.get(0);
                b.load(Mem::I32, HEADER);
                b.call(self.rt.release);
                let id = self.m.add_func(b.finish("drop_box", None));
                let d = self.m.table_index(id) as i32;
                self.box_drop = Some(d);
                d
            }
        };
        let v = f.b.local(ValType::I32);
        f.b.set(v);
        f.b.i32(SLOT as i32);
        f.b.i32(drop);
        f.b.call(self.rt.alloc);
        let p = f.b.local(ValType::I32);
        f.b.tee(p);
        f.b.get(v);
        f.b.store(Mem::I32, HEADER);
        f.b.get(p);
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
        if f.view.is_some()
            && let Some(t) = self.view_expr(f, e)
        {
            return t;
        }
        let ty = self.type_at(f, e.span);
        // In a `vis` block `if` and `match` build children: they give no value.
        let ty = if f.view.is_some() && self.is_view_ty(ty) {
            Types::VOID
        } else {
            ty
        };
        match &e.kind {
            ExprKind::Int(_) | ExprKind::Float(_) => {
                // A literal where `T?` is expected is a `T`, then boxed.
                let scalar = self.optional_inner(ty).unwrap_or(ty);
                // A Float32 holds a value rounded to 32 bits, like the
                // results of its arithmetic.
                let single = self.prim(scalar) == Some(Prim::Float32);
                let round = |x: f64| if single { f64::from(x as f32) } else { x };
                match (&e.kind, self.repr(scalar)) {
                    (ExprKind::Int(v), Repr::F64) => f.b.f64(round(*v as f64)),
                    (ExprKind::Int(v), _) => f.b.i64(*v as i64),
                    (ExprKind::Float(v), _) => f.b.f64(round(*v)),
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
            ExprKind::SelfRef => match f.self_var {
                Some(v) => {
                    self.read_var(f, v);
                    v.ty
                }
                None => {
                    self.not_yet(f, e.span);
                    self.zero(f, ty);
                    ty
                }
            },
            ExprKind::Member(base, name) => self.member(f, base, name, ty),
            ExprKind::OptMember(base, name) => self.member(f, base, name, ty),
            ExprKind::Array(items) => {
                let elem = self.arr_elem(ty).unwrap_or(Types::ERROR);
                let values: Vec<_> = items.iter().map(|x| (None, x)).collect();
                self.array_of(f, elem, &values);
                ty
            }
            ExprKind::Dict(pairs) => {
                let elem = self.arr_elem(ty).unwrap_or(Types::ERROR);
                let values: Vec<_> = pairs.iter().map(|(k, v)| (Some(k), v)).collect();
                self.array_of(f, elem, &values);
                ty
            }
            ExprKind::Index(base, index) => self.index(f, base, index, ty, None),
            ExprKind::Match { subject, arms } => self.match_expr(f, subject, arms, ty),
            ExprKind::Closure(c) => {
                self.closure(f, c, ty);
                ty
            }
            ExprKind::Do { body, catches } => self.do_expr(f, body, catches, ty),
            ExprKind::Force(inner) => {
                let t = self.expr(f, inner);
                let Some(w) = self.optional_inner(t) else {
                    return t;
                };
                // `!` on nil is a bug in the program: trap (spec §11).
                let o = f.b.local(ValType::I32);
                f.b.tee(o);
                f.b.op(Op::I32Eqz);
                f.b.if_(|b| b.trap());
                f.b.get(o);
                self.unwrap_owned(f, w);
                w
            }
            ExprKind::ImplicitMember(name) => self.case_value(f, ty, &name.name, &[], e.span),
            ExprKind::Tuple(items) => {
                let Some(slots) = self.slots(ty) else {
                    self.not_yet(f, e.span);
                    self.zero(f, ty);
                    return ty;
                };
                let mut values = Vec::new();
                let track = items.iter().any(|x| self.may_throw(f, x));
                let mark = f.temps.len();
                for (x, slot) in items.iter().zip(&slots) {
                    let t = self.expr(f, x);
                    self.coerce(f, t, slot.ty, x.span);
                    let l = self.stash(f, slot.repr, track);
                    values.push(l);
                }
                self.alloc_instance(f, ty, &slots, values);
                f.temps.truncate(mark);
                ty
            }
            ExprKind::Ident(name) => self.ident(f, name, e.span, ty),
            ExprKind::Unary(op, inner) => self.unary(f, *op, inner, ty, e.span),
            ExprKind::Binary(op, a, b) => self.binary(f, *op, a, b, ty, e.span),
            ExprKind::Is(x, t) => {
                let from = self.expr(f, x);
                let target = self.resolve_type(t);
                let v = f.b.local(ValType::I32);
                f.b.set(v);
                match target {
                    Some(target) if self.is_protocol(from) => self.proto_is(f, v, target),
                    _ => {
                        self.not_yet(f, e.span);
                        f.b.i32(0);
                    }
                }
                f.b.get(v);
                self.discard(f, from);
                ty
            }
            ExprKind::Cast {
                expr,
                optional: true,
                ..
            } if self.is_protocol(self.raw_type(f, expr.span)) => {
                self.expr(f, expr);
                let to = self.optional_inner(ty).unwrap_or(ty);
                let v = f.b.local(ValType::I32);
                f.b.set(v);
                self.proto_is(f, v, to);
                f.b.open();
                if self.is_protocol(to) {
                    // The same box serves as the other protocol.
                    f.b.get(v);
                    f.b.get(v);
                    f.b.call(self.rt.retain);
                } else {
                    let repr = self.repr(to);
                    let x = f.b.local(repr.val().unwrap_or(ValType::I32));
                    if repr != Repr::Void {
                        f.b.get(v);
                        f.b.load(mem(repr), HEADER + SLOT);
                        f.b.set(x);
                    }
                    self.owned_copy(f, x, to);
                }
                self.coerce(f, to, ty, e.span);
                let then = f.b.close();
                f.b.open();
                f.b.i32(0);
                let els = f.b.close();
                f.b.emit(Instr::If(BlockType::Value(ValType::I32), then, els));
                f.b.get(v);
                f.b.call(self.rt.release);
                ty
            }
            ExprKind::Cast {
                expr,
                optional: true,
                ..
            } => {
                let from = self.expr(f, expr);
                let to = self.optional_inner(ty).unwrap_or(ty);
                if (self.repr(from), self.repr(to)) == (Repr::I64, Repr::F64)
                    || (self.repr(from), self.repr(to)) == (Repr::F64, Repr::I64)
                {
                    self.exact_number(f, from, to, ty);
                    return ty;
                }
                if self.repr(from) != Repr::I64 || self.repr(to) != Repr::I64 {
                    self.not_yet(f, e.span);
                    self.discard(f, from);
                    self.zero(f, ty);
                    return ty;
                }
                // `as?` between integers: nil unless the value fits.
                let (v, ok) = (f.b.local(ValType::I64), f.b.local(ValType::I32));
                f.b.set(v);
                let unsigned = |p: Option<Prim>| p == Some(Prim::UInt64);
                let (pf, pt) = (self.prim(from), self.prim(to));
                if unsigned(pf) != unsigned(pt) {
                    f.b.get(v);
                    f.b.i64(0);
                    f.b.op(Op::I64GeS);
                } else {
                    f.b.i32(1);
                }
                f.b.set(ok);
                self.fits(f, v, to, ok);
                f.b.get(ok);
                f.b.open();
                f.b.get(v);
                self.coerce(f, to, ty, e.span);
                let then = f.b.close();
                f.b.open();
                f.b.i32(0);
                let els = f.b.close();
                f.b.emit(Instr::If(BlockType::Value(ValType::I32), then, els));
                ty
            }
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
            // After `x != nil`, the checker lets `x` be the wrapped value.
            if let Some(inner) = self.optional_inner(var.ty)
                && inner == ty
            {
                self.unwrap_owned(f, inner);
                return inner;
            }
            return var.ty;
        }
        // A field of `self`, read without `self.`.
        if let Some(sv) = f.self_var
            && let Some(slot) = self.slot(sv.ty, name)
        {
            f.b.get(sv.local);
            self.load_field(f, &slot);
            return slot.ty;
        }
        let constant = f
            .owner
            .and_then(|o| self.member_const(o, name))
            .or_else(|| {
                self.env
                    .globals
                    .get(name)
                    .and_then(|id| match self.env.decl(*id) {
                        Decl::Const(c) => Some((c.file, c.value)),
                        _ => None,
                    })
            });
        match constant {
            // A constant's value is computed where it is used.
            Some((file, value)) => {
                let t = self.foreign(f, file, HashMap::new(), value);
                self.coerce(f, t, ty, span);
                ty
            }
            None => {
                if let Some(t) = self.type_value(f, name) {
                    return t;
                }
                let key = (f.file, span.start, span.end);
                if let Some(Res::Fn { id, subst }) = self.env.resolved.get(&key).cloned()
                    && let Ty::Fn(_) = self.env.types.get(ty)
                {
                    return self.fn_value(f, id, subst, ty, span);
                }
                self.not_yet(f, span);
                self.zero(f, ty);
                ty
            }
        }
    }

    /// A type used as a value (`felter(Bruker)`, spec §13): a `Type`,
    /// which holds the list of its fields.
    fn type_value(&mut self, f: &mut Fx<'a>, name: &str) -> Option<TyId> {
        let d = *self.env.globals.get(name)?;
        if !matches!(self.env.decl(d), Decl::Type(_)) {
            return None;
        }
        let type_decl = *self.env.known.get("Type")?;
        let felt = *self.env.globals.get("Felt")?;
        let felt_ty = self.env.types.intern(Ty::Named(felt, vec![]));
        let ty = self.env.types.intern(Ty::Named(d, vec![]));
        let names: Vec<String> = self.slots(ty)?.into_iter().map(|s| s.name).collect();
        let felt_slots = self.slots(felt_ty)?;
        let drop = self.arr_drop(felt_ty);
        let a = f.b.local(ValType::I32);
        f.b.i32(names.len() as i32);
        f.b.i32(drop);
        f.b.call(self.rt.arr_alloc);
        f.b.set(a);
        for (i, n) in names.iter().enumerate() {
            f.b.get(a);
            let v = f.b.local(ValType::I32);
            self.push_str(f, n);
            f.b.set(v);
            self.alloc_instance(f, felt_ty, &felt_slots, vec![Some(v)]);
            f.b.store(Mem::I32, ARR_ELEMS + 8 * i as u32);
        }
        f.b.get(a);
        f.b.i32(names.len() as i32);
        f.b.store(Mem::I32, ARR_LEN);
        f.b.get(a);
        Some(self.env.types.intern(Ty::Named(type_decl, vec![])))
    }

    /// A named function used as a value: a closure that calls it.
    fn fn_value(
        &mut self,
        f: &mut Fx<'a>,
        id: DeclId,
        subst: Vec<(DeclId, TyId)>,
        ty: TyId,
        span: Span,
    ) -> TyId {
        let info = self.env.fn_info(id).cloned().expect("function");
        if info.builtin || info.owner.is_some() {
            self.not_yet(f, span);
            self.zero(f, ty);
            return ty;
        }
        let subst: HashMap<DeclId, TyId> = subst
            .into_iter()
            .map(|(k, v)| (k, self.concrete(v, &f.subst)))
            .collect();
        let target = self.instance(id, subst);
        let Ty::Fn(ft) = self.env.types.get(ty).clone() else {
            return ty;
        };
        let mut params: Vec<ValType> = Vec::new();
        for p in &ft.params {
            params.extend(self.repr(*p).val());
        }
        let results: Vec<ValType> = self.repr(ft.ret).val().into_iter().collect();
        let mut with_env = params.clone();
        with_env.push(ValType::I32);
        let mut b = FuncBuilder::new(&with_env, &results);
        for i in 0..params.len() {
            b.get(i as u32);
        }
        b.call(target);
        let thunk = self.m.add_func(b.finish("fn_value", None));
        let index = self.m.table_index(thunk) as i32;
        let c = f.b.local(ValType::I32);
        f.b.i32(SLOT as i32);
        f.b.i32(-1);
        f.b.call(self.rt.alloc);
        f.b.tee(c);
        f.b.i32(index);
        f.b.store(Mem::I32, HEADER);
        f.b.get(c);
        ty
    }

    /// `base.name`: a field, a property, or a constant of a type.
    fn member(&mut self, f: &mut Fx<'a>, base: &'a Expr, name: &'a Ident, ty: TyId) -> TyId {
        let key = (f.file, name.span.start, name.span.end);
        if let Some(Res::Fn { id, subst }) = self.env.resolved.get(&key).cloned() {
            if self.optional_inner(self.raw_type(f, base.span)).is_some() {
                return self.chained_call(f, name.span, base, id, subst, &[], ty);
            }
            return self.fn_call(f, name.span, Some(base), id, subst, &[], ty);
        }
        let bt = self.type_at(f, base.span);
        if let Ty::Meta(t) = self.env.types.get(bt).clone() {
            if self
                .enum_cases(t)
                .is_some_and(|cs| cs.iter().any(|c| c.0 == name.name))
            {
                return self.case_value(f, t, &name.name, &[], name.span);
            }
            let found = match self.env.types.get(t) {
                Ty::Named(d, _) => self.member_const(*d, &name.name),
                _ => None,
            };
            return match found {
                Some((file, value)) => {
                    let v = self.foreign(f, file, HashMap::new(), value);
                    self.coerce(f, v, ty, name.span);
                    ty
                }
                None => {
                    self.not_yet(f, name.span);
                    self.zero(f, ty);
                    ty
                }
            };
        }
        if let Some(inner) = self.optional_inner(bt) {
            // `a?.b` (or `.b` later in such a chain): nil stays nil.
            let Some(slot) = self.slot(inner, &name.name) else {
                self.not_yet(f, name.span);
                self.zero(f, ty);
                return ty;
            };
            self.expr(f, base);
            let o = f.b.local(ValType::I32);
            f.b.set(o);
            f.b.get(o);
            f.b.open();
            let v = self.unwrap_into(f, o, inner);
            f.b.get(v);
            self.load_field(f, &slot);
            self.coerce(f, slot.ty, ty, name.span);
            f.b.get(o);
            f.b.call(self.rt.release);
            let then = f.b.close();
            f.b.open();
            self.zero(f, ty);
            let els = f.b.close();
            f.b.emit(Instr::If(self.repr(ty).block(), then, els));
            return ty;
        }
        let Some(slot) = self.slot(bt, &name.name) else {
            self.not_yet(f, name.span);
            self.zero(f, ty);
            return ty;
        };
        self.expr(f, base);
        let p = f.b.local(ValType::I32);
        f.b.tee(p);
        self.load_field(f, &slot);
        f.b.get(p);
        f.b.call(self.rt.release);
        slot.ty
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
        // While a later part may throw, the text so far must be released
        // on the error path.
        let throws = parts
            .iter()
            .any(|p| matches!(p, StrPart::Expr(x) if self.may_throw(f, x)));
        let mark = f.temps.len();
        for (k, part) in parts.iter().enumerate() {
            if k == 1 && throws {
                f.temps.push(acc);
            }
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
        f.temps.truncate(mark);
        if first {
            let a = self.string_literal("");
            f.b.i32(a as i32);
        } else {
            f.b.get(acc);
        }
    }

    /// `acc = acc + top`, consuming both old strings; `acc` grows in place
    /// when nobody else holds it.
    fn concat_into(&mut self, f: &mut Fx<'a>, acc: u32) {
        let piece = f.b.local(ValType::I32);
        f.b.set(piece);
        f.b.get(acc);
        f.b.get(piece);
        f.b.call(self.rt.str_append);
        f.b.set(acc);
    }

    /// Replaces the owned value on the stack by its text form (D24).
    fn text_of(&mut self, f: &mut Fx<'a>, t: TyId, span: Span) {
        match self.prim(t) {
            Some(Prim::String) => {}
            Some(Prim::Bool) => f.b.call(self.rt.bool_to_str),
            Some(Prim::Char) => f.b.call(self.rt.char_to_str),
            Some(Prim::Float) => f.b.call(self.rt.float_to_str),
            Some(Prim::Float32) => f.b.call(self.rt.float32_to_str),
            Some(Prim::UInt64) => f.b.call(self.rt.uint_to_str),
            Some(_) => f.b.call(self.rt.int_to_str),
            None if matches!(self.env.types.get(t), Ty::Fn(_) | Ty::Error | Ty::Never) => {
                self.not_yet(f, span);
                self.discard(f, t);
                f.b.i32(0);
            }
            None => {
                // Compound values: a text function per type (D26).
                let text = self.text_fn(t, false);
                match self.repr(t).val() {
                    Some(vt) => {
                        let v = f.b.local(vt);
                        f.b.tee(v);
                        f.b.call(text);
                        f.b.get(v);
                        self.discard(f, t);
                    }
                    None => f.b.call(text),
                }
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
            UnOp::Await if f.async_ctx.is_some() => self.await_expr(f, span, inner, ty),
            UnOp::Comptime => self.comptime_expr(f, inner, ty, span),
            UnOp::Await => self.expr(f, inner),
            // The calls inside check the register themselves.
            UnOp::Try => {
                f.try_depth += 1;
                let t = self.expr(f, inner);
                f.try_depth -= 1;
                t
            }
            UnOp::TryForce => {
                f.handlers.push(Handler::Trap);
                f.try_depth += 1;
                let t = self.expr(f, inner);
                f.try_depth -= 1;
                f.handlers.pop();
                t
            }
            UnOp::TryOpt => {
                let _ = span;
                let end = f.b.open();
                let failed = f.b.open();
                f.handlers.push(Handler::Jump {
                    label: failed,
                    depth: f.scopes.len(),
                    temps: f.temps.len(),
                });
                f.try_depth += 1;
                let t = self.expr(f, inner);
                f.try_depth -= 1;
                f.handlers.pop();
                if self.repr(t) == Repr::Void {
                    // `try? call()` of something with no value: a box that is not nil.
                    f.b.i32(0);
                    self.box_scalar(f, Repr::I32);
                } else {
                    self.coerce(f, t, ty, inner.span);
                }
                f.b.br(end);
                f.close_block(BlockType::Empty);
                // The error is dropped; the value is nil.
                f.b.global_get(self.err);
                f.b.call(self.rt.release);
                f.b.i32(0);
                f.b.global_set(self.err);
                f.b.i32(0);
                f.close_block(BlockType::Value(ValType::I32));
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
                let mut held = None;
                for (k, x) in [a, b].into_iter().enumerate() {
                    let t = self.expr(f, x);
                    self.coerce(f, t, ty, x.span);
                    if k == 0 {
                        // The left value waits while the right may throw.
                        held = self.hold(f, ty, self.may_throw(f, b));
                    }
                }
                if held.is_some() {
                    // The right value is on the stack above nothing: put
                    // it away, bring the left one back, then the right.
                    let vt = self.repr(ty).val().unwrap_or(ValType::I32);
                    let r = f.b.local(vt);
                    f.b.set(r);
                    Self::unhold(f, held);
                    f.b.get(r);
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
            BinOp::RangeExcl | BinOp::RangeIncl => {
                // A `Range` value: start, end, whether the end is included.
                let bound = match self.env.types.get(ty) {
                    Ty::Named(_, args) => args.first().copied().unwrap_or(Types::ERROR),
                    _ => Types::ERROR,
                };
                if self.repr(bound) != Repr::I64 {
                    self.not_yet(f, span);
                    self.zero(f, ty);
                    return ty;
                }
                let (lo, hi) = (f.b.local(ValType::I64), f.b.local(ValType::I64));
                for (x, l) in [(a, lo), (b, hi)] {
                    let t = self.expr(f, x);
                    self.coerce(f, t, bound, x.span);
                    f.b.set(l);
                }
                let r = f.b.local(ValType::I32);
                f.b.i32(3 * SLOT as i32);
                f.b.i32(-1);
                f.b.call(self.rt.alloc);
                f.b.tee(r);
                f.b.get(lo);
                f.b.store(Mem::I64, HEADER);
                f.b.get(r);
                f.b.get(hi);
                f.b.store(Mem::I64, HEADER + SLOT);
                f.b.get(r);
                f.b.i32(i32::from(op == BinOp::RangeIncl));
                f.b.store(Mem::I32, HEADER + 2 * SLOT);
                f.b.get(r);
                ty
            }
            BinOp::Coalesce => {
                // `d[k] ?? x` on a dictionary: no optional box (D148).
                if let ExprKind::Index(base, index) = &a.kind {
                    let (at, bt) = (self.type_at(f, a.span), self.type_at(f, base.span));
                    if ty != at
                        && self.optional_inner(at) == Some(ty)
                        && matches!(self.env.types.get(bt), Ty::Dict(..))
                        && !self.may_throw(f, b)
                    {
                        return self.index(f, base, index, ty, Some(b));
                    }
                }
                let ta = self.expr(f, a);
                let Some(inner) = self.optional_inner(ta) else {
                    return ta;
                };
                let o = f.b.local(ValType::I32);
                f.b.tee(o);
                f.b.open();
                f.b.get(o);
                // `a ?? b` with an optional `b` stays optional.
                if ty != ta {
                    self.unwrap_owned(f, inner);
                }
                let then = f.b.close();
                f.b.open();
                let tb = self.expr(f, b);
                self.coerce(f, tb, ty, b.span);
                let els = f.b.close();
                f.b.emit(Instr::If(self.repr(ty).block(), then, els));
                ty
            }
            BinOp::Eq | BinOp::Ne
                if matches!(a.kind, ExprKind::Nil) || matches!(b.kind, ExprKind::Nil) =>
            {
                // `x == nil`: only whether there is a value.
                let x = if matches!(a.kind, ExprKind::Nil) {
                    b
                } else {
                    a
                };
                let t = self.expr(f, x);
                if self.optional_inner(t).is_none() && self.repr(t) != Repr::Ptr {
                    // A value that is never optional is never nil.
                    self.discard(f, t);
                    f.b.i32(i32::from(op == BinOp::Ne));
                    return ty;
                }
                let o = f.b.local(ValType::I32);
                f.b.tee(o);
                f.b.op(Op::I32Eqz);
                if op == BinOp::Ne {
                    f.b.op(Op::I32Eqz);
                }
                f.b.get(o);
                self.discard(f, t);
                ty
            }
            BinOp::Eq | BinOp::Ne if self.optional_operands(f, a, b).is_some() => {
                let opt = self.optional_operands(f, a, b).unwrap_or(ty);
                let inner = self.optional_inner(opt).unwrap_or(opt);
                let mut locals = [0; 2];
                for (i, x) in [a, b].into_iter().enumerate() {
                    let t = self.expr(f, x);
                    self.coerce(f, t, opt, x.span);
                    locals[i] = f.b.local(ValType::I32);
                    f.b.set(locals[i]);
                }
                let [oa, ob] = locals;
                // Equal if both are nil, or both have equal values.
                f.b.get(oa);
                f.b.op(Op::I32Eqz);
                f.b.get(ob);
                f.b.op(Op::I32Eqz);
                f.b.op(Op::I32Or);
                f.b.open();
                f.b.get(oa);
                f.b.op(Op::I32Eqz);
                f.b.get(ob);
                f.b.op(Op::I32Eqz);
                f.b.op(Op::I32And);
                let then = f.b.close();
                f.b.open();
                for o in [oa, ob] {
                    let v = self.unwrap_into(f, o, inner);
                    self.owned_copy(f, v, inner);
                }
                self.compare(f, BinOp::Eq, inner, span);
                let els = f.b.close();
                f.b.emit(Instr::If(BlockType::Value(ValType::I32), then, els));
                if op == BinOp::Ne {
                    f.b.op(Op::I32Eqz);
                }
                for o in [oa, ob] {
                    f.b.get(o);
                    f.b.call(self.rt.release);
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
                let mut held = None;
                for (k, x) in [a, b].into_iter().enumerate() {
                    let t = self.expr(f, x);
                    self.coerce(f, t, operand, x.span);
                    if k == 0 {
                        held = self.hold(f, operand, self.may_throw(f, b));
                    }
                }
                if held.is_some() {
                    // Left value waits while the right may throw.
                    let vt = self.repr(operand).val().unwrap_or(ValType::I32);
                    let r = f.b.local(vt);
                    f.b.set(r);
                    Self::unhold(f, held);
                    f.b.get(r);
                }
                self.compare(f, op, operand, span);
                ty
            }
        }
    }

    /// The optional type of `a == b` if either side is optional.
    fn optional_operands(&mut self, f: &Fx<'a>, a: &Expr, b: &Expr) -> Option<TyId> {
        let (ta, tb) = (self.type_at(f, a.span), self.type_at(f, b.span));
        [ta, tb]
            .into_iter()
            .find(|t| self.optional_inner(*t).is_some())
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
            _ if matches!(
                self.env.types.get(t),
                Ty::Named(..) | Ty::Tuple(_) | Ty::Array(_)
            ) =>
            {
                // Structs, tuples, arrays and enums with data (D28, D158).
                let (x, y) = (f.b.local(ValType::I32), f.b.local(ValType::I32));
                f.b.set(y);
                f.b.set(x);
                f.b.get(x);
                f.b.get(y);
                if matches!(op, BinOp::Eq | BinOp::Ne) {
                    let eq = self.eq_fn(t);
                    f.b.call(eq);
                    if op == BinOp::Ne {
                        f.b.op(Op::I32Eqz);
                    }
                } else {
                    let cmp = self.cmp_fn(t);
                    f.b.call(cmp);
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
                for l in [x, y] {
                    f.b.get(l);
                    f.b.call(self.rt.release);
                }
            }
            _ => {
                self.not_yet(f, span);
                f.b.drop_value();
                f.b.drop_value();
                f.b.i32(0);
            }
        }
    }

    /// `eq(a, b) -> Bool` for borrowed values of `ty`: every field equal,
    /// the same case with equal payloads, scalars by value. A class is
    /// equal only to itself (D28).
    fn eq_fn(&mut self, ty: TyId) -> FuncId {
        if let Some(&id) = self.eq_fns.get(&ty) {
            return id;
        }
        let vt = self.repr(ty).val().unwrap_or(ValType::I32);
        let id = self.m.add_func(Func {
            name: "eq".into(),
            params: vec![vt, vt],
            results: vec![ValType::I32],
            locals: vec![],
            body: vec![],
            export: None,
        });
        self.eq_fns.insert(ty, id);
        let mut f = Self::scratch(&[vt, vt], &[ValType::I32]);
        let both = |f: &mut Fx<'a>, op: Op| {
            f.b.get(0);
            f.b.get(1);
            f.b.op(op);
        };
        let ret0 = |b: &mut FuncBuilder| {
            b.i32(0);
            b.emit(Instr::Return);
        };
        let repr = self.repr(ty);
        match self.env.types.get(ty).clone() {
            _ if repr == Repr::I64 => both(&mut f, Op::I64Eq),
            _ if repr == Repr::F64 => both(&mut f, Op::F64Eq),
            _ if repr == Repr::I32 => both(&mut f, Op::I32Eq),
            Ty::Prim(Prim::String) => {
                f.b.get(0);
                f.b.get(1);
                f.b.call(self.rt.str_eq);
            }
            Ty::Optional(inner) => {
                // Both nil, or both values that are equal.
                let eq = self.eq_fn(inner);
                let done = f.b.open();
                f.b.get(0);
                f.b.op(Op::I32Eqz);
                f.b.get(1);
                f.b.op(Op::I32Eqz);
                f.b.op(Op::I32And);
                f.b.if_(|b| {
                    b.i32(1);
                    b.emit(Instr::Return);
                });
                f.b.get(0);
                f.b.op(Op::I32Eqz);
                f.b.get(1);
                f.b.op(Op::I32Eqz);
                f.b.op(Op::I32Or);
                f.b.br_if(done);
                let a = self.unwrap_into(&mut f, 0, inner);
                let b = self.unwrap_into(&mut f, 1, inner);
                f.b.get(a);
                f.b.get(b);
                f.b.call(eq);
                f.b.emit(Instr::Return);
                f.close_block(BlockType::Empty);
                f.b.i32(0);
            }
            Ty::Named(d, _) if self.kind_of(d) == Some(Kind::Class) => both(&mut f, Op::I32Eq),
            Ty::Named(d, _) if self.kind_of(d) == Some(Kind::Enum) => {
                let cases = self.enum_cases(ty).unwrap_or_default();
                // A different case is a different value.
                f.b.get(0);
                f.b.load(Mem::I32, HEADER);
                f.b.get(1);
                f.b.load(Mem::I32, HEADER);
                f.b.op(Op::I32Ne);
                f.b.if_(ret0);
                for (i, (_, fields)) in cases.iter().enumerate() {
                    if fields.is_empty() {
                        continue;
                    }
                    f.b.get(0);
                    f.b.load(Mem::I32, HEADER);
                    f.b.i32(i as i32);
                    f.b.op(Op::I32Eq);
                    f.b.open();
                    for (j, (_, ft)) in fields.iter().enumerate() {
                        let r = self.repr(*ft);
                        let a = self.field_into(&mut f, 0, r, case_offset(j));
                        let b = self.field_into(&mut f, 1, r, case_offset(j));
                        let eq = self.eq_fn(*ft);
                        f.b.get(a);
                        f.b.get(b);
                        f.b.call(eq);
                        f.b.op(Op::I32Eqz);
                        f.b.if_(ret0);
                    }
                    let then = f.b.close();
                    f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
                }
                f.b.i32(1);
            }
            Ty::Named(..) | Ty::Tuple(_) => {
                let slots = self.slots(ty).unwrap_or_default();
                for slot in &slots {
                    let a = self.field_into(&mut f, 0, slot.repr, slot.offset);
                    let b = self.field_into(&mut f, 1, slot.repr, slot.offset);
                    let eq = self.eq_fn(slot.ty);
                    f.b.get(a);
                    f.b.get(b);
                    f.b.call(eq);
                    f.b.op(Op::I32Eqz);
                    f.b.if_(ret0);
                }
                f.b.i32(1);
            }
            Ty::Array(elem) => {
                // The same length, then every element equal (D158).
                f.b.get(0);
                f.b.load(Mem::I32, ARR_LEN);
                f.b.get(1);
                f.b.load(Mem::I32, ARR_LEN);
                f.b.op(Op::I32Ne);
                f.b.if_(ret0);
                let n = f.b.local(ValType::I32);
                f.b.get(0);
                f.b.load(Mem::I32, ARR_LEN);
                f.b.set(n);
                let eq = self.eq_fn(elem);
                let compact = Self::compact(elem);
                let load = self.elem_mem(elem).0;
                let evt = self.repr(elem).val().unwrap_or(ValType::I32);
                self.count_loop(&mut f, n, &mut |_, f, i| {
                    let (x, y) = (f.b.local(evt), f.b.local(evt));
                    for (a, v) in [(0, x), (1, y)] {
                        Self::elem_at(f, a, i, compact);
                        f.b.load(load, ARR_ELEMS);
                        f.b.set(v);
                    }
                    f.b.get(x);
                    f.b.get(y);
                    f.b.call(eq);
                    f.b.op(Op::I32Eqz);
                    f.b.if_(ret0);
                });
                f.b.i32(1);
            }
            _ => {
                // Not comparable by value (the checker keeps most out).
                if self.failed.is_none() {
                    self.failed = Some(Diagnostic::new(Span { start: 0, end: 0 }, NOT_YET));
                }
                f.b.i32(0);
            }
        }
        *self.m.func_mut(id) = f.b.finish("eq", None);
        id
    }

    /// Replaces the owned string on the stack by the number it spells, as
    /// a `to?` (nil if it is not one or does not fit).
    fn parse_number(&mut self, f: &mut Fx<'a>, to: TyId, ty: TyId) {
        let s = f.b.local(ValType::I32);
        f.b.tee(s);
        let float = self.repr(to) == Repr::F64;
        let (v, ok) = (
            f.b.local(if float { ValType::F64 } else { ValType::I64 }),
            f.b.local(ValType::I32),
        );
        let uint64 = self.prim(to) == Some(Prim::UInt64);
        f.b.call(if float {
            self.rt.parse_float
        } else if uint64 {
            self.rt.parse_uint
        } else {
            self.rt.parse_int
        });
        f.b.set(ok);
        f.b.set(v);
        f.b.get(s);
        f.b.call(self.rt.release);
        // `parse_uint` already covers the whole range of `UInt64`.
        if !float && !uint64 {
            self.fits(f, v, to, ok);
        }
        f.b.get(ok);
        f.b.open();
        f.b.get(v);
        if float {
            self.convert(f, Types::prim(Prim::Float), to, Span { start: 0, end: 0 });
        }
        self.coerce(f, to, ty, Span { start: 0, end: 0 });
        let then = f.b.close();
        f.b.open();
        f.b.i32(0);
        let els = f.b.close();
        f.b.emit(Instr::If(BlockType::Value(ValType::I32), then, els));
    }

    /// `x as? T` between an integer and a float: the value if it survives
    /// the conversion unchanged (`2.0 as? Int` is 2, `2.5 as? Int` is nil).
    fn exact_number(&mut self, f: &mut Fx<'a>, from: TyId, to: TyId, ty: TyId) {
        const TWO_63: f64 = 9_223_372_036_854_775_808.0;
        let ok = f.b.local(ValType::I32);
        if self.repr(from) == Repr::I64 {
            let (v, x) = (f.b.local(ValType::I64), f.b.local(ValType::F64));
            f.b.set(v);
            f.b.get(v);
            f.b.op(if self.prim(from) == Some(Prim::UInt64) {
                Op::F64ConvertI64U
            } else {
                Op::F64ConvertI64S
            });
            if self.prim(to) == Some(Prim::Float32) {
                f.b.op(Op::F32DemoteF64);
                f.b.op(Op::F64PromoteF32);
            }
            f.b.set(x);
            // Back again must give the same integer (and stay in range).
            f.b.get(x);
            f.b.f64(TWO_63);
            f.b.op(Op::F64Lt);
            f.b.get(x);
            f.b.f64(-TWO_63);
            f.b.op(Op::F64Ge);
            f.b.op(Op::I32And);
            f.b.open();
            f.b.get(x);
            f.b.op(Op::I64TruncF64S);
            f.b.get(v);
            f.b.op(Op::I64Eq);
            if self.prim(from) == Some(Prim::UInt64) {
                f.b.get(v);
                f.b.i64(0);
                f.b.op(Op::I64GeS);
                f.b.op(Op::I32And);
            }
            let then = f.b.close();
            f.b.open();
            f.b.i32(0);
            let els = f.b.close();
            f.b.emit(Instr::If(BlockType::Value(ValType::I32), then, els));
            f.b.set(ok);
            f.b.get(ok);
            f.b.open();
            f.b.get(x);
            self.coerce(f, to, ty, Span { start: 0, end: 0 });
        } else {
            let (x, v) = (f.b.local(ValType::F64), f.b.local(ValType::I64));
            f.b.set(x);
            // A whole number in the range of Int64.
            f.b.get(x);
            f.b.op(Op::F64Trunc);
            f.b.get(x);
            f.b.op(Op::F64Eq);
            f.b.get(x);
            f.b.f64(TWO_63);
            f.b.op(Op::F64Lt);
            f.b.op(Op::I32And);
            f.b.get(x);
            f.b.f64(if self.prim(to) == Some(Prim::UInt64) {
                0.0
            } else {
                -TWO_63
            });
            f.b.op(Op::F64Ge);
            f.b.op(Op::I32And);
            f.b.set(ok);
            f.b.get(ok);
            f.b.open();
            f.b.get(x);
            f.b.op(Op::I64TruncF64S);
            let then = f.b.close();
            f.b.open();
            f.b.i64(0);
            let els = f.b.close();
            f.b.emit(Instr::If(BlockType::Value(ValType::I64), then, els));
            f.b.set(v);
            self.fits(f, v, to, ok);
            f.b.get(ok);
            f.b.open();
            f.b.get(v);
            self.coerce(f, to, ty, Span { start: 0, end: 0 });
        }
        let then = f.b.close();
        f.b.open();
        f.b.i32(0);
        let els = f.b.close();
        f.b.emit(Instr::If(BlockType::Value(ValType::I32), then, els));
    }

    /// `ok = ok && the i64 in local v fits integer type ty`.
    fn fits(&mut self, f: &mut Fx<'a>, v: u32, ty: TyId, ok: u32) {
        let Some(p) = self.prim(ty) else { return };
        if width(p) == 64 {
            return;
        }
        f.b.get(v);
        if matches!(p, Prim::Int8 | Prim::Int16 | Prim::Int32) {
            self.wrap_range(f, ty);
            f.b.get(v);
            f.b.op(Op::I64Eq);
        } else {
            f.b.i64((1i64 << width(p)) - 1);
            f.b.op(Op::I64LeU);
        }
        f.b.get(ok);
        f.b.op(Op::I32And);
        f.b.set(ok);
    }

    /// `as` and `Int(x)` between number types; narrowing traps if the
    /// value does not fit (spec §4).
    fn convert(&mut self, f: &mut Fx<'a>, from: TyId, to: TyId, span: Span) {
        const TWO_63: f64 = 9_223_372_036_854_775_808.0;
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
                // Truncates toward zero; NaN and out-of-range trap.
                if pt == Some(Prim::UInt64) {
                    // From 2^63 up, convert the part above 2^63 and set the
                    // top bit; the truncation traps at 2^64 (D156).
                    let x = f.b.local(ValType::F64);
                    f.b.tee(x);
                    f.b.f64(TWO_63);
                    f.b.op(Op::F64Ge);
                    f.b.open();
                    f.b.get(x);
                    f.b.f64(TWO_63);
                    f.b.op(Op::F64Sub);
                    f.b.op(Op::I64TruncF64S);
                    f.b.i64(i64::MIN);
                    f.b.op(Op::I64Xor);
                    let big = f.b.close();
                    f.b.open();
                    f.b.get(x);
                    f.b.op(Op::I64TruncF64S);
                    trap_negative(f);
                    let small = f.b.close();
                    f.b.emit(Instr::If(BlockType::Value(ValType::I64), big, small));
                } else {
                    f.b.op(Op::I64TruncF64S);
                }
                self.check_range(f, to);
            }
            (Repr::I32, Repr::I64) => {
                // A code point; a small integer type may not hold it.
                f.b.op(Op::I64ExtendI32U);
                self.check_range(f, to);
            }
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
        // The variables of `if let` live in the `then` branch.
        f.scopes.push(Scope::default());
        self.cond_tests_rewind(f, conds, fail, then, els);
        let then_never = self.block_value(f, then, want) == Types::NEVER;
        if then_never {
            f.scopes.pop();
        } else {
            self.pop_scope(f);
        }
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
            f.b.trap();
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
                let receiver = match &callee.kind {
                    ExprKind::Member(base, _) | ExprKind::OptMember(base, _) => Some(&**base),
                    _ => None,
                };
                f.trailing = trailing;
                if let Some(base) = receiver
                    && self.optional_inner(self.raw_type(f, base.span)).is_some()
                {
                    return self.chained_call(f, e.span, base, id, subst, args, ty);
                }
                self.fn_call(f, e.span, receiver, id, subst, args, ty)
            }
            Some(Res::Value) if trailing.is_none() => {
                let ct = self.expr(f, callee);
                let c = f.b.local(ValType::I32);
                f.b.set(c);
                // Our copy of the closure is released on an error path too,
                // and so are the arguments computed before one that throws.
                let mark = f.temps.len();
                f.temps.push(c);
                if let Ty::Fn(ft) = self.env.types.get(ct).clone() {
                    let mut held: Vec<Option<u32>> = Vec::new();
                    for (k, (a, pt)) in args.iter().zip(&ft.params).enumerate() {
                        let t = self.expr(f, &a.value);
                        self.coerce(f, t, *pt, a.value.span);
                        let later = args[k + 1..].iter().any(|x| self.may_throw(f, &x.value));
                        let h = self.hold(f, *pt, later || held.iter().any(Option::is_some));
                        held.push(h);
                    }
                    for h in held {
                        Self::unhold(f, h);
                    }
                }
                self.call_value(f, c, ct);
                f.temps.truncate(mark);
                f.b.get(c);
                f.b.call(self.rt.release);
                match self.env.types.get(ct).clone() {
                    Ty::Fn(ft) if ft.is_async => self.task_ty(ft.ret),
                    Ty::Fn(ft) => ft.ret,
                    _ => ty,
                }
            }
            Some(Res::Case { ty: t, index }) if trailing.is_none() => {
                let t = self.concrete(t, &f.subst);
                let name = if self.optional_inner(t).is_some() {
                    // `Optional` declares `some` first, then `none`.
                    if index == 0 { "some" } else { "none" }.to_string()
                } else {
                    self.enum_cases(t)
                        .and_then(|cs| cs.get(index).map(|c| c.0.clone()))
                        .unwrap_or_default()
                };
                self.case_value(f, t, &name, args, e.span)
            }
            Some(Res::Construct(t)) if trailing.is_none() => {
                let t = self.concrete(t, &f.subst);
                self.construct(f, t, args, e.span)
            }
            Some(Res::Convert(to)) if args.len() == 1 => {
                let to = self.concrete(to, &f.subst);
                let from = self.expr(f, &args[0].value);
                if self.prim(from) == Some(Prim::String)
                    && self.prim(to).is_some_and(Prim::is_number)
                {
                    self.parse_number(f, to, ty);
                    return ty;
                }
                let number_or_char = |p: Prim| {
                    p.is_number()
                        || (p == Prim::Char
                            && to != Types::prim(Prim::Float)
                            && to != Types::prim(Prim::Float32))
                };
                if self.prim(from).is_some_and(number_or_char) && self.prim(to).is_some() {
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

    /// A closure value: its body becomes a function taking the arguments
    /// and then the closure's own block, which holds the table index and
    /// the captured values. A captured `var` is shared through its cell.
    fn closure(&mut self, f: &mut Fx<'a>, c: &'a Closure, fn_ty: TyId) {
        let Ty::Fn(ft) = self.env.types.get(fn_ty).clone() else {
            self.not_yet(f, c.body.span);
            f.b.i32(0);
            return;
        };
        let names = closure_names(c);
        // What to capture: outer variables the body names, and `self`.
        let mut caps: Vec<(String, Var, bool)> = Vec::new();
        let mut sorted: Vec<&String> = names.iter().collect();
        sorted.sort();
        for n in sorted {
            if let Some(v) = f.lookup(n)
                && !caps.iter().any(|(m, _, _)| m == n)
            {
                caps.push((n.clone(), v, f.cells.contains(&v.local)));
            }
        }
        let self_cap = f
            .self_var
            .filter(|_| names.contains("self") || names.iter().any(|n| f.lookup(n).is_none()));
        // The environment block.
        let n = caps.len() + usize::from(self_cap.is_some());
        let mut ptr_slots = Vec::new();
        let env = f.b.local(ValType::I32);
        let mut stores = Vec::new();
        for (i, (_, v, cell)) in caps.iter().enumerate() {
            let off = case_offset(i);
            let repr = if *cell { Repr::Ptr } else { self.repr(v.ty) };
            if repr == Repr::Ptr {
                ptr_slots.push(off);
            }
            stores.push((off, *v, repr));
        }
        if let Some(sv) = self_cap {
            let off = case_offset(caps.len());
            if sv.repr == Repr::Ptr {
                ptr_slots.push(off);
            }
            stores.push((off, sv, sv.repr));
        }
        let drop = if ptr_slots.is_empty() {
            -1
        } else {
            let mut b = FuncBuilder::new(&[ValType::I32], &[]);
            for &o in &ptr_slots {
                b.get(0);
                b.load(Mem::I32, o);
                b.call(self.rt.release);
            }
            let id = self.m.add_func(b.finish("drop_closure", None));
            self.m.table_index(id) as i32
        };
        // The function itself.
        let mut params: Vec<ValType> = Vec::new();
        for p in &ft.params {
            params.extend(self.repr(*p).val());
        }
        params.push(ValType::I32);
        let results: Vec<ValType> = self.repr(ft.ret).val().into_iter().collect();
        let is_async = ft.is_async;
        let mut g = Fx {
            b: if is_async {
                // The step function takes the task; the arguments are locals.
                FuncBuilder::new(&[ValType::I32], &[])
            } else {
                FuncBuilder::new(&params, &results)
            },
            subst: f.subst.clone(),
            scopes: vec![Scope::default()],
            loops: Vec::new(),
            ret: ft.ret,
            file: f.file,
            self_var: None,
            mut_self: false,
            owner: f.owner,
            cells: HashSet::new(),
            borrowed: HashSet::new(),
            captured: captured_names(&c.body),
            trailing: None,
            handlers: Vec::new(),
            receiver: None,
            temps: Vec::new(),
            try_depth: 0,
            view: None,
            async_ctx: None,
        };
        let (env_param, arg_locals) = if is_async {
            let mut arg_locals = Vec::new();
            for pt in &ft.params {
                if let Some(vt) = self.repr(*pt).val() {
                    arg_locals.push(g.b.local(vt));
                }
            }
            (g.b.local(ValType::I32), arg_locals)
        } else {
            (params.len() as u32 - 1, Vec::new())
        };
        for (off, v, repr) in &stores {
            let Some(vt) = repr.val() else { continue };
            let l = g.b.local(vt);
            g.b.get(env_param);
            g.b.load(mem(*repr), *off);
            g.b.set(l);
            g.borrowed.insert(l);
            let is_self =
                self_cap.is_some_and(|sv| sv.local == v.local) && *off == case_offset(caps.len());
            if is_self {
                g.self_var = Some(Var {
                    local: l,
                    ty: v.ty,
                    repr: v.repr,
                });
            } else if let Some((name, _, cell)) = caps.iter().find(|(_, cv, _)| cv.local == v.local)
            {
                if *cell {
                    g.cells.insert(l);
                }
                g.bind(
                    name,
                    Var {
                        local: l,
                        ty: v.ty,
                        repr: *repr,
                    },
                );
            }
        }
        // Parameters, in a scope of their own.
        g.scopes.push(Scope::default());
        let mut index = 0;
        for (p, pt) in c.params.iter().zip(&ft.params) {
            let repr = self.repr(*pt);
            if repr != Repr::Void {
                let local = if is_async {
                    arg_locals[index as usize]
                } else {
                    index
                };
                g.bind(
                    &p.name.name,
                    Var {
                        local,
                        ty: *pt,
                        repr,
                    },
                );
                index += 1;
            }
        }
        if is_async {
            let state = g.b.local(ValType::I32);
            g.async_ctx = Some(asyn::AsyncCtx {
                task: 0,
                state,
                numbers: asyn::number_awaits(&c.body),
                // The call borrows the closure's block; the frame keeps it.
                release_on_exit: vec![env_param],
            });
        }
        // A closure inside a handler body is a state closure (D68): the
        // handler may store it, and then it outlives the picture.
        let outer_handlers = std::mem::replace(&mut self.handler_count, 0);
        let value = self.block_value(&mut g, &c.body, Some(ft.ret));
        self.handler_count = outer_handlers;
        if value != Types::NEVER {
            let repr = self.repr(ft.ret);
            self.return_from(&mut g, repr);
        }
        // What a preserved closure needs to be safe across a reload: the
        // environment it reads and the code it runs. Only a closure that is
        // an event handler is transient: `render` rebuilds the handler
        // table, so no old handler can survive. A closure that appears in a
        // `vis` block but is stored by a call is not transient.
        let layout = crate::ir::closure_layout(&params, &results, n, &ptr_slots, is_async);
        let transient = self.handler_count > 0;
        let (id, code) = if is_async {
            let (step, slots) = asyn::to_frame(g.b.finish("closure_step", None));
            let code = step.fingerprint();
            let step_id = self.m.add_func(step);
            let body_index = self.m.table_index(step_id);
            // A task body is only reachable from tasks made by this slot,
            // so it follows the closure's transient flag (D68).
            self.m.mark_closure(
                body_index,
                crate::ir::ClosureEntry {
                    layout: 1,
                    code: self.m.code_fingerprint(step_id) | 1,
                    transient,
                },
            );
            let body_index = body_index as i32;
            // What callers call: the arguments and the block, giving the task.
            let retain = vec![params.len() - 1];
            let start = self.async_start("closure", &params, slots, body_index, &retain);
            (self.m.add_func(start), code)
        } else {
            let func = g.b.finish("closure", None);
            let code = func.fingerprint();
            (self.m.add_func(func), code)
        };
        let slot = self.m.table_index(id);
        self.m.mark_closure(
            slot,
            crate::ir::ClosureEntry {
                layout,
                code,
                transient,
            },
        );
        let index = slot as i32;
        // Build the value.
        f.b.i32(SLOT as i32 * (n as i32 + 1));
        f.b.i32(drop);
        f.b.call(self.rt.alloc);
        f.b.tee(env);
        f.b.i32(index);
        f.b.store(Mem::I32, HEADER);
        for (off, v, repr) in stores {
            if repr == Repr::Void {
                continue;
            }
            f.b.get(env);
            if f.cells.contains(&v.local) {
                // The cell itself is shared.
                f.b.get(v.local);
                f.b.get(v.local);
                f.b.call(self.rt.retain);
            } else {
                self.read_var(f, v);
            }
            f.b.store(mem(repr), off);
        }
        f.b.get(env);
    }

    /// Calls the function value in local `c` (borrowed) with the
    /// arguments already on the stack.
    fn call_value(&mut self, f: &mut Fx<'a>, c: u32, fn_ty: TyId) {
        let Ty::Fn(ft) = self.env.types.get(fn_ty).clone() else {
            return;
        };
        let mut params: Vec<ValType> = Vec::new();
        for p in &ft.params {
            params.extend(self.repr(*p).val());
        }
        params.push(ValType::I32);
        let results: Vec<ValType> = if ft.is_async {
            // Calling an async function value gives its task.
            vec![ValType::I32]
        } else {
            self.repr(ft.ret).val().into_iter().collect()
        };
        f.b.get(c);
        f.b.get(c);
        f.b.load(Mem::I32, HEADER);
        f.b.emit(Instr::CallIndirect { params, results });
        // The thunk of a throwing function leaves its error in the register.
        if ft.throws && !ft.is_async {
            self.check_error(f);
        }
    }

    /// The recorded type of a span, before generic arguments are filled
    /// in (enough to see a protocol).
    fn raw_type(&self, f: &Fx<'a>, span: Span) -> TyId {
        self.table
            .get(&(f.file, span.start, span.end))
            .copied()
            .unwrap_or(Types::ERROR)
    }

    fn kind_of(&self, d: DeclId) -> Option<Kind> {
        self.env.ty_info(d).map(|t| t.kind)
    }

    fn is_protocol(&self, ty: TyId) -> bool {
        matches!(self.env.types.get(ty), Ty::Named(d, _) if self.kind_of(*d) == Some(Kind::Protocol))
    }

    /// The method `name` a concrete type declares (or gets from an
    /// extension), with its type's generic arguments.
    fn find_impl(&mut self, ty: TyId, name: &str) -> Option<(DeclId, HashMap<DeclId, TyId>)> {
        let (d, args) = self.env.decl_of(ty)?;
        let info = self.env.ty_info(d)?;
        if info.kind == Kind::Protocol {
            return None;
        }
        let id = *info.members.get(name)?;
        let subst = info.generics.iter().copied().zip(args).collect();
        match self.env.decl(id) {
            Decl::Fn(m) if m.body.is_some() || m.builtin => Some((id, subst)),
            _ => None,
        }
    }

    /// Whether a concrete type conforms to `proto`, directly or through a
    /// protocol that refines it.
    fn conforms(&mut self, ty: TyId, proto: DeclId) -> bool {
        let Some((d, _)) = self.env.decl_of(ty) else {
            return false;
        };
        let mut todo: Vec<TyId> = self
            .env
            .ty_info(d)
            .map(|t| t.conforms.clone())
            .unwrap_or_default();
        let mut seen = Vec::new();
        while let Some(c) = todo.pop() {
            let Ty::Named(p, _) = self.env.types.get(c).clone() else {
                continue;
            };
            if p == proto {
                return true;
            }
            if !seen.contains(&p) {
                seen.push(p);
                todo.extend(
                    self.env
                        .ty_info(p)
                        .map(|t| t.conforms.clone())
                        .unwrap_or_default(),
                );
            }
        }
        false
    }

    fn type_id(&mut self, ty: TyId) -> i32 {
        match self.type_ids.iter().position(|t| *t == ty) {
            Some(i) => i as i32,
            None => {
                self.type_ids.push(ty);
                self.type_ids.len() as i32 - 1
            }
        }
    }

    /// Puts the owned concrete value on the stack in a protocol box: its
    /// type id at `HEADER`, the value in the next slot.
    fn box_proto(&mut self, f: &mut Fx<'a>, from: TyId) {
        self.box_proto_into(&mut f.b, from);
    }

    fn box_proto_into(&mut self, b: &mut FuncBuilder, from: TyId) {
        let repr = self.repr(from);
        let tid = self.type_id(from);
        let v = b.local(repr.val().unwrap_or(ValType::I32));
        if repr != Repr::Void {
            b.set(v);
        }
        let drop = if repr == Repr::Ptr {
            let mut d = FuncBuilder::new(&[ValType::I32], &[]);
            d.get(0);
            d.load(Mem::I32, HEADER + SLOT);
            d.call(self.rt.release);
            let id = self.m.add_func(d.finish("drop_proto", None));
            self.m.table_index(id) as i32
        } else {
            -1
        };
        let p = b.local(ValType::I32);
        b.i32(2 * SLOT as i32);
        b.i32(drop);
        b.call(self.rt.alloc);
        b.tee(p);
        b.i32(tid);
        b.store(Mem::I32, HEADER);
        if repr != Repr::Void {
            b.get(p);
            b.get(v);
            b.store(mem(repr), HEADER + SLOT);
        }
        b.get(p);
    }

    fn dispatcher(&mut self, method: DeclId) -> FuncId {
        if let Some(&d) = self.dispatch.get(&method) {
            return d;
        }
        let info = self.env.fn_info(method).cloned().expect("method");
        let mut params = vec![ValType::I32];
        for p in &info.params {
            params.extend(self.repr(p.ty).val());
        }
        let mut results: Vec<ValType> = self.repr(info.ret).val().into_iter().collect();
        // A method that changes the value gives the new box back (D161).
        if info.mutating {
            results.push(ValType::I32);
        }
        let id = self.m.add_func(Func {
            name: "dispatch".into(),
            params,
            results,
            locals: vec![],
            body: vec![Instr::Unreachable],
            export: None,
        });
        self.dispatch.insert(method, id);
        id
    }

    fn conform_fn(&mut self, proto: DeclId) -> FuncId {
        if let Some(&d) = self.conform_fns.get(&proto) {
            return d;
        }
        let id = self.m.add_func(Func {
            name: "conforms".into(),
            params: vec![ValType::I32],
            results: vec![ValType::I32],
            locals: vec![],
            body: vec![Instr::I32Const(0)],
            export: None,
        });
        self.conform_fns.insert(proto, id);
        id
    }

    /// (Re)builds every dispatcher and conformance test for the types
    /// known now.
    fn build_dispatchers(&mut self) {
        let types = self.type_ids.clone();
        let mut methods: Vec<(DeclId, FuncId)> =
            self.dispatch.iter().map(|(k, v)| (*k, *v)).collect();
        methods.sort();
        for (method, fid) in methods {
            let info = self.env.fn_info(method).cloned().expect("method");
            let proto = info.owner.expect("protocol method");
            let func = self.m.func(fid).clone();
            let mut b = FuncBuilder::new(&func.params, &func.results);
            for (tid, ty) in types.iter().enumerate() {
                if !self.conforms(*ty, proto) {
                    continue;
                }
                let target = match self.find_impl(*ty, &info.name) {
                    Some((impl_id, subst)) => self.instance(impl_id, subst),
                    None if info.body.is_some() => {
                        self.instance_as(method, HashMap::new(), Some(*ty))
                    }
                    None => continue,
                };
                let repr = self.repr(*ty);
                b.get(0);
                b.load(Mem::I32, HEADER);
                b.i32(tid as i32);
                b.op(Op::I32Eq);
                let n = func.params.len() as u32;
                let mutating = info.mutating;
                b.if_(|b| {
                    if repr != Repr::Void {
                        b.get(0);
                        b.load(mem(repr), HEADER + SLOT);
                        // The callee owns and returns the value: the box
                        // keeps its own reference (D161).
                        if mutating && repr == Repr::Ptr {
                            let pl = b.local(ValType::I32);
                            b.tee(pl);
                            b.get(pl);
                            b.call(self.rt.retain);
                        }
                    }
                    for i in 1..n {
                        b.get(i);
                    }
                    b.call(target);
                    if mutating {
                        // The new value in a new box; the old box goes.
                        self.box_proto_into(b, *ty);
                        b.get(0);
                        b.call(self.rt.release);
                    }
                    b.emit(Instr::Return);
                });
            }
            b.trap();
            *self.m.func_mut(fid) = b.finish("dispatch", None);
        }
        for (proto, quoted, fid) in self.proto_texts.clone() {
            let mut b = FuncBuilder::new(&[ValType::I32], &[ValType::I32]);
            let Ty::Named(pd, _) = self.env.types.get(proto).clone() else {
                continue;
            };
            for (tid, ty) in types.iter().enumerate() {
                if !self.conforms(*ty, pd) {
                    continue;
                }
                let text = self.text_fn(*ty, quoted);
                let repr = self.repr(*ty);
                b.get(0);
                b.load(Mem::I32, HEADER);
                b.i32(tid as i32);
                b.op(Op::I32Eq);
                b.if_(|b| {
                    if repr != Repr::Void {
                        b.get(0);
                        b.load(mem(repr), HEADER + SLOT);
                    }
                    b.call(text);
                    b.emit(Instr::Return);
                });
            }
            b.trap();
            *self.m.func_mut(fid) = b.finish("text", None);
        }
        let mut protos: Vec<(DeclId, FuncId)> =
            self.conform_fns.iter().map(|(k, v)| (*k, *v)).collect();
        protos.sort();
        for (proto, fid) in protos {
            let mut b = FuncBuilder::new(&[ValType::I32], &[ValType::I32]);
            for (tid, ty) in types.iter().enumerate() {
                if self.conforms(*ty, proto) {
                    b.get(0);
                    b.i32(tid as i32);
                    b.op(Op::I32Eq);
                    b.if_(|b| {
                        b.i32(1);
                        b.emit(Instr::Return);
                    });
                }
            }
            b.i32(0);
            *self.m.func_mut(fid) = b.finish("conforms", None);
        }
    }

    /// A type written in the source (`is Sirkel`), for the simple forms.
    fn resolve_type(&mut self, t: &varde_syntax::Type) -> Option<TyId> {
        let varde_syntax::TypeExpr::Named { path, args } = &t.kind else {
            return None;
        };
        if path.len() != 1 || !args.is_empty() {
            return None;
        }
        let name = &path[0].name;
        if let Some(p) = Prim::ALL.iter().find(|p| p.name() == name) {
            return Some(Types::prim(*p));
        }
        let d = *self.env.globals.get(name)?;
        matches!(self.env.decl(d), Decl::Type(_))
            .then(|| self.env.types.intern(Ty::Named(d, vec![])))
    }

    /// Pushes whether the protocol box in local `v` (borrowed) holds a
    /// value of `target` (a type, or another protocol).
    fn proto_is(&mut self, f: &mut Fx<'a>, v: u32, target: TyId) {
        f.b.get(v);
        f.b.load(Mem::I32, HEADER);
        match self.env.types.get(target).clone() {
            Ty::Named(p, _) if self.kind_of(p) == Some(Kind::Protocol) => {
                let c = self.conform_fn(p);
                f.b.call(c);
            }
            _ => {
                let tid = self.type_id(target);
                f.b.i32(tid);
                f.b.op(Op::I32Eq);
            }
        }
    }

    /// `a?.m(...)`: nil if `a` is nil, else the method's result as an
    /// optional.
    #[allow(clippy::too_many_arguments)]
    fn chained_call(
        &mut self,
        f: &mut Fx<'a>,
        span: Span,
        base: &'a Expr,
        id: DeclId,
        subst: Vec<(DeclId, TyId)>,
        args: &'a [Arg],
        ty: TyId,
    ) -> TyId {
        if self.env.fn_info(id).is_some_and(|i| i.mutating) {
            return self.chained_mut_call(f, span, base, id, subst, args, ty);
        }
        let trailing = f.trailing.take();
        let bt = self.expr(f, base);
        let Some(inner) = self.optional_inner(bt) else {
            self.not_yet(f, span);
            self.discard(f, bt);
            self.zero(f, ty);
            return ty;
        };
        let o = f.b.local(ValType::I32);
        f.b.tee(o);
        f.b.open();
        f.b.get(o);
        self.unwrap_owned(f, inner);
        let v = f.b.local(self.repr(inner).val().unwrap_or(ValType::I32));
        if self.repr(inner) != Repr::Void {
            f.b.set(v);
        }
        f.receiver = Some((v, inner));
        f.trailing = trailing;
        let rt = self.fn_call(f, span, Some(base), id, subst, args, ty);
        // `T??` flattens: an optional result stays as it is.
        self.chain_result(f, rt, ty, span);
        let then = f.b.close();
        f.b.open();
        self.zero(f, ty);
        let els = f.b.close();
        f.b.emit(Instr::If(self.repr(ty).block(), then, els));
        ty
    }

    /// The result of the call of `a?.m()` as the optional `ty`. A method
    /// without a result gives `()?`: a small block that is not nil (D161).
    fn chain_result(&mut self, f: &mut Fx<'a>, rt: TyId, ty: TyId, span: Span) {
        if self.repr(rt) == Repr::Void && self.repr(ty) == Repr::Ptr {
            f.b.i32(8);
            f.b.i32(-1);
            f.b.call(self.rt.alloc);
        } else {
            self.coerce(f, rt, ty, span);
        }
    }

    /// `a?.m(...)` where `m` changes its receiver (D161): if the optional
    /// variable, field or element `a` holds a value, the method works on it
    /// and the changed value goes back; nil stays nil.
    #[allow(clippy::too_many_arguments)]
    fn chained_mut_call(
        &mut self,
        f: &mut Fx<'a>,
        span: Span,
        base: &'a Expr,
        id: DeclId,
        subst: Vec<(DeclId, TyId)>,
        args: &'a [Arg],
        ty: TyId,
    ) -> TyId {
        let trailing = f.trailing.take();
        let Some(p) = self.place(f, Some(base)) else {
            self.not_yet(f, span);
            self.zero(f, ty);
            return ty;
        };
        let bt = self.place_ty(&p);
        let Some(inner) = self.optional_inner(bt) else {
            self.end_place(f, &p);
            self.not_yet(f, span);
            self.zero(f, ty);
            return ty;
        };
        self.take(f, &p);
        let o = f.b.local(ValType::I32);
        f.b.tee(o);
        f.b.open();
        f.b.get(o);
        self.unwrap_owned(f, inner);
        let v = f.b.local(self.repr(inner).val().unwrap_or(ValType::I32));
        if self.repr(inner) != Repr::Void {
            f.b.set(v);
        }
        f.receiver = Some((v, inner));
        f.trailing = trailing;
        let rt = self.fn_call(f, span, Some(base), id, subst, args, ty);
        self.chain_result(f, rt, ty, span);
        // The changed value goes back into the optional.
        if let Some((nv, _)) = f.receiver.take() {
            f.b.get(nv);
            self.coerce(f, inner, bt, span);
            let w = f.b.local(ValType::I32);
            f.b.set(w);
            self.put(f, &p, w, false);
        }
        let then = f.b.close();
        f.b.open();
        self.put(f, &p, o, false);
        self.zero(f, ty);
        let els = f.b.close();
        f.b.emit(Instr::If(self.repr(ty).block(), then, els));
        self.end_place(f, &p);
        ty
    }

    /// A call of a function or method (also a property read, with no
    /// arguments). `receiver` is the expression before the dot; a method
    /// called without one works on `self`.
    #[allow(clippy::too_many_arguments)]
    fn fn_call(
        &mut self,
        f: &mut Fx<'a>,
        span: Span,
        receiver: Option<&'a Expr>,
        id: DeclId,
        subst: Vec<(DeclId, TyId)>,
        args: &'a [Arg],
        ty: TyId,
    ) -> TyId {
        let trailing = f.trailing.take();
        let mut id = id;
        let mut info = self.env.fn_info(id).cloned().expect("resolved function");
        // A message to a service in another module goes through a gate.
        if info.message && f.owner != info.owner {
            return self.message_call(f, span, receiver, id, args, ty);
        }
        let mut subst: HashMap<DeclId, TyId> = subst
            .into_iter()
            .map(|(k, v)| (k, self.concrete(v, &f.subst)))
            .collect();
        // A protocol method: on a known type, call that type's own method
        // (or the protocol's default made for it); on a protocol value,
        // go through the dispatcher.
        let mut over = None;
        let mut dynamic = false;
        if info
            .owner
            .is_some_and(|o| self.kind_of(o) == Some(Kind::Protocol))
            && !info.is_static
        {
            let rt = match (receiver, f.receiver) {
                (Some(_), Some((_, t))) => Some(t),
                (Some(r), None) => Some(self.type_at(f, r.span)),
                (None, _) => f.self_var.map(|v| v.ty),
            };
            match rt {
                Some(rt) if self.is_protocol(rt) => dynamic = true,
                Some(rt) => match self.find_impl(rt, &info.name) {
                    Some((impl_id, impl_subst)) => {
                        id = impl_id;
                        info = self.env.fn_info(id).cloned().expect("method");
                        subst = impl_subst;
                    }
                    None => over = Some(rt),
                },
                None => {}
            }
        }
        let ret = self.concrete(info.ret, &subst);
        let self_ty = over.or_else(|| self.self_ty(&info, &subst));
        // `Punkt.origo()`: the receiver is the type, nothing to evaluate.
        let receiver = receiver.filter(|_| self_ty.is_some());
        let mut place = None;
        let mut args_done = false;
        // `a?.m()` with a method that changes the value: `chained_call`
        // unwrapped it, and takes the new value back after the call (D161).
        let mut chained_mut = false;
        match self_ty {
            None => {}
            Some(_) if info.mutating && f.receiver.is_some() => {
                if let Some((v, _)) = f.receiver.take() {
                    f.b.get(v);
                }
                chained_mut = true;
            }
            Some(_) if info.mutating => {
                // The arguments of a method that changes an array element
                // run before the element's place is found (D115): they may
                // grow or free the array.
                let early = match receiver {
                    Some(r) if !args.is_empty() && self.writes_element(f, r) => {
                        let owned = self.pre_place(f, r);
                        self.hold_args = true;
                        f.trailing = trailing;
                        let held = self.arguments(f, &info.params, info.file, &subst, args, None);
                        Some((r, owned, held))
                    }
                    _ => None,
                };
                let found = self.place(f, receiver);
                if let Some((r, owned, _)) = &early {
                    self.end_pre(f, r, owned);
                }
                let Some(p) = found else {
                    self.not_yet(f, span);
                    self.zero(f, ty);
                    return ty;
                };
                self.take(f, &p);
                place = Some(p);
                if let Some((_, _, held)) = early {
                    for h in held {
                        Self::unhold(f, h);
                    }
                    args_done = true;
                }
            }
            Some(st) => match receiver {
                // Already evaluated and unwrapped by `chained_call`.
                Some(_) if f.receiver.is_some() => {
                    if let Some((v, _)) = f.receiver.take() {
                        f.b.get(v);
                    }
                }
                Some(r) => {
                    let t = self.expr(f, r);
                    self.coerce(f, t, st, r.span);
                }
                None => match f.self_var {
                    Some(v) => self.read_var(f, v),
                    None => self.not_yet(f, span),
                },
            },
        }
        // Builtins take `self` owned; Varde methods borrow it.
        // While an argument may throw, the receiver waits in a local the
        // error path releases (`lead`).
        let args_throw = args.iter().any(|a| self.may_throw(f, &a.value));
        let ptr_self = self_ty.is_some_and(|st| self.repr(st) == Repr::Ptr) && !info.mutating;
        let mut lead = None;
        // A method that changes a field's value (`c.items.append(try f())`):
        // while an argument may throw, the error path releases the instance
        // the place holds, and the copy `take` made of the field.
        let temps_mark = f.temps.len();
        let mut_hold = info.mutating && args_throw && !args_done && place.is_some();
        if mut_hold && let Some(p) = &place {
            if let Place::Field {
                parent,
                owned: true,
                ..
            } = p
            {
                f.temps.push(*parent);
            }
            if Self::take_copies(p) && self_ty.is_some_and(|st| self.repr(st) == Repr::Ptr) {
                let s = f.b.local(ValType::I32);
                f.b.set(s);
                f.temps.push(s);
                lead = Some(s);
            }
        }
        let borrowed = match self_ty {
            Some(_) if (!info.builtin || dynamic) && ptr_self => {
                let s = f.b.local(ValType::I32);
                if args_throw {
                    f.b.set(s);
                    f.temps.push(s);
                    lead = Some(s);
                } else {
                    f.b.tee(s);
                }
                Some(s)
            }
            Some(_) if ptr_self && args_throw => {
                // A library method takes `self` owned: held, then handed on.
                let s = f.b.local(ValType::I32);
                f.b.set(s);
                f.temps.push(s);
                lead = Some(s);
                None
            }
            _ => None,
        };
        if !args_done {
            f.trailing = trailing;
            self.arguments(f, &info.params, info.file, &subst, args, lead);
        }
        if mut_hold {
            f.temps.truncate(temps_mark);
        }
        // A built-in array method that mutates a field of a class instance
        // (`self.items.leggTil(x)`): `take` copied the field's reference, so
        // the block has two owners and `arr_reserve` would copy the whole
        // array on every call. The arguments are evaluated now, and the
        // built-in runs no Varde code, so the field gives up its reference
        // here and the result is stored back raw below. The field ends up as
        // before: the method applied to the value taken. (V10.3.1, stage0
        // probe `stage0_class_field_append_is_amortized`.)
        let steal = info.builtin
            && !dynamic
            && matches!(info.name.as_str(), "leggTil" | "fjernSiste" | "fjernAlle")
            && self_ty.is_some_and(|st| self.arr_elem(st).is_some())
            && matches!(
                &place,
                Some(Place::Field { unique: false, slot, .. })
                    if !slot.weak && slot.repr == Repr::Ptr
            );
        if steal && let Some(Place::Field { parent, slot, .. }) = &place {
            f.b.get(*parent);
            f.b.load(Mem::I32, slot.offset);
            f.b.call(self.rt.release);
        }
        if dynamic {
            let fid = self.dispatcher(id);
            f.b.call(fid);
        } else if info.builtin {
            let owner = info.owner.map(|o| self.env.name_of(o)).unwrap_or_default();
            self.builtin(
                f,
                &owner,
                &info.name,
                self_ty,
                ret,
                &info.params,
                &subst,
                span,
            );
        } else {
            let fid = self.instance_as(id, subst, over);
            f.b.call(fid);
        }
        if let Some(p) = place {
            let st = self.place_ty(&p);
            if let Some(vt) = self.repr(st).val() {
                let v = f.b.local(vt);
                f.b.set(v);
                if steal {
                    self.put_raw(f, &p, v);
                } else {
                    self.put(f, &p, v, false);
                }
            }
            self.end_place(f, &p);
        }
        if chained_mut
            && let Some(st) = self_ty
            && let Some(vt) = self.repr(st).val()
        {
            let v = f.b.local(vt);
            f.b.set(v);
            f.receiver = Some((v, st));
        }
        if let Some(s) = borrowed {
            f.b.get(s);
            f.b.call(self.rt.release);
        }
        // An async function only makes its task here; its error comes out
        // of the `await`.
        if Self::is_async_fn(&info) || (info.builtin && info.is_async) {
            return self.task_ty(ret);
        }
        if info.throws {
            self.check_error(f);
        }
        if ret == Types::NEVER {
            f.b.trap();
        }
        ret
    }

    /// After a call that may throw: if the error register is set, send
    /// the error to the innermost handler.
    fn check_error(&mut self, f: &mut Fx<'a>) {
        f.b.global_get(self.err);
        f.b.open();
        self.propagate(f);
        let then = f.b.close();
        f.b.emit(Instr::If(BlockType::Empty, then, vec![]));
    }

    /// Whether evaluating `e` may throw here (see `has_try`).
    fn may_throw(&self, f: &Fx<'a>, e: &Expr) -> bool {
        has_try(e, f.try_depth > 0)
    }

    /// On an error path: releases the temporaries held from `from` up.
    fn release_temps(&mut self, f: &mut Fx<'a>, from: usize) {
        let temps: Vec<u32> = f.temps[from..].to_vec();
        for t in temps.into_iter().rev() {
            f.b.get(t);
            f.b.call(self.rt.release);
        }
    }

    /// Puts the owned value on the stack into a new local. With `track`,
    /// a pointer is released by the error path until the caller does a
    /// `f.temps.truncate(mark)` (the value has moved on by then).
    fn stash(&mut self, f: &mut Fx<'a>, repr: Repr, track: bool) -> Option<u32> {
        let vt = repr.val()?;
        let l = f.b.local(vt);
        f.b.set(l);
        if track && repr == Repr::Ptr {
            f.temps.push(l);
        }
        Some(l)
    }

    /// Moves the owned value on the stack (of type `ty`) into a local an
    /// error path will release, if `later` may throw (contains `try`).
    /// Returns the local to `unhold` when the value is used.
    fn hold(&mut self, f: &mut Fx<'a>, ty: TyId, later: bool) -> Option<u32> {
        let repr = self.repr(ty);
        if !later || repr == Repr::Void {
            return None;
        }
        let l = f.b.local(repr.val().unwrap_or(ValType::I32));
        f.b.set(l);
        if repr == Repr::Ptr {
            f.temps.push(l);
        }
        Some(l)
    }

    /// Puts a held value back on the stack; nobody else releases it now.
    fn unhold(f: &mut Fx<'a>, held: Option<u32>) {
        if let Some(l) = held {
            if let Some(i) = f.temps.iter().rposition(|t| *t == l) {
                f.temps.remove(i);
            }
            f.b.get(l);
        }
    }

    /// Sends the error in the register on: to a `do`/`try?`, a trap for
    /// `try!`, or out of the function (with a zero result).
    fn propagate(&mut self, f: &mut Fx<'a>) {
        match f.handlers.last().copied() {
            Some(Handler::Trap) => f.b.trap(),
            Some(Handler::Jump {
                label,
                depth,
                temps,
            }) => {
                self.release_temps(f, temps);
                for d in (depth..f.scopes.len()).rev() {
                    self.cleanup_scope(f, d);
                }
                f.b.br(label);
            }
            None if f.async_ctx.is_some() => {
                // The error ends the task.
                self.release_temps(f, 0);
                for depth in (0..f.scopes.len()).rev() {
                    self.cleanup_scope(f, depth);
                }
                self.async_exit(f, Repr::Void, true, None);
            }
            None => {
                self.release_temps(f, 0);
                let ret = f.ret;
                self.zero(f, ret);
                let repr = self.repr(ret);
                self.return_from(f, repr);
            }
        }
    }

    fn error_type(&mut self) -> TyId {
        match self.env.known.get("Error") {
            Some(e) => self.env.types.intern(Ty::Named(*e, vec![])),
            None => Types::ERROR,
        }
    }

    /// `do { ... } catch pattern { ... } catch { ... }`.
    fn do_expr(
        &mut self,
        f: &mut Fx<'a>,
        body: &'a Block,
        catches: &'a [(Option<Pattern>, Block)],
        ty: TyId,
    ) -> TyId {
        let repr = self.repr(ty);
        let want = (repr != Repr::Void).then_some(ty);
        // In an async function the body or a `catch` can be resumed into.
        let body_range = self.awaits_in_block(f, body);
        let catch_ranges: Vec<Option<(u32, u32)>> = catches
            .iter()
            .map(|(_, b)| self.awaits_in_block(f, b))
            .collect();
        let awaits = body_range.is_some() || catch_ranges.iter().any(Option::is_some);
        if awaits && want.is_some() {
            self.not_yet(f, body.span);
        }
        let end = f.b.open();
        let caught = f.b.open();
        // The body runs when running normally or resuming inside it.
        let body_guard = if awaits && let Some(state) = f.async_ctx.as_ref().map(|c| c.state) {
            f.b.get(state);
            f.b.op(Op::I32Eqz);
            self.state_in(f, body_range);
            f.b.op(Op::I32Or);
            f.b.open();
            true
        } else {
            false
        };
        f.handlers.push(Handler::Jump {
            label: caught,
            depth: f.scopes.len(),
            temps: f.temps.len(),
        });
        let t = self.block_value(f, body, want);
        f.handlers.pop();
        let mut never = t == Types::NEVER;
        f.b.br(end);
        if body_guard {
            let inner = f.b.close();
            f.b.emit(Instr::If(BlockType::Empty, inner, vec![]));
        }
        f.close_block(BlockType::Empty);
        // Take the error out of the register; it lives in a scope.
        let et = self.error_type();
        let e = f.b.local(ValType::I32);
        let take_guard = self.rewind_guard_start(f, awaits);
        f.b.global_get(self.err);
        f.b.set(e);
        f.b.i32(0);
        f.b.global_set(self.err);
        self.rewind_guard_end(f, take_guard);
        f.scopes.push(Scope::default());
        f.bind(
            "",
            Var {
                local: e,
                ty: et,
                repr: Repr::Ptr,
            },
        );
        let mut all_never = never;
        for (k, (pattern, block)) in catches.iter().enumerate() {
            let next = f.b.open();
            f.scopes.push(Scope::default());
            // Resuming inside a `catch`: only that one runs, without testing.
            if awaits && let Some(state) = f.async_ctx.as_ref().map(|c| c.state) {
                f.b.get(state);
                f.b.open();
                self.state_in(f, catch_ranges[k]);
                f.b.op(Op::I32Eqz);
                f.b.br_if(next);
                let resuming = f.b.close();
                f.b.emit(Instr::If(BlockType::Empty, resuming, vec![]));
            }
            let pattern_guard = self.rewind_guard_start(f, awaits);
            match pattern {
                Some(p) => {
                    self.declare_binds(f, p);
                    self.test(f, p, e, et, next);
                    self.bind(f, p, e, et);
                }
                None => {
                    self.read_var(
                        f,
                        Var {
                            local: e,
                            ty: et,
                            repr: Repr::Ptr,
                        },
                    );
                    let v = f.b.local(ValType::I32);
                    f.b.set(v);
                    f.bind(
                        "feil",
                        Var {
                            local: v,
                            ty: et,
                            repr: Repr::Ptr,
                        },
                    );
                }
            }
            self.rewind_guard_end(f, pattern_guard);
            let t = self.block_value(f, block, want);
            if t == Types::NEVER {
                f.scopes.pop();
            } else {
                all_never = false;
                self.pop_scope(f);
                // Leaving: release the error too.
                self.cleanup_scope(f, f.scopes.len() - 1);
                f.b.br(end);
            }
            f.close_block(BlockType::Empty);
        }
        // No catch matched: throw it on.
        f.b.get(e);
        f.b.global_set(self.err);
        f.scopes.pop();
        self.propagate(f);
        f.close_block(repr.block());
        never = all_never;
        if never {
            // Validation cannot see that no path gets here.
            f.b.trap();
            Types::NEVER
        } else {
            want.unwrap_or(Types::VOID)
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
        lead: Option<u32>,
    ) -> Vec<Option<u32>> {
        let keep = std::mem::take(&mut self.hold_args);
        let names: Vec<&str> = params.iter().map(|p| p.name.as_str()).collect();
        let trailing = f.trailing.take();
        let last = params.len().saturating_sub(1);
        let given = match_args(&names, args);
        // Values already computed wait in locals while a later argument
        // may throw, so the error path can release them.
        let throws_after: Vec<bool> = (0..given.len())
            .map(|j| {
                given[j + 1..]
                    .iter()
                    .flatten()
                    .any(|a| self.may_throw(f, &a.value))
            })
            .collect();
        let mut held = Vec::new();
        for (j, (p, arg)) in params.iter().zip(given).enumerate() {
            let pty = self.concrete(p.ty, subst);
            if let Some(c) = trailing.filter(|_| j == last && arg.is_none()) {
                self.closure(f, c, pty);
                let h = self.hold(
                    f,
                    pty,
                    keep || throws_after[j] || lead.is_some() || held.iter().any(Option::is_some),
                );
                held.push(h);
                continue;
            }
            let t = match (arg, p.default) {
                (Some(a), _) => self.expr(f, &a.value),
                (None, Some(d)) => self.foreign(f, file, subst.clone(), d),
                (None, None) => {
                    self.zero(f, pty);
                    pty
                }
            };
            self.coerce(
                f,
                t,
                pty,
                arg.map_or(Span { start: 0, end: 0 }, |a| a.value.span),
            );
            // Once one value is held, the later ones are held too, so the
            // stack order of the arguments survives.
            let h = self.hold(
                f,
                pty,
                keep || throws_after[j] || lead.is_some() || held.iter().any(Option::is_some),
            );
            held.push(h);
        }
        if keep {
            return held;
        }
        // The receiver goes back first, then the arguments in order.
        if let Some(l) = lead {
            Self::unhold(f, Some(l));
        }
        for h in held {
            Self::unhold(f, h);
        }
        Vec::new()
    }

    /// A library function the compiler implements. `self` (if any) and
    /// the arguments are on the stack, owned; it leaves the result.
    #[allow(clippy::too_many_arguments)]
    fn builtin(
        &mut self,
        f: &mut Fx<'a>,
        owner: &str,
        name: &str,
        self_ty: Option<TyId>,
        ret: TyId,
        params: &[ParamInfo<'a>],
        subst: &HashMap<DeclId, TyId>,
        span: Span,
    ) {
        // Consumes the string on the stack after `use_it` has borrowed it.
        let with_str = |this: &mut Self, f: &mut Fx<'a>, use_it: &dyn Fn(&mut FuncBuilder, u32)| {
            let s = f.b.local(ValType::I32);
            f.b.set(s);
            use_it(&mut f.b, s);
            f.b.get(s);
            f.b.call(this.rt.release);
        };
        match (owner, name) {
            ("", "print") => {
                let print = self.rt.print;
                with_str(self, f, &|b, s| {
                    b.get(s);
                    b.call(print);
                });
            }
            ("String", "antall") => {
                let chars = self.rt.str_chars;
                with_str(self, f, &|b, s| {
                    b.get(s);
                    b.call(chars);
                });
            }
            ("String", "erTom") => with_str(self, f, &|b, s| {
                b.get(s);
                b.load(Mem::I32, varde_rt::layout::STR_LEN);
                b.op(Op::I32Eqz);
            }),
            ("Float", "sqrt") => f.b.op(Op::F64Sqrt),
            ("Float", "somInt") => f.b.op(Op::I64TruncF64S),
            ("Float", "avrundet") => {
                // Halves away from zero: 2.5 -> 3.0, -2.5 -> -3.0.
                let (x, t) = (f.b.local(ValType::F64), f.b.local(ValType::F64));
                f.b.tee(x);
                f.b.op(Op::F64Trunc);
                f.b.tee(t);
                f.b.get(x);
                f.b.get(t);
                f.b.op(Op::F64Sub);
                f.b.op(Op::F64Abs);
                f.b.f64(0.5);
                f.b.op(Op::F64Ge);
                f.b.if_(|b| {
                    b.get(t);
                    b.f64(1.0);
                    b.f64(-1.0);
                    b.get(x);
                    b.f64(0.0);
                    b.op(Op::F64Ge);
                    b.emit(Instr::Select);
                    b.op(Op::F64Add);
                    b.set(t);
                });
                f.b.drop_value();
                f.b.get(t);
            }
            ("Array" | "Dictionary", _) if self.collection_builtin(f, name, self_ty, ret) => {}
            // A `Type` value is its list of fields.
            ("Type", "felter") => {}
            ("Range", "map") => {
                let c = f.b.local(ValType::I32);
                f.b.set(c);
                let r = f.b.local(ValType::I32);
                f.b.set(r);
                let out = self.arr_elem(ret).unwrap_or(Types::ERROR);
                let bound = Types::prim(Prim::Int);
                let fn_ty = self.env.types.func(varde_types::ty::FnTy {
                    params: vec![bound],
                    ret: out,
                    is_async: false,
                    blocking: false,
                    throws: false,
                });
                let (i, end, incl) = self.range_parts(f, r);
                let acc = f.b.local(ValType::I32);
                f.b.i32(0);
                let drop = self.arr_drop(out);
                f.b.i32(drop);
                f.b.call(self.rt.arr_alloc);
                f.b.set(acc);
                let exit = f.b.open();
                let again = f.b.open();
                f.b.get(i);
                f.b.get(end);
                f.b.op(Op::I64GtS);
                f.b.get(incl);
                f.b.op(Op::I32Eqz);
                f.b.get(i);
                f.b.get(end);
                f.b.op(Op::I64Eq);
                f.b.op(Op::I32And);
                f.b.op(Op::I32Or);
                f.b.br_if(exit);
                f.b.get(i);
                self.call_value(f, c, fn_ty);
                let y = f.b.local(self.repr(out).val().unwrap_or(ValType::I32));
                if self.repr(out) != Repr::Void {
                    f.b.set(y);
                }
                self.arr_push(f, acc, y, out);
                f.b.get(incl);
                f.b.get(i);
                f.b.get(end);
                f.b.op(Op::I64Eq);
                f.b.op(Op::I32And);
                f.b.br_if(exit);
                f.b.get(i);
                f.b.i64(1);
                f.b.op(Op::I64Add);
                f.b.set(i);
                f.b.br(again);
                f.close_loop();
                f.close_block(BlockType::Empty);
                for l in [r, c] {
                    f.b.get(l);
                    f.b.call(self.rt.release);
                }
                f.b.get(acc);
            }
            ("String", "bytes") => {
                let bytes = self.rt.str_bytes;
                with_str(self, f, &|b, s| {
                    b.get(s);
                    b.call(bytes);
                });
            }
            ("String", "fraBytes") => {
                let a = f.b.local(ValType::I32);
                f.b.set(a);
                let s = f.b.local(ValType::I32);
                f.b.get(a);
                f.b.call(self.rt.bytes_pack);
                f.b.set(s);
                f.b.get(s);
                f.b.call(self.rt.utf8_valid);
                f.b.if_else(
                    BlockType::Value(ValType::I32),
                    |b| b.get(s),
                    |b| {
                        b.get(s);
                        b.call(self.rt.release);
                        b.i32(0);
                    },
                );
                f.b.get(a);
                f.b.call(self.rt.release);
            }
            ("String", "store" | "små") => {
                let case = self.rt.str_case;
                let upper = i32::from(name == "store");
                with_str(self, f, &|b, s| {
                    b.get(s);
                    b.i32(upper);
                    b.call(case);
                });
            }
            ("String", "inneholder" | "starterMed" | "splitt") => {
                let arg = f.b.local(ValType::I32);
                f.b.set(arg);
                let (find, starts, split) =
                    (self.rt.str_find, self.rt.str_starts, self.rt.str_split);
                with_str(self, f, &|b, s| {
                    b.get(s);
                    b.get(arg);
                    match name {
                        "inneholder" => {
                            b.i32(0);
                            b.call(find);
                            b.i32(0);
                            b.op(Op::I32GeS);
                        }
                        "starterMed" => {
                            b.i32(0);
                            b.call(starts);
                        }
                        _ => b.call(split),
                    }
                });
                f.b.get(arg);
                f.b.call(self.rt.release);
            }
            ("String", "gjentatt") => {
                let n = f.b.local(ValType::I64);
                f.b.set(n);
                let repeat = self.rt.str_repeat;
                with_str(self, f, &|b, s| {
                    b.get(s);
                    b.get(n);
                    b.call(repeat);
                });
            }
            ("Char", "siffer") => {
                let c = f.b.local(ValType::I32);
                f.b.i32(0x30);
                f.b.op(Op::I32Sub);
                f.b.tee(c);
                f.b.i32(9);
                f.b.op(Op::I32LeU);
                f.b.open();
                f.b.get(c);
                f.b.op(Op::I64ExtendI32U);
                self.box_scalar(f, Repr::I64);
                let then = f.b.close();
                f.b.open();
                f.b.i32(0);
                let els = f.b.close();
                f.b.emit(Instr::If(BlockType::Value(ValType::I32), then, els));
            }
            ("Int", "fra") => self.parse_number(f, Types::prim(Prim::Int), ret),
            ("Int" | "UInt32", "omsluttPluss" | "omsluttGange") => {
                f.b.op(if name == "omsluttPluss" {
                    Op::I64Add
                } else {
                    Op::I64Mul
                });
                self.wrap_range(f, ret);
            }
            ("Int", "somFloat") => f.b.op(Op::F64ConvertI64S),
            ("Int", "absolutt") => {
                // 0 - x for negative x, which traps for Int.min.
                let x = f.b.local(ValType::I64);
                f.b.tee(x);
                f.b.i64(0);
                f.b.op(Op::I64LtS);
                f.b.open();
                f.b.i64(0);
                f.b.get(x);
                f.b.call(self.rt.sub_ovf);
                let then = f.b.close();
                f.b.open();
                f.b.get(x);
                let els = f.b.close();
                f.b.emit(Instr::If(BlockType::Value(ValType::I64), then, els));
            }
            ("", "spawn") => self.spawn_builtin(f),
            _ if self.host_builtin(f, owner, name, ret) => {}
            _ => {
                self.not_yet(f, span);
                for p in params.iter().rev() {
                    let t = self.concrete(p.ty, subst);
                    self.discard(f, t);
                }
                if let Some(st) = self_ty {
                    self.discard(f, st);
                }
            }
        }
    }
}

/// The key of an expression in `Lowerer::pre`: its address, stable while
/// the AST is borrowed.
fn key(e: &Expr) -> usize {
    e as *const Expr as usize
}
