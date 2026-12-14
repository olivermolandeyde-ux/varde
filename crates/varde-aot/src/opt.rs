// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! The optimiser between lowering and the backends (V11 performance, P2).
//!
//! The Varde compiler emits a lot of structure a machine does not need: a
//! checked add is a call of a four-line helper, a `while` loop is a chain of
//! blocks that only jump to the next one, every constant travels through a
//! copy, and the overflow guard of `3 * n` still tests whether `3` is `-1`.
//! None of that is wrong, but together it keeps the generated code several times
//! slower than the same algorithm in Rust. These passes work on the shared IR,
//! so both backends gain, and each of them is local enough to check by reading:
//!
//! - `inline`: a small function that calls nothing is copied into its callers;
//! - `fold`: constants and copies are propagated, operations on constants are
//!   computed, and a branch on a constant becomes a jump;
//! - `thread` and `merge`: empty blocks are jumped over, a block with one
//!   predecessor is joined to it, unreachable blocks are dropped;
//! - `layout`: blocks are ordered so the likely successor follows, with the
//!   trap blocks last.
//!
//! A register is not in SSA form (a local has several definitions), so facts
//! about a register hold everywhere only when it has exactly one definition;
//! inside a block they are tracked up to the next redefinition. Block
//! parameters and function parameters count as unknown.

use alloc::vec;
use alloc::vec::Vec;

use crate::dce;
use crate::{Block, BlockId, Const, Function, Inst, Op, Program, Reg, Terminator};

/// Largest callee, in instructions, that is copied into a caller.
const INLINE_INSTS: usize = 40;
/// Most blocks of such a callee.
const INLINE_BLOCKS: usize = 12;
/// A caller stops growing by inlining past this many instructions.
const CALLER_LIMIT: usize = 6000;
/// Rounds of inlining over the program: a function that became a leaf by
/// inlining can itself be inlined in the next round.
const INLINE_ROUNDS: usize = 3;
/// Largest self-recursive function that gets one copy of itself inlined.
const SELF_INLINE_INSTS: usize = 24;
/// Rounds of the local passes on one function.
const LOCAL_ROUNDS: usize = 8;

/// What the optimised code is for. The machine-specific operations of
/// `Target::X86_64` (below) are produced only for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Portable,
    X86_64,
    /// `X86_64` for a module that keeps its memory typed: nothing written as a
    /// float is read back as an integer, or the other way round, without a
    /// call or a block copy in between, so a float store cannot change a
    /// remembered integer load and the reverse. True of the modules the Varde
    /// compiler makes (every field, element and header word has one type for
    /// as long as the block lives), not of WebAssembly in general.
    X86_64Typed,
}

impl Target {
    /// Whether the x86-64-only operations may be used.
    pub fn x86(self) -> bool {
        matches!(self, Target::X86_64 | Target::X86_64Typed)
    }
}

/// Internal numeric opcodes, outside WebAssembly's range: whether the signed
/// `i64` addition, subtraction or multiplication of the two operands overflows
/// (an `i32` flag). The x86-64 backend turns the test and the branch on it into
/// `add`/`sub`/`imul` and `jo`.
pub const I64_ADD_OVERFLOWS: u8 = 0xF0;
pub const I64_SUB_OVERFLOWS: u8 = 0xF1;
pub const I64_MUL_OVERFLOWS: u8 = 0xF2;
/// The high 64 bits of the signed 128-bit product of two `i64` (x86-64 only):
/// division by a constant is a multiplication by a "magic" number and shifts.
pub const I64_MULH_S: u8 = 0xF3;

/// Optimises every function of the program.
pub fn optimize(program: &mut Program, target: Target) {
    crate::rc::cancel_pairs(program);
    if target.x86() {
        for f in &mut program.functions {
            recognise_checked(f);
        }
    }
    // Shrink every function first: a helper that checked its arithmetic by hand
    // is a leaf of a dozen instructions once its guards are recognised, and only
    // then small enough to copy into its callers.
    for f in &mut program.functions {
        optimize_function(f, target);
    }
    for _ in 0..INLINE_ROUNDS {
        if !inline(program) {
            break;
        }
    }
    for f in &mut program.functions {
        optimize_function(f, target);
    }
    // The fast paths of the bigger helpers (release, array stores) go in last,
    // from the bodies as they now are, in one pass: the slow side of each copy
    // still calls the helper, and that call is not inlined again.
    if inline_fast_paths(program) {
        for f in &mut program.functions {
            optimize_function(f, target);
        }
    }
    if target.x86() {
        for f in &mut program.functions {
            if inline_self(f) {
                optimize_function(f, target);
            }
        }
    }
}

/// The local passes, repeated until nothing changes.
pub fn optimize_function(f: &mut Function, target: Target) {
    for _ in 0..LOCAL_ROUNDS {
        let mut changed = strength(f);
        changed |= drop_dead_divisions(f);
        if target == Target::X86_64Typed {
            changed |= drop_dead_loads(f);
        }
        changed |= fold(f);
        changed |= crate::cse::run(f, target == Target::X86_64Typed);
        changed |= invert_compares(f);
        changed |= simplify_bools(f);
        if target.x86() {
            changed |= recognise_inline(f);
            changed |= recognise_mul_branches(f);
            changed |= pair_flags(f);
        }
        changed |= thread(f);
        changed |= merge(f);
        if dce_changed(f) {
            changed = true;
        }
        if !changed {
            break;
        }
    }
    // Last, so that the recognisers of checked multiplication above still see
    // the plain division they look for.
    if target.x86() && magic_divisions(f) {
        dce_changed(f);
    }
    layout(f);
}

fn dce_changed(f: &mut Function) -> bool {
    let before: usize = f
        .blocks
        .iter()
        .map(|b| b.insts.len() + b.params.len())
        .sum();
    dce::eliminate(&mut f.blocks);
    let after: usize = f
        .blocks
        .iter()
        .map(|b| b.insts.len() + b.params.len())
        .sum();
    before != after
}

// ---------------------------------------------------------------------------
// Walking registers and edges.

fn term_regs(term: &Terminator) -> Vec<Reg> {
    match term {
        Terminator::Fall(_) | Terminator::Unreachable => Vec::new(),
        Terminator::Br { args, .. } | Terminator::Return(args) => args.clone(),
        Terminator::BrIf { cond, args, .. } => {
            let mut v = vec![*cond];
            v.extend(args);
            v
        }
        Terminator::BrTable { index, args, .. } => {
            let mut v = vec![*index];
            v.extend(args);
            v
        }
    }
}

pub(crate) fn successors(term: &Terminator) -> Vec<BlockId> {
    match term {
        Terminator::Fall(t) => vec![*t],
        Terminator::Br { target, .. } => vec![*target],
        Terminator::BrIf { target, other, .. } => vec![*target, *other],
        Terminator::BrTable {
            targets, default, ..
        } => {
            let mut v = targets.clone();
            v.push(*default);
            v
        }
        Terminator::Return(_) | Terminator::Unreachable => Vec::new(),
    }
}

/// Applies `f` to every block id the terminator names.
fn map_targets(term: &mut Terminator, mut f: impl FnMut(BlockId) -> BlockId) {
    match term {
        Terminator::Fall(t) => *t = f(*t),
        Terminator::Br { target, .. } => *target = f(*target),
        Terminator::BrIf { target, other, .. } => {
            *target = f(*target);
            *other = f(*other);
        }
        Terminator::BrTable {
            targets, default, ..
        } => {
            for t in targets.iter_mut() {
                *t = f(*t);
            }
            *default = f(*default);
        }
        Terminator::Return(_) | Terminator::Unreachable => {}
    }
}

/// Applies `f` to every register the terminator reads.
fn map_term_regs(term: &mut Terminator, mut f: impl FnMut(Reg) -> Reg) {
    match term {
        Terminator::Fall(_) | Terminator::Unreachable => {}
        Terminator::Br { args, .. } | Terminator::Return(args) => {
            for a in args.iter_mut() {
                *a = f(*a);
            }
        }
        Terminator::BrIf { cond, args, .. } => {
            *cond = f(*cond);
            for a in args.iter_mut() {
                *a = f(*a);
            }
        }
        Terminator::BrTable { index, args, .. } => {
            *index = f(*index);
            for a in args.iter_mut() {
                *a = f(*a);
            }
        }
    }
}

pub(crate) fn register_count(f: &Function) -> usize {
    let mut n = 0;
    let mut see = |r: &Reg| n = n.max(r.index() + 1);
    for b in &f.blocks {
        b.params.iter().for_each(&mut see);
        for i in &b.insts {
            i.src.iter().for_each(&mut see);
            i.dst.iter().for_each(&mut see);
        }
        term_regs(&b.term).iter().for_each(&mut see);
    }
    n
}

// ---------------------------------------------------------------------------
// Constant and copy propagation.

pub(crate) fn eval(op: u8, a: &[Const]) -> Option<Const> {
    use Const::{I32, I64};
    let b = |c: bool| I32(c as i32);
    Some(match (op, a) {
        (0x45, [I32(x)]) => b(*x == 0),
        (0x50, [I64(x)]) => b(*x == 0),
        (I64_MULH_S, [I64(x), I64(y)]) => I64(((i128::from(*x) * i128::from(*y)) >> 64) as i64),
        (0x46..=0x4F, [I32(x), I32(y)]) => {
            let (ux, uy) = (*x as u32, *y as u32);
            b(match op {
                0x46 => x == y,
                0x47 => x != y,
                0x48 => x < y,
                0x49 => ux < uy,
                0x4A => x > y,
                0x4B => ux > uy,
                0x4C => x <= y,
                0x4D => ux <= uy,
                0x4E => x >= y,
                _ => ux >= uy,
            })
        }
        (0x51..=0x5A, [I64(x), I64(y)]) => {
            let (ux, uy) = (*x as u64, *y as u64);
            b(match op {
                0x51 => x == y,
                0x52 => x != y,
                0x53 => x < y,
                0x54 => ux < uy,
                0x55 => x > y,
                0x56 => ux > uy,
                0x57 => x <= y,
                0x58 => ux <= uy,
                0x59 => x >= y,
                _ => ux >= uy,
            })
        }
        (0x67, [I32(x)]) => I32(x.leading_zeros() as i32),
        (0x68, [I32(x)]) => I32(x.trailing_zeros() as i32),
        (0x69, [I32(x)]) => I32(x.count_ones() as i32),
        (0x6A..=0x78, [I32(x), I32(y)]) => {
            let (ux, uy) = (*x as u32, *y as u32);
            I32(match op {
                0x6A => x.wrapping_add(*y),
                0x6B => x.wrapping_sub(*y),
                0x6C => x.wrapping_mul(*y),
                0x6D => {
                    if *y == 0 || (*x == i32::MIN && *y == -1) {
                        return None;
                    }
                    x.wrapping_div(*y)
                }
                0x6E => {
                    if uy == 0 {
                        return None;
                    }
                    (ux / uy) as i32
                }
                0x6F => {
                    if *y == 0 {
                        return None;
                    }
                    x.wrapping_rem(*y)
                }
                0x70 => {
                    if uy == 0 {
                        return None;
                    }
                    (ux % uy) as i32
                }
                0x71 => x & y,
                0x72 => x | y,
                0x73 => x ^ y,
                0x74 => x.wrapping_shl(uy),
                0x75 => x.wrapping_shr(uy),
                0x76 => ux.wrapping_shr(uy) as i32,
                0x77 => ux.rotate_left(uy % 32) as i32,
                _ => ux.rotate_right(uy % 32) as i32,
            })
        }
        (0x79, [I64(x)]) => I64(x.leading_zeros() as i64),
        (0x7A, [I64(x)]) => I64(x.trailing_zeros() as i64),
        (0x7B, [I64(x)]) => I64(x.count_ones() as i64),
        (0x7C..=0x8A, [I64(x), I64(y)]) => {
            let (ux, uy) = (*x as u64, *y as u64);
            I64(match op {
                0x7C => x.wrapping_add(*y),
                0x7D => x.wrapping_sub(*y),
                0x7E => x.wrapping_mul(*y),
                0x7F => {
                    if *y == 0 || (*x == i64::MIN && *y == -1) {
                        return None;
                    }
                    x.wrapping_div(*y)
                }
                0x80 => {
                    if uy == 0 {
                        return None;
                    }
                    (ux / uy) as i64
                }
                0x81 => {
                    if *y == 0 {
                        return None;
                    }
                    x.wrapping_rem(*y)
                }
                0x82 => {
                    if uy == 0 {
                        return None;
                    }
                    (ux % uy) as i64
                }
                0x83 => x & y,
                0x84 => x | y,
                0x85 => x ^ y,
                0x86 => x.wrapping_shl(uy as u32),
                0x87 => x.wrapping_shr(uy as u32),
                0x88 => ux.wrapping_shr(uy as u32) as i64,
                0x89 => ux.rotate_left((uy % 64) as u32) as i64,
                _ => ux.rotate_right((uy % 64) as u32) as i64,
            })
        }
        (0xA7, [I64(x)]) => I32(*x as i32),
        (0xAC, [I32(x)]) => I64(*x as i64),
        (0xAD, [I32(x)]) => I64(*x as u32 as i64),
        (0xC0, [I32(x)]) => I32(*x as i8 as i32),
        (0xC1, [I32(x)]) => I32(*x as i16 as i32),
        (0xC2, [I64(x)]) => I64(*x as i8 as i64),
        (0xC3, [I64(x)]) => I64(*x as i16 as i64),
        (0xC4, [I64(x)]) => I64(*x as i32 as i64),
        _ => return None,
    })
}

fn is_zero(c: &Const) -> bool {
    matches!(c, Const::I32(0) | Const::I64(0))
}

fn is_one(c: &Const) -> bool {
    matches!(c, Const::I32(1) | Const::I64(1))
}

/// What an operation computes when only one operand is known and it is enough:
/// `x & 0` is 0, `x * 0` is 0, and `x + 0`, `x - 0`, `x * 1`, `x | 0`, `x ^ 0`,
/// `x << 0` are `x`.
enum Algebra {
    Zero,
    One,
    Same(usize),
}

fn algebra(op: u8, known: &[Option<Const>]) -> Option<Algebra> {
    let (l, r) = (known.first()?.as_ref(), known.get(1)?.as_ref());
    // Unsigned `x >= 0` is always true and `x < 0` never.
    if r.is_some_and(is_zero) {
        match op {
            0x4F | 0x5A => return Some(Algebra::One),
            0x49 | 0x54 => return Some(Algebra::Zero),
            _ => {}
        }
    }
    let and = matches!(op, 0x71 | 0x83);
    let mul = matches!(op, 0x6C | 0x7E);
    if (and || mul) && (l.is_some_and(is_zero) || r.is_some_and(is_zero)) {
        return Some(Algebra::Zero);
    }
    let right_identity = matches!(op, 0x6A | 0x6B | 0x72 | 0x73 | 0x74..=0x78)
        || matches!(op, 0x7C | 0x7D | 0x84 | 0x85 | 0x86..=0x8A);
    if right_identity && r.is_some_and(is_zero) {
        return Some(Algebra::Same(0));
    }
    if mul && r.is_some_and(is_one) {
        return Some(Algebra::Same(0));
    }
    if matches!(op, 0x6A | 0x72 | 0x73 | 0x7C | 0x84 | 0x85) && l.is_some_and(is_zero) {
        return Some(Algebra::Same(1));
    }
    if mul && l.is_some_and(is_one) {
        return Some(Algebra::Same(1));
    }
    None
}

fn const_inst(c: Const, dst: Reg, ty: varde_wasm::ValType) -> Inst {
    Inst {
        op: Op::Const(c),
        src: Vec::new(),
        dst: vec![dst],
        dst_ty: vec![ty],
    }
}

/// A copy keeps its type, so reading the source instead is always the same value.
fn same_class(inst: &Inst) -> bool {
    inst.dst.len() == 1 && inst.src.len() == 1
}

/// The value a register holds everywhere, when it has exactly one definition
/// and that is a constant (found by propagating through copies and folds).
pub(crate) fn global_constants(f: &Function, regs: usize) -> Vec<Option<Const>> {
    let mut defs = vec![0u32; regs];
    for b in &f.blocks {
        for p in &b.params {
            defs[p.index()] += 2;
        }
        for i in &b.insts {
            for d in &i.dst {
                defs[d.index()] += 1;
            }
        }
    }
    let mut known: Vec<Option<Const>> = vec![None; regs];
    // Constants and what follows from them, to a fixed point. Each round can
    // only add to `known`, so the number of rounds is bounded by the chain length.
    for _ in 0..16 {
        let mut grew = false;
        for b in &f.blocks {
            for i in &b.insts {
                let [d] = i.dst[..] else { continue };
                if defs[d.index()] != 1 || known[d.index()].is_some() {
                    continue;
                }
                let value = match &i.op {
                    Op::Const(c) => Some(*c),
                    Op::Copy => known[i.src[0].index()],
                    Op::Num(op) => {
                        let args: Option<Vec<Const>> =
                            i.src.iter().map(|s| known[s.index()]).collect();
                        args.and_then(|a| eval(*op, &a))
                    }
                    _ => None,
                };
                if let Some(v) = value {
                    known[d.index()] = Some(v);
                    grew = true;
                }
            }
        }
        if !grew {
            break;
        }
    }
    known
}

/// Replaces what is computable by constants and copies, and branches on a known
/// condition by jumps. Returns whether anything changed.
fn fold(f: &mut Function) -> bool {
    let regs = register_count(f);
    let global = global_constants(f, regs);
    let mut local = global.clone();
    let mut changed = false;
    for b in &mut f.blocks {
        let mut touched: Vec<usize> = Vec::new();
        // `d = Copy s` pairs that still hold: neither side has been written
        // since. A later read of `d` reads `s` instead, which leaves the copy
        // dead when that was its last use.
        let mut copies: Vec<(Reg, Reg)> = Vec::new();
        for inst in &mut b.insts {
            for s in inst.src.iter_mut() {
                if let Some((_, from)) = copies.iter().find(|(d, _)| d == s) {
                    *s = *from;
                    changed = true;
                }
            }
            let known: Vec<Option<Const>> = inst.src.iter().map(|s| local[s.index()]).collect();
            let mut result: Option<Const> = None;
            match &inst.op {
                Op::Copy => result = known[0],
                Op::Num(op) => {
                    if known.iter().all(Option::is_some) {
                        let args: Vec<Const> = known.iter().map(|k| k.unwrap()).collect();
                        result = eval(*op, &args);
                    }
                    if result.is_none() {
                        match algebra(*op, &known) {
                            Some(Algebra::Zero) => {
                                result = Some(match inst.dst_ty[0] {
                                    varde_wasm::ValType::I64 => Const::I64(0),
                                    _ => Const::I32(0),
                                });
                            }
                            Some(Algebra::One) => result = Some(Const::I32(1)),
                            Some(Algebra::Same(side)) => {
                                // The other operand is the result.
                                let other = inst.src[side];
                                inst.op = Op::Copy;
                                inst.src = vec![other];
                                changed = true;
                            }
                            None => {}
                        }
                    }
                }
                Op::Select => {
                    if let Some(c) = known[2] {
                        let pick = if is_zero(&c) { 1 } else { 0 };
                        let chosen = inst.src[pick];
                        inst.op = Op::Copy;
                        inst.src = vec![chosen];
                        changed = true;
                        result = local[chosen.index()];
                    }
                }
                _ => {}
            }
            if let Some(c) = result
                && !matches!(inst.op, Op::Const(_))
            {
                *inst = const_inst(c, inst.dst[0], inst.dst_ty[0]);
                changed = true;
            }
            // What the instruction writes is known only if it is a constant.
            let written = match &inst.op {
                Op::Const(c) => Some(*c),
                _ => None,
            };
            for d in &inst.dst {
                let i = d.index();
                touched.push(i);
                if global[i].is_none() {
                    local[i] = written;
                }
                copies.retain(|(a, b)| a != d && b != d);
            }
            if matches!(inst.op, Op::Copy) && inst.dst[0] != inst.src[0] && same_class(inst) {
                copies.push((inst.dst[0], inst.src[0]));
            }
        }
        // Reads in the terminator see the same copies.
        map_term_regs(&mut b.term, |r| {
            match copies.iter().find(|(d, _)| *d == r) {
                Some((_, from)) => {
                    changed = true;
                    *from
                }
                None => r,
            }
        });
        // A branch on a known condition is a jump.
        let new_term = match &b.term {
            Terminator::BrIf {
                cond,
                target,
                args,
                other,
            } => local[cond.index()].map(|c| {
                if is_zero(&c) {
                    Terminator::Fall(*other)
                } else {
                    Terminator::Br {
                        target: *target,
                        args: args.clone(),
                    }
                }
            }),
            Terminator::BrTable {
                index,
                targets,
                default,
                args,
            } => match local[index.index()] {
                Some(Const::I32(i)) => {
                    let t = targets.get(i as u32 as usize).copied().unwrap_or(*default);
                    Some(Terminator::Br {
                        target: t,
                        args: args.clone(),
                    })
                }
                _ => None,
            },
            _ => None,
        };
        if let Some(t) = new_term {
            b.term = t;
            changed = true;
        }
        // Forget what this block learned about registers with several
        // definitions.
        for i in touched {
            local[i] = global[i];
        }
    }
    changed
}

// ---------------------------------------------------------------------------
// Checked arithmetic.

/// The values the recognition runs a function on: around zero, the powers of
/// two and the edges where a 64-bit sum, difference or product starts to wrap.
const PROBES: [i64; 27] = [
    0,
    1,
    -1,
    2,
    -2,
    3,
    -3,
    10,
    -10,
    1 << 31,
    -(1 << 31),
    1 << 32,
    -(1 << 32),
    3_037_000_499,
    3_037_000_500,
    -3_037_000_500,
    i64::MAX,
    i64::MIN,
    i64::MAX - 1,
    i64::MIN + 1,
    i64::MAX / 2,
    i64::MIN / 2,
    1 << 62,
    -(1 << 62),
    (1 << 62) + 1,
    4_611_686_018_427_387_903,
    -4_611_686_018_427_387_905,
];

/// Runs `f` on two `i64` arguments with a tiny interpreter: `Some(Ok(v))` for a
/// result, `Some(Err(()))` for a trap, `None` when the function does something
/// the interpreter does not model (memory, calls, floats), in which case it is
/// not a checked operation.
fn simulate(f: &Function, a: i64, b: i64) -> Option<Result<i64, ()>> {
    let mut regs: Vec<Option<Const>> = vec![None; register_count(f).max(2)];
    let entry = &f.blocks[f.entry as usize];
    if entry.params.len() != 2 {
        return None;
    }
    regs[entry.params[0].index()] = Some(Const::I64(a));
    regs[entry.params[1].index()] = Some(Const::I64(b));
    let mut at = f.entry as usize;
    for _ in 0..400 {
        let block = &f.blocks[at];
        for inst in &block.insts {
            let value = match &inst.op {
                Op::Const(c) => *c,
                Op::Copy => regs[inst.src[0].index()]?,
                Op::Num(op) => {
                    let args: Option<Vec<Const>> =
                        inst.src.iter().map(|s| regs[s.index()]).collect();
                    let args = args?;
                    match eval(*op, &args) {
                        Some(v) => v,
                        // A division that cannot be computed is a trap.
                        None if matches!(op, 0x6D..=0x70 | 0x7F..=0x82) => return Some(Err(())),
                        None => return None,
                    }
                }
                Op::Unreachable => return Some(Err(())),
                _ => return None,
            };
            regs[inst.dst.first()?.index()] = Some(value);
        }
        let go = |target: BlockId, args: &[Reg], regs: &mut Vec<Option<Const>>| {
            let params = &f.blocks[target as usize].params;
            let values: Option<Vec<Const>> = args.iter().map(|r| regs[r.index()]).collect();
            let values = values?;
            for (p, v) in params.iter().zip(values) {
                regs[p.index()] = Some(v);
            }
            Some(target as usize)
        };
        match &block.term {
            Terminator::Return(vals) => {
                let [v] = vals[..] else { return None };
                return match regs[v.index()]? {
                    Const::I64(x) => Some(Ok(x)),
                    _ => None,
                };
            }
            Terminator::Unreachable => return Some(Err(())),
            Terminator::Fall(t) => at = *t as usize,
            Terminator::Br { target, args } => at = go(*target, args, &mut regs)?,
            Terminator::BrIf {
                cond,
                target,
                args,
                other,
            } => {
                let taken = !is_zero(&regs[cond.index()]?);
                at = if taken {
                    go(*target, args, &mut regs)?
                } else {
                    *other as usize
                };
            }
            Terminator::BrTable { .. } => return None,
        }
    }
    None
}

/// A function of two `i64` that returns their sum, difference or product and
/// traps exactly when the result does not fit is replaced by a body that says so
/// in one operation. It is recognised by what it computes, on `PROBES`, not by
/// how it is written, so a change in how the compiler spells the check does not
/// matter, and a helper that computes something else is left alone.
fn recognise_checked(f: &mut Function) {
    if f.ty.params != [varde_wasm::ValType::I64, varde_wasm::ValType::I64]
        || f.ty.results != [varde_wasm::ValType::I64]
    {
        return;
    }
    type Reference = fn(i64, i64) -> Option<i64>;
    let kinds: [(u8, u8, Reference); 3] = [
        (0x7C, I64_ADD_OVERFLOWS, i64::checked_add),
        (0x7D, I64_SUB_OVERFLOWS, i64::checked_sub),
        (0x7E, I64_MUL_OVERFLOWS, i64::checked_mul),
    ];
    for (op, flag_op, reference) in kinds {
        let all_agree = PROBES.iter().all(|a| {
            PROBES
                .iter()
                .all(|b| match (simulate(f, *a, *b), reference(*a, *b)) {
                    (Some(Ok(got)), Some(want)) => got == want,
                    (Some(Err(())), None) => true,
                    _ => false,
                })
        });
        if !all_agree {
            continue;
        }
        let entry = &f.blocks[f.entry as usize];
        let (a, b) = (entry.params[0], entry.params[1]);
        let base = register_count(f) as u32;
        let (value, flag) = (Reg(base), Reg(base + 1));
        let params = entry.params.clone();
        let param_types = entry.param_types.clone();
        let i64t = varde_wasm::ValType::I64;
        f.blocks = vec![
            Block {
                params,
                param_types,
                insts: vec![
                    Inst {
                        op: Op::Num(op),
                        src: vec![a, b],
                        dst: vec![value],
                        dst_ty: vec![i64t],
                    },
                    Inst {
                        op: Op::Num(flag_op),
                        src: vec![a, b],
                        dst: vec![flag],
                        dst_ty: vec![varde_wasm::ValType::I32],
                    },
                ],
                term: Terminator::BrIf {
                    cond: flag,
                    target: 1,
                    args: Vec::new(),
                    other: 2,
                },
            },
            Block {
                params: Vec::new(),
                param_types: Vec::new(),
                insts: vec![Inst {
                    op: Op::Unreachable,
                    src: Vec::new(),
                    dst: Vec::new(),
                    dst_ty: Vec::new(),
                }],
                term: Terminator::Unreachable,
            },
            Block {
                params: Vec::new(),
                param_types: Vec::new(),
                insts: Vec::new(),
                term: Terminator::Return(vec![value]),
            },
        ];
        f.entry = 0;
        return;
    }
}

/// The comparison that is true exactly when `op` is false (integers only: with
/// floats a comparison and its inverse can both be false).
fn inverse_compare(op: u8) -> Option<u8> {
    let (base, offset) = match op {
        0x46..=0x4F => (op - 0x46, 0x46),
        0x51..=0x5A => (op - 0x51, 0x51),
        _ => return None,
    };
    // eq ne lt_s lt_u gt_s gt_u le_s le_u ge_s ge_u
    const INVERSE: [u8; 10] = [1, 0, 8, 9, 6, 7, 4, 5, 2, 3];
    Some(offset + INVERSE[base as usize])
}

/// `x & 1` where `x` is the result of a comparison (so 0 or 1) is `x`.
fn simplify_bools(f: &mut Function) -> bool {
    let regs = register_count(f);
    let defs = definition_counts(f, regs);
    let global = global_constants(f, regs);
    let mut boolean = vec![false; regs];
    for b in &f.blocks {
        for i in &b.insts {
            if let (Op::Num(op), [d]) = (&i.op, &i.dst[..])
                && ((0x45..=0x66).contains(op) || (0xF0..=0xF2).contains(op))
                && defs[d.index()] == 1
            {
                boolean[d.index()] = true;
            }
        }
    }
    let mut changed = false;
    for b in &mut f.blocks {
        for i in &mut b.insts {
            let (Op::Num(0x71), [x, y]) = (&i.op, &i.src[..]) else {
                continue;
            };
            let one = |r: &Reg| global[r.index()] == Some(Const::I32(1));
            let keep = if one(y) && boolean[x.index()] {
                Some(*x)
            } else if one(x) && boolean[y.index()] {
                Some(*y)
            } else {
                None
            };
            if let Some(k) = keep {
                i.op = Op::Copy;
                i.src = vec![k];
                changed = true;
            }
        }
    }
    changed
}

/// `eqz(a < b)` becomes `a >= b` when both are in one block and `a` and `b`
/// keep their values in between, so a branch on it is one compare and jump
/// instead of a compare, a boolean and a test.
fn invert_compares(f: &mut Function) -> bool {
    let mut changed = false;
    for b in &mut f.blocks {
        for k in 0..b.insts.len() {
            let (Op::Num(0x45 | 0x50), [t]) = (&b.insts[k].op, &b.insts[k].src[..]) else {
                continue;
            };
            let t = *t;
            let Some(i) = definition_before(&b.insts, k, t) else {
                continue;
            };
            let Op::Num(op) = b.insts[i].op else { continue };
            let Some(inverse) = inverse_compare(op) else {
                continue;
            };
            let srcs = b.insts[i].src.clone();
            if written_between(&b.insts, i, k, &srcs) {
                continue;
            }
            b.insts[k].op = Op::Num(inverse);
            b.insts[k].src = srcs;
            changed = true;
        }
    }
    changed
}

/// What a branch condition says about a register: `(x, true)` when the branch
/// is taken exactly if `x != 0`, `(x, false)` when exactly if `x == 0`.
fn nonzero_test(insts: &[Inst], cond: Reg) -> Option<(Reg, bool)> {
    let at = definition_before(insts, insts.len(), cond)?;
    let inst = &insts[at];
    match (&inst.op, &inst.src[..]) {
        (Op::Num(0x50), [x]) => Some((*x, false)),
        (Op::Num(0x45), [y]) => {
            let (x, positive) = nonzero_test(&insts[..at], *y)?;
            Some((x, !positive))
        }
        _ => None,
    }
}

/// The overflow guard of a checked `i64` multiply the Varde compiler wrote out
/// as branches (it does so when the factors are not constants):
///
/// ```text
/// p = a * b
/// if a != 0 {
///     if a == -1 && b == MIN { trap }
///     if p / a != b { trap }
/// }
/// ```
///
/// is one overflow test of `a` and `b`; the two guard blocks go unreachable.
fn recognise_mul_branches(f: &mut Function) -> bool {
    let is_trap = |blocks: &[Block], t: BlockId| {
        matches!(blocks[t as usize].term, Terminator::Unreachable)
            && blocks[t as usize]
                .insts
                .iter()
                .all(|i| matches!(i.op, Op::Unreachable))
    };
    let regs = register_count(f);
    let global = global_constants(f, regs);
    let defs = definition_counts(f, regs);
    let mut preds = vec![0u32; f.blocks.len()];
    for b in &f.blocks {
        for t in successors(&b.term) {
            preds[t as usize] += 1;
        }
    }
    for x in 0..f.blocks.len() {
        let Terminator::BrIf {
            cond,
            target,
            args,
            other,
        } = f.blocks[x].term.clone()
        else {
            continue;
        };
        if !args.is_empty() {
            continue;
        }
        let Some((a, nonzero)) = nonzero_test(&f.blocks[x].insts, cond) else {
            continue;
        };
        let (check, join) = if nonzero {
            (target, other)
        } else {
            (other, target)
        };
        let c1 = check as usize;
        // The first guard block: `a == -1 && b == MIN`, then a branch to a trap.
        let first = &f.blocks[c1];
        if preds[c1] != 1 {
            continue;
        }
        let Terminator::BrIf {
            cond: both,
            target: trap1,
            args: no_args1,
            other: second,
        } = first.term.clone()
        else {
            continue;
        };
        if !no_args1.is_empty() || !is_trap(&f.blocks, trap1) || preds[second as usize] != 1 {
            continue;
        }
        // Its instructions: a == -1, b == MIN, and.
        let mut b_reg = None;
        let mut shape_ok = true;
        let mut eq_a = false;
        let mut eq_min = false;
        let mut and_ok = false;
        for i in &first.insts {
            match (&i.op, &i.src[..]) {
                (Op::Const(_), []) => {}
                (Op::Num(0x51), [p, q]) => {
                    if *p == a && global[q.index()] == Some(Const::I64(-1)) {
                        eq_a = true;
                    } else if global[q.index()] == Some(Const::I64(i64::MIN)) {
                        b_reg = Some(*p);
                        eq_min = true;
                    } else {
                        shape_ok = false;
                    }
                }
                (Op::Num(0x71), [p, q]) => {
                    and_ok = both == i.dst[0] && p != q;
                }
                _ => shape_ok = false,
            }
        }
        let Some(b) = b_reg else { continue };
        if !(shape_ok && eq_a && eq_min && and_ok) {
            continue;
        }
        // The second guard block: `p / a != b`, then a branch to a trap, else on.
        let s = second as usize;
        let Terminator::BrIf {
            cond: differs,
            target: trap2,
            args: no_args2,
            other: after,
        } = f.blocks[s].term.clone()
        else {
            continue;
        };
        if !no_args2.is_empty() || !is_trap(&f.blocks, trap2) || after != join {
            continue;
        }
        let blk = &f.blocks[s];
        let Some(div) = blk.insts.iter().position(|i| matches!(i.op, Op::Num(0x7F))) else {
            continue;
        };
        let (p, q) = (blk.insts[div].src[0], blk.insts[div].src[1]);
        let quotient = blk.insts[div].dst[0];
        let ne_ok = blk.insts.iter().any(|i| {
            matches!(i.op, Op::Num(0x52)) && i.src == [quotient, b] && i.dst[0] == differs
        });
        if q != a || !ne_ok || blk.insts.len() > 3 {
            continue;
        }
        // `p = a * b` is in the branching block, and nothing rewrites `a`, `b` or
        // `p` between it and the end of that block.
        let insts = &f.blocks[x].insts;
        let Some(mul) = insts
            .iter()
            .rposition(|i| matches!(i.op, Op::Num(0x7E)) && i.dst == [p])
        else {
            continue;
        };
        let operands_ok = (insts[mul].src == [a, b] || insts[mul].src == [b, a])
            && !written_between(insts, mul, insts.len(), &[a, b, p])
            && defs[p.index()] >= 1;
        if !operands_ok {
            continue;
        }
        let flag = Reg(register_count(f) as u32);
        f.blocks[x].insts.push(Inst {
            op: Op::Num(I64_MUL_OVERFLOWS),
            src: vec![a, b],
            dst: vec![flag],
            dst_ty: vec![varde_wasm::ValType::I32],
        });
        f.blocks[x].term = Terminator::BrIf {
            cond: flag,
            target: trap2,
            args: Vec::new(),
            other: join,
        };
        return true;
    }
    false
}

/// Moves an overflow test directly behind the add or subtract it tests, so the
/// backend can read the processor's overflow flag after that one instruction
/// instead of computing the sum a second time.
fn pair_flags(f: &mut Function) -> bool {
    let regs = register_count(f);
    let defs = definition_counts(f, regs);
    let mut changed = false;
    for b in &mut f.blocks {
        let mut i = 0;
        while i < b.insts.len() {
            let wanted = match b.insts[i].op {
                Op::Num(I64_ADD_OVERFLOWS) => 0x7C,
                Op::Num(I64_SUB_OVERFLOWS) => 0x7D,
                _ => 0,
            };
            if wanted != 0 && defs[b.insts[i].dst[0].index()] == 1 {
                let srcs = b.insts[i].src.clone();
                let found = (0..i).rev().find(|&j| {
                    matches!(b.insts[j].op, Op::Num(k) if k == wanted) && b.insts[j].src == srcs
                });
                if let Some(j) = found
                    && j + 1 < i
                    && !written_between(&b.insts, j, i, &srcs)
                    && !written_between(&b.insts, j, i, &b.insts[j].dst)
                {
                    let flag = b.insts.remove(i);
                    b.insts.insert(j + 1, flag);
                    changed = true;
                }
            }
            i += 1;
        }
    }
    changed
}

/// How many times each register is defined (a block parameter counts twice,
/// so it is never "defined once").
fn definition_counts(f: &Function, regs: usize) -> Vec<u32> {
    let mut defs = vec![0u32; regs];
    for b in &f.blocks {
        for p in &b.params {
            defs[p.index()] += 2;
        }
        for i in &b.insts {
            for d in &i.dst {
                defs[d.index()] += 1;
            }
        }
    }
    defs
}

/// Whether any instruction of `insts[from + 1..to]` writes one of `regs`.
fn written_between(insts: &[Inst], from: usize, to: usize, regs: &[Reg]) -> bool {
    insts[from + 1..to]
        .iter()
        .any(|i| i.dst.iter().any(|d| regs.contains(d)))
}

/// The closest instruction before `at` that writes `r`.
fn definition_before(insts: &[Inst], at: usize, r: Reg) -> Option<usize> {
    (0..at).rev().find(|&i| insts[i].dst.contains(&r))
}

/// The overflow tests of checked arithmetic where the Varde compiler wrote them
/// out in place instead of calling the helper (it does so for constant operands):
///
/// - `s = a + b; (a ^ s) & (b ^ s) < 0` and `s = a - b; (a ^ b) & (a ^ s) < 0`
///   become the add and subtract overflow tests of `a` and `b`;
/// - `p = u * v; p / u != v`, with `u` a constant other than 0 and -1, becomes
///   the multiply overflow test (the guards for 0 and -1 were folded away or
///   come before, as branches).
///
/// Only the final comparison is replaced; the instructions it read are left for
/// the dead-store pass, which removes them when nothing else uses them.
fn recognise_inline(f: &mut Function) -> bool {
    let regs = register_count(f);
    let global = global_constants(f, regs);
    let defs = definition_counts(f, regs);
    let single = |r: Reg| defs[r.index()] == 1;
    let mut changed = false;
    for b in &mut f.blocks {
        for ic in 0..b.insts.len() {
            let Op::Num(op) = b.insts[ic].op else {
                continue;
            };
            let [x, y] = b.insts[ic].src[..] else {
                continue;
            };
            let found: Option<(u8, Reg, Reg)> = match op {
                // i64.lt_s (and (xor ..) (xor ..)) 0
                0x53 if global[y.index()] == Some(Const::I64(0)) => (|| {
                    let and = definition_before(&b.insts, ic, x)?;
                    let (Op::Num(0x83), [t1, t2]) = (&b.insts[and].op, &b.insts[and].src[..])
                    else {
                        return None;
                    };
                    if !(single(x) && single(*t1) && single(*t2)) {
                        return None;
                    }
                    let (t1, t2) = (*t1, *t2);
                    let (i1, i2) = (
                        definition_before(&b.insts, and, t1)?,
                        definition_before(&b.insts, and, t2)?,
                    );
                    let (Op::Num(0x85), [p, q]) = (&b.insts[i1].op, &b.insts[i1].src[..]) else {
                        return None;
                    };
                    let (Op::Num(0x85), [u, v]) = (&b.insts[i2].op, &b.insts[i2].src[..]) else {
                        return None;
                    };
                    let (p, q, u, v) = (*p, *q, *u, *v);
                    // The sum or difference both xors have in common.
                    let first = i1.min(i2);
                    for (kind, flag) in [(0x7C, I64_ADD_OVERFLOWS), (0x7D, I64_SUB_OVERFLOWS)] {
                        for s in [p, q, u, v] {
                            let Some(is) = definition_before(&b.insts, first, s) else {
                                continue;
                            };
                            let (Op::Num(k), [a, bb]) = (&b.insts[is].op, &b.insts[is].src[..])
                            else {
                                continue;
                            };
                            if *k != kind {
                                continue;
                            }
                            let (a, bb) = (*a, *bb);
                            let pair = |m: Reg, n: Reg, e: Reg, g: Reg| {
                                (m == e && n == g) || (m == g && n == e)
                            };
                            let shapes_match = if kind == 0x7C {
                                // (a ^ s) & (b ^ s)
                                (pair(p, q, a, s) && pair(u, v, bb, s))
                                    || (pair(p, q, bb, s) && pair(u, v, a, s))
                            } else {
                                // (a ^ b) & (a ^ s)
                                (pair(p, q, a, bb) && pair(u, v, a, s))
                                    || (pair(p, q, a, s) && pair(u, v, a, bb))
                            };
                            if shapes_match && !written_between(&b.insts, is, ic, &[a, bb, s]) {
                                return Some((flag, a, bb));
                            }
                        }
                    }
                    None
                })(),
                // i64.ne (i64.div_s (i64.mul u v) u') v
                0x52 => (|| {
                    let div = definition_before(&b.insts, ic, x)?;
                    let (Op::Num(0x7F), [pr, d]) = (&b.insts[div].op, &b.insts[div].src[..]) else {
                        return None;
                    };
                    let (pr, d) = (*pr, *d);
                    let divisor = global[d.index()]?;
                    let Const::I64(dv) = divisor else { return None };
                    if dv == 0 || dv == -1 {
                        return None;
                    }
                    let mul = definition_before(&b.insts, div, pr)?;
                    let (Op::Num(0x7E), [u, v]) = (&b.insts[mul].op, &b.insts[mul].src[..]) else {
                        return None;
                    };
                    let (u, v) = (*u, *v);
                    // Which operand is the divisor's constant, and which is `y`.
                    let (constant, other) = if global[u.index()] == Some(divisor) && v == y {
                        (u, v)
                    } else if global[v.index()] == Some(divisor) && u == y {
                        (v, u)
                    } else {
                        return None;
                    };
                    (single(pr)
                        && single(x)
                        && !written_between(&b.insts, mul, ic, &[other, constant]))
                    .then_some((I64_MUL_OVERFLOWS, constant, other))
                })(),
                _ => None,
            };
            if let Some((flag, a, bb)) = found {
                let dst = b.insts[ic].dst.clone();
                let dst_ty = b.insts[ic].dst_ty.clone();
                b.insts[ic] = Inst {
                    op: Op::Num(flag),
                    src: vec![a, bb],
                    dst,
                    dst_ty,
                };
                changed = true;
            }
        }
    }
    changed
}

// ---------------------------------------------------------------------------
// Division by a power of two.

/// Division and remainder by a constant power of two become shifts and masks:
/// the hardware divider costs tens of cycles, and the guards that come with
/// division in the generated code (`x / 2` must trap on a zero divisor) are
/// already gone once the divisor is a known non-zero constant.
/// How many times each register is read.
fn use_counts(f: &Function, regs: usize) -> Vec<u32> {
    let mut uses = vec![0u32; regs];
    for b in &f.blocks {
        for i in &b.insts {
            for r in &i.src {
                uses[r.index()] += 1;
            }
        }
        for r in term_regs(&b.term) {
            uses[r.index()] += 1;
        }
    }
    uses
}

/// A division or remainder by a constant that is neither 0 nor -1 cannot trap,
/// so when nobody reads its result it can go. (The generic dead-code pass keeps
/// every division, because a general one may trap.) The checked multiply of the
/// Varde compiler leaves such a division behind once the overflow test has been
/// recognised.
fn drop_dead_divisions(f: &mut Function) -> bool {
    let regs = register_count(f);
    let global = global_constants(f, regs);
    let uses = use_counts(f, regs);
    let mut changed = false;
    for b in &mut f.blocks {
        let before = b.insts.len();
        b.insts.retain(|i| {
            let Op::Num(0x6D..=0x70 | 0x7F..=0x82) = i.op else {
                return true;
            };
            let safe = matches!(
                global[i.src[1].index()],
                Some(Const::I32(v)) if v != 0 && v != -1
            ) || matches!(
                global[i.src[1].index()],
                Some(Const::I64(v)) if v != 0 && v != -1
            );
            !(safe && uses[i.dst[0].index()] == 0)
        });
        changed |= b.insts.len() != before;
    }
    changed
}

/// A load nobody reads goes, in a module that keeps its memory typed (D151):
/// the Varde compiler's code only loads through pointers it holds, so such a
/// load cannot trap, and the copy of a helper's fast path that an inlined call
/// leaves behind has several (`len`, `cap` of an array it only checks the
/// count of). A plain WebAssembly module keeps them, because there a dead load
/// may be the out-of-bounds trap the program asks for.
fn drop_dead_loads(f: &mut Function) -> bool {
    let regs = register_count(f);
    let uses = use_counts(f, regs);
    let mut changed = false;
    for b in &mut f.blocks {
        let before = b.insts.len();
        b.insts.retain(|i| {
            !(matches!(i.op, Op::Load(..)) && i.dst.len() == 1 && uses[i.dst[0].index()] == 0)
        });
        changed |= b.insts.len() != before;
    }
    changed
}

fn strength(f: &mut Function) -> bool {
    let regs = register_count(f);
    let global = global_constants(f, regs);
    // Registers read only by tests against zero: a remainder by a power of two
    // that is only compared with zero needs no sign correction, because
    // `x % 2^k == 0` exactly when the low k bits of `x` are clear.
    let zero_only = {
        let mut ok = vec![true; regs];
        for b in &f.blocks {
            for i in &b.insts {
                let against_zero = match i.op {
                    Op::Num(0x45 | 0x50) => true,
                    Op::Num(0x46 | 0x47 | 0x51 | 0x52) => {
                        global[i.src[1].index()].as_ref().is_some_and(is_zero)
                    }
                    _ => false,
                };
                for (n, r) in i.src.iter().enumerate() {
                    if !(against_zero && n == 0) {
                        ok[r.index()] = false;
                    }
                }
            }
            for r in term_regs(&b.term) {
                ok[r.index()] = false;
            }
        }
        ok
    };
    let mut next = regs as u32;
    let mut changed = false;
    for b in &mut f.blocks {
        let old = core::mem::take(&mut b.insts);
        let mut out: Vec<Inst> = Vec::with_capacity(old.len());
        for inst in old {
            let Op::Num(op @ (0x6D..=0x70 | 0x7F..=0x82)) = inst.op else {
                out.push(inst);
                continue;
            };
            let wide = op >= 0x7F;
            let divisor = match global[inst.src[1].index()] {
                Some(Const::I32(v)) if !wide => i64::from(v),
                Some(Const::I64(v)) if wide => v,
                _ => {
                    out.push(inst);
                    continue;
                }
            };
            if divisor <= 1 || !(divisor as u64).is_power_of_two() {
                out.push(inst);
                continue;
            }
            let k = i64::from(divisor.trailing_zeros());
            let (ty, bits) = if wide {
                (varde_wasm::ValType::I64, 64)
            } else {
                (varde_wasm::ValType::I32, 32)
            };
            let c = |v: i64| {
                if wide {
                    Const::I64(v)
                } else {
                    Const::I32(v as i32)
                }
            };
            // Opcodes of the width: add, sub, and, shr_s, shr_u.
            let (add, sub, and, shr_s, shr_u) = if wide {
                (0x7C, 0x7D, 0x83, 0x87, 0x88)
            } else {
                (0x6A, 0x6B, 0x71, 0x75, 0x76)
            };
            let x = inst.src[0];
            let dst = inst.dst[0];
            let mut fresh = |out: &mut Vec<Inst>, op: Op, src: Vec<Reg>| {
                let r = Reg(next);
                next += 1;
                out.push(Inst {
                    op,
                    src,
                    dst: vec![r],
                    dst_ty: vec![ty],
                });
                r
            };
            let last = |out: &mut Vec<Inst>, op: Op, src: Vec<Reg>| {
                out.push(Inst {
                    op,
                    src,
                    dst: vec![dst],
                    dst_ty: vec![ty],
                });
            };
            let signed = matches!(op, 0x6D | 0x6F | 0x7F | 0x81);
            let remainder = matches!(op, 0x6F | 0x70 | 0x81 | 0x82);
            if remainder && zero_only[dst.index()] {
                let mask = fresh(&mut out, Op::Const(c(divisor - 1)), vec![]);
                last(&mut out, Op::Num(and), vec![x, mask]);
            } else if signed {
                // Round toward zero: add `2^k - 1` to a negative dividend first.
                // For `2^1` the bias is the sign bit itself, `x >>u (bits-1)`;
                // the arithmetic shift that spreads it first is not needed.
                let sign = if k == 1 {
                    x
                } else {
                    let sixty = fresh(&mut out, Op::Const(c(bits - 1)), vec![]);
                    fresh(&mut out, Op::Num(shr_s), vec![x, sixty])
                };
                let amount = fresh(&mut out, Op::Const(c(bits - k)), vec![]);
                let bias = fresh(&mut out, Op::Num(shr_u), vec![sign, amount]);
                let t = fresh(&mut out, Op::Num(add), vec![x, bias]);
                if remainder {
                    let mask = fresh(&mut out, Op::Const(c(-divisor)), vec![]);
                    let m = fresh(&mut out, Op::Num(and), vec![t, mask]);
                    last(&mut out, Op::Num(sub), vec![x, m]);
                } else {
                    let by = fresh(&mut out, Op::Const(c(k)), vec![]);
                    last(&mut out, Op::Num(shr_s), vec![t, by]);
                }
            } else if remainder {
                let mask = fresh(&mut out, Op::Const(c(divisor - 1)), vec![]);
                last(&mut out, Op::Num(and), vec![x, mask]);
            } else {
                let by = fresh(&mut out, Op::Const(c(k)), vec![]);
                last(&mut out, Op::Num(shr_u), vec![x, by]);
            }
            changed = true;
        }
        b.insts = out;
    }
    changed
}

// ---------------------------------------------------------------------------
// Division by a constant that is not a power of two.

/// The multiplier and shift that turn the signed division of a 64-bit `x` by
/// `d >= 2` into a high multiplication (Hacker's Delight, 10-1).
pub(crate) fn magic_signed(d: i64) -> (i64, u32) {
    debug_assert!(d >= 2);
    let two63: u64 = 1 << 63;
    let ad = d as u64;
    let anc = two63 - 1 - two63 % ad;
    let mut p = 63u32;
    let mut q1 = two63 / anc;
    let mut r1 = two63 - q1 * anc;
    let mut q2 = two63 / ad;
    let mut r2 = two63 - q2 * ad;
    loop {
        p += 1;
        q1 = q1.wrapping_mul(2);
        r1 = r1.wrapping_mul(2);
        if r1 >= anc {
            q1 = q1.wrapping_add(1);
            r1 = r1.wrapping_sub(anc);
        }
        q2 = q2.wrapping_mul(2);
        r2 = r2.wrapping_mul(2);
        if r2 >= ad {
            q2 = q2.wrapping_add(1);
            r2 = r2.wrapping_sub(ad);
        }
        let delta = ad - r2;
        if !(q1 < delta || (q1 == delta && r1 == 0)) {
            break;
        }
    }
    (q2.wrapping_add(1) as i64, p - 64)
}

/// `x / d` and `x % d` for a constant `d > 1`, as the multiply-and-shift the
/// hardware divider (tens of cycles) is replaced with. Signed 64-bit only; the
/// divisor is neither 0 nor -1, so the original could not trap either.
fn magic_divisions(f: &mut Function) -> bool {
    let regs = register_count(f);
    let global = global_constants(f, regs);
    let mut next = regs as u32;
    let mut changed = false;
    let i64t = varde_wasm::ValType::I64;
    for b in &mut f.blocks {
        let old = core::mem::take(&mut b.insts);
        let mut out: Vec<Inst> = Vec::with_capacity(old.len());
        for inst in old {
            let (Op::Num(op @ (0x7F | 0x81)), Some(Const::I64(d))) =
                (&inst.op, inst.src.get(1).and_then(|r| global[r.index()]))
            else {
                out.push(inst);
                continue;
            };
            if d < 3 || (d as u64).is_power_of_two() {
                out.push(inst);
                continue;
            }
            let remainder = *op == 0x81;
            let (m, s) = magic_signed(d);
            let x = inst.src[0];
            let dst = inst.dst[0];
            let mut fresh = |out: &mut Vec<Inst>, op: Op, src: Vec<Reg>| {
                let r = Reg(next);
                next += 1;
                out.push(Inst {
                    op,
                    src,
                    dst: vec![r],
                    dst_ty: vec![i64t],
                });
                r
            };
            let mc = fresh(&mut out, Op::Const(Const::I64(m)), vec![]);
            let mut h = fresh(&mut out, Op::Num(I64_MULH_S), vec![x, mc]);
            if m < 0 {
                h = fresh(&mut out, Op::Num(0x7C), vec![h, x]);
            }
            if s > 0 {
                let sc = fresh(&mut out, Op::Const(Const::I64(i64::from(s))), vec![]);
                h = fresh(&mut out, Op::Num(0x87), vec![h, sc]);
            }
            let c63 = fresh(&mut out, Op::Const(Const::I64(63)), vec![]);
            let sign = fresh(&mut out, Op::Num(0x88), vec![h, c63]);
            if remainder {
                let q = fresh(&mut out, Op::Num(0x7C), vec![h, sign]);
                let dc = fresh(&mut out, Op::Const(Const::I64(d)), vec![]);
                let p = fresh(&mut out, Op::Num(0x7E), vec![q, dc]);
                out.push(Inst {
                    op: Op::Num(0x7D),
                    src: vec![x, p],
                    dst: vec![dst],
                    dst_ty: vec![i64t],
                });
            } else {
                out.push(Inst {
                    op: Op::Num(0x7C),
                    src: vec![h, sign],
                    dst: vec![dst],
                    dst_ty: vec![i64t],
                });
            }
            changed = true;
        }
        b.insts = out;
    }
    changed
}

#[cfg(test)]
mod magic_tests {
    use super::magic_signed;
    use alloc::vec;

    fn divide(x: i64, d: i64) -> i64 {
        let (m, s) = magic_signed(d);
        let mut h = ((i128::from(x) * i128::from(m)) >> 64) as i64;
        if m < 0 {
            h = h.wrapping_add(x);
        }
        h >>= s;
        h.wrapping_add(((h as u64) >> 63) as i64)
    }

    #[test]
    fn the_magic_division_matches_the_hardware_one() {
        let ds = [
            3i64,
            5,
            6,
            7,
            9,
            10,
            11,
            12,
            25,
            100,
            641,
            1000,
            1_000_003,
            65_537,
            1 << 32 | 1,
            i64::MAX,
            i64::MAX - 1,
            (1 << 62) + 1,
            3 << 40,
        ];
        let mut xs = vec![
            0i64,
            1,
            -1,
            2,
            -2,
            i64::MAX,
            i64::MIN,
            i64::MIN + 1,
            i64::MAX - 1,
        ];
        let mut v = 0x9E37_79B9_7F4A_7C15u64;
        for _ in 0..4000 {
            v ^= v << 13;
            v ^= v >> 7;
            v ^= v << 17;
            xs.push(v as i64);
            xs.push((v >> 20) as i64);
            xs.push(-((v >> 40) as i64));
        }
        for d in ds {
            let near = [
                d,
                -d,
                d - 1,
                d.wrapping_add(1),
                d.wrapping_mul(2),
                d.wrapping_mul(-2),
            ];
            for x in xs.iter().copied().chain(near) {
                assert_eq!(divide(x, d), x / d, "{x} / {d}");
            }
        }
    }
}

// ---------------------------------------------------------------------------
// The shape of the graph.

fn reachable(f: &Function) -> Vec<bool> {
    let mut seen = vec![false; f.blocks.len()];
    let mut stack = vec![f.entry];
    seen[f.entry as usize] = true;
    while let Some(b) = stack.pop() {
        for t in successors(&f.blocks[b as usize].term) {
            if !seen[t as usize] {
                seen[t as usize] = true;
                stack.push(t);
            }
        }
    }
    seen
}

/// Keeps the blocks in `order` (first is the entry), renumbered in that order.
fn keep(f: &mut Function, order: &[BlockId]) {
    let mut map = vec![u32::MAX; f.blocks.len()];
    for (new, old) in order.iter().enumerate() {
        map[*old as usize] = new as u32;
    }
    let mut old: Vec<Option<Block>> = core::mem::take(&mut f.blocks)
        .into_iter()
        .map(Some)
        .collect();
    for id in order {
        let mut b = old[*id as usize].take().expect("a block kept once");
        map_targets(&mut b.term, |t| map[t as usize]);
        f.blocks.push(b);
    }
    f.entry = 0;
}

fn drop_unreachable(f: &mut Function) -> bool {
    let seen = reachable(f);
    if seen.iter().all(|s| *s) {
        return false;
    }
    let order: Vec<BlockId> = (0..f.blocks.len() as u32)
        .filter(|b| seen[*b as usize])
        .collect();
    keep(f, &order);
    true
}

/// Jumps over blocks that do nothing but jump.
fn thread(f: &mut Function) -> bool {
    let n = f.blocks.len();
    // Where an edge into block `b` really ends up, and the arguments to add.
    let forward = |f: &Function, b: BlockId| -> Option<(BlockId, Vec<Reg>)> {
        let blk = &f.blocks[b as usize];
        if !blk.insts.is_empty() || !blk.params.is_empty() {
            return None;
        }
        match &blk.term {
            Terminator::Fall(t) if *t != b => Some((*t, Vec::new())),
            Terminator::Br { target, args } if *target != b => Some((*target, args.clone())),
            _ => None,
        }
    };
    // A jump to a block that does nothing but return is the return itself.
    let trivial_return = |f: &Function, b: BlockId| -> Option<Vec<Reg>> {
        let blk = &f.blocks[b as usize];
        match &blk.term {
            Terminator::Return(args) if blk.insts.is_empty() && blk.params.is_empty() => {
                Some(args.clone())
            }
            _ => None,
        }
    };
    let mut changed = false;
    for a in 0..n {
        // A chain of empty blocks is followed to its end, at most `n` steps.
        let mut term = f.blocks[a].term.clone();
        let before = term.clone();
        match &term {
            Terminator::Fall(t) => {
                if let Some(args) = trivial_return(f, *t) {
                    term = Terminator::Return(args);
                }
            }
            Terminator::Br { target, args } if args.is_empty() => {
                if let Some(ret) = trivial_return(f, *target) {
                    term = Terminator::Return(ret);
                }
            }
            _ => {}
        }
        match &mut term {
            Terminator::Fall(t) => {
                let mut steps = 0;
                while let Some((next, args)) = forward(f, *t) {
                    if !args.is_empty() || steps > n {
                        break;
                    }
                    *t = next;
                    steps += 1;
                }
            }
            Terminator::Br { target, args } => {
                let mut steps = 0;
                // The new arguments replace the old ones only when the old
                // list is empty: the empty block has no parameters.
                while args.is_empty() && steps <= n {
                    let Some((next, more)) = forward(f, *target) else {
                        break;
                    };
                    *target = next;
                    *args = more;
                    steps += 1;
                }
            }
            Terminator::BrIf {
                target,
                args,
                other,
                ..
            } => {
                // The taken edge is threaded only when it stays free of
                // values: shrink-wrapping (`shrink.rs`) looks for exactly such
                // an early exit.
                let mut steps = 0;
                while args.is_empty() && steps <= n {
                    match forward(f, *target) {
                        Some((next, more)) if more.is_empty() => *target = next,
                        _ => break,
                    }
                    steps += 1;
                }
                steps = 0;
                while steps <= n {
                    match forward(f, *other) {
                        Some((next, more)) if more.is_empty() => *other = next,
                        _ => break,
                    }
                    steps += 1;
                }
            }
            Terminator::BrTable {
                targets,
                default,
                args,
                ..
            } => {
                if args.is_empty() {
                    for t in targets.iter_mut().chain(core::iter::once(default)) {
                        let mut steps = 0;
                        while steps <= n {
                            match forward(f, *t) {
                                Some((next, more)) if more.is_empty() => *t = next,
                                _ => break,
                            }
                            steps += 1;
                        }
                    }
                }
            }
            Terminator::Return(_) | Terminator::Unreachable => {}
        }
        if term != before {
            f.blocks[a].term = term;
            changed = true;
        }
    }
    changed | drop_unreachable(f)
}

/// Joins a block to its only predecessor when that one jumps straight to it.
fn merge(f: &mut Function) -> bool {
    let mut changed = false;
    loop {
        let n = f.blocks.len();
        let mut preds = vec![0u32; n];
        for b in &f.blocks {
            for t in successors(&b.term) {
                preds[t as usize] += 1;
            }
        }
        let mut found = None;
        for a in 0..n {
            let (target, args) = match &f.blocks[a].term {
                Terminator::Fall(t) => (*t, Vec::new()),
                Terminator::Br { target, args } => (*target, args.clone()),
                _ => continue,
            };
            let t = target as usize;
            if t == a || t == f.entry as usize || preds[t] != 1 {
                continue;
            }
            let params = &f.blocks[t].params;
            // The copies run one after the other, so no argument may be a
            // parameter that an earlier copy has already overwritten.
            if args.iter().any(|r| params.contains(r)) {
                continue;
            }
            found = Some((a, t, args));
            break;
        }
        let Some((a, t, args)) = found else { break };
        let b = core::mem::replace(
            &mut f.blocks[t],
            Block {
                params: Vec::new(),
                param_types: Vec::new(),
                insts: Vec::new(),
                term: Terminator::Unreachable,
            },
        );
        for ((p, ty), arg) in b.params.iter().zip(&b.param_types).zip(&args) {
            f.blocks[a].insts.push(Inst {
                op: Op::Copy,
                src: vec![*arg],
                dst: vec![*p],
                dst_ty: vec![*ty],
            });
        }
        f.blocks[a].insts.extend(b.insts);
        f.blocks[a].term = b.term;
        // `t` is now an orphan; the sweep below removes it.
        drop_unreachable(f);
        changed = true;
    }
    changed
}

/// Orders the blocks so that the likely successor follows its predecessor and
/// the blocks that only trap come last.
fn layout(f: &mut Function) {
    let n = f.blocks.len();
    let cold = |f: &Function, b: BlockId| {
        let blk = &f.blocks[b as usize];
        matches!(blk.term, Terminator::Unreachable) && blk.insts.len() <= 1
    };
    let mut placed = vec![false; n];
    let mut order: Vec<BlockId> = Vec::new();
    let mut later: Vec<BlockId> = Vec::new();
    let mut stack = vec![f.entry];
    while let Some(start) = stack.pop() {
        if placed[start as usize] {
            continue;
        }
        let mut b = start;
        loop {
            placed[b as usize] = true;
            order.push(b);
            let succ = match &f.blocks[b as usize].term {
                // The false side takes no arguments, so it falls through for free.
                Terminator::BrIf { target, other, .. } => vec![*other, *target],
                t => successors(t),
            };
            let mut next = None;
            let mut rest = Vec::new();
            for s in succ {
                if placed[s as usize] {
                    continue;
                }
                if cold(f, s) {
                    later.push(s);
                } else if next.is_none() {
                    next = Some(s);
                } else {
                    rest.push(s);
                }
            }
            for s in rest.into_iter().rev() {
                stack.push(s);
            }
            match next {
                Some(s) => b = s,
                None => break,
            }
        }
    }
    for b in later {
        if !placed[b as usize] {
            placed[b as usize] = true;
            order.push(b);
        }
    }
    // Blocks no edge reaches are gone already; anything left over keeps its place.
    for b in 0..n as u32 {
        if !placed[b as usize] {
            order.push(b);
        }
    }
    keep(f, &order);
}

// ---------------------------------------------------------------------------
// Inlining.

fn instruction_count(f: &Function) -> usize {
    f.blocks.iter().map(|b| b.insts.len()).sum()
}

/// The blocks of `f` that do something: not the ones that only trap.
fn real_blocks(f: &Function) -> usize {
    f.blocks
        .iter()
        .filter(|b| {
            !(matches!(b.term, Terminator::Unreachable)
                && b.insts.iter().all(|i| matches!(i.op, Op::Unreachable)))
        })
        .count()
}

fn is_leaf(f: &Function) -> bool {
    f.blocks
        .iter()
        .all(|b| b.insts.iter().all(|i| !i.op.is_call()))
}

/// A small function that calls nothing but itself gets one copy of its own
/// body in place of each of those calls (`fib` makes half as many calls).
/// Returns whether anything was done.
fn inline_self(f: &mut Function) -> bool {
    let mut sites = 0;
    for b in &f.blocks {
        for i in &b.insts {
            match i.op {
                Op::Call(c) if c == f.index => sites += 1,
                _ if i.op.is_call() => return false,
                _ => {}
            }
        }
    }
    if sites == 0
        || sites > 3
        || instruction_count(f) > SELF_INLINE_INSTS
        || real_blocks(f) > INLINE_BLOCKS
    {
        return false;
    }
    let original = f.clone();
    // From the last call to the first: a copy splits its block, and the calls
    // before it keep their places.
    let mut places = Vec::new();
    for (bi, b) in f.blocks.iter().enumerate() {
        for (k, i) in b.insts.iter().enumerate() {
            if matches!(i.op, Op::Call(c) if c == original.index) {
                places.push((bi, k));
            }
        }
    }
    for &(bi, k) in places.iter().rev() {
        splice(f, bi, k, &original);
    }
    true
}

/// Copies small leaf functions into their callers. Returns whether anything
/// was inlined.
fn inline(program: &mut Program) -> bool {
    // Candidates are chosen from the program as it is at the start of the round.
    let candidates: Vec<Function> = program
        .functions
        .iter()
        .filter(|f| {
            is_leaf(f) && instruction_count(f) <= INLINE_INSTS && real_blocks(f) <= INLINE_BLOCKS
        })
        .cloned()
        .collect();
    if candidates.is_empty() {
        return false;
    }
    let mut any = false;
    for caller in &mut program.functions {
        let mut budget = 64;
        'again: while budget > 0 && instruction_count(caller) < CALLER_LIMIT {
            for bi in 0..caller.blocks.len() {
                for k in 0..caller.blocks[bi].insts.len() {
                    let Op::Call(index) = caller.blocks[bi].insts[k].op else {
                        continue;
                    };
                    if index == caller.index {
                        continue;
                    }
                    let Some(callee) = candidates.iter().find(|c| c.index == index) else {
                        continue;
                    };
                    splice(caller, bi, k, callee);
                    budget -= 1;
                    any = true;
                    continue 'again;
                }
            }
            break;
        }
    }
    any
}

// ---------------------------------------------------------------------------
// Inlining the fast path of a function that is not small.

/// Largest call-free region, in instructions and blocks, copied into a caller.
const FAST_INSTS: usize = 24;
const FAST_BLOCKS: usize = 8;
/// Most call sites of one caller that get a copy.
const FAST_SITES: usize = 48;

/// A function whose entry leads, without a call, to a return: its call-free
/// region, which is copied into a caller, with a call of the real function
/// wherever the region would have to continue into a call.
struct FastPath {
    index: u32,
    func: Function,
    /// Per block of `func`: in the region.
    region: Vec<bool>,
}

fn is_slow_block(b: &Block) -> bool {
    b.insts.iter().any(|i| {
        i.op.is_call() || matches!(i.op, Op::MemoryCopy | Op::MemoryFill | Op::Unreachable)
    })
}

fn fast_path(f: &Function) -> Option<FastPath> {
    let n = f.blocks.len();
    let mut region = vec![false; n];
    let mut stack = vec![f.entry];
    let (mut insts, mut blocks, mut returns, mut exits) = (0, 0, false, false);
    if is_slow_block(&f.blocks[f.entry as usize]) {
        return None;
    }
    region[f.entry as usize] = true;
    while let Some(b) = stack.pop() {
        let blk = &f.blocks[b as usize];
        insts += blk.insts.len();
        blocks += 1;
        if insts > FAST_INSTS || blocks > FAST_BLOCKS {
            return None;
        }
        let writes = blk
            .insts
            .iter()
            .any(|i| matches!(i.op, Op::Store(..) | Op::GlobalSet(_)));
        match &blk.term {
            Terminator::Return(_) => returns = true,
            // A side effect before the end of the region would run again in
            // the real call that follows a slow exit.
            _ if writes => return None,
            Terminator::BrTable { .. } => return None,
            _ => {}
        }
        if writes && !matches!(blk.term, Terminator::Return(_)) {
            return None;
        }
        for t in successors(&blk.term) {
            if is_slow_block(&f.blocks[t as usize]) {
                exits = true;
            } else if !region[t as usize] {
                region[t as usize] = true;
                stack.push(t);
            }
        }
    }
    // The point is a fast path that skips the call and a slow path that keeps it.
    (returns && exits).then(|| FastPath {
        index: f.index,
        func: f.clone(),
        region,
    })
}

fn inline_fast_paths(program: &mut Program) -> bool {
    let candidates: Vec<FastPath> = program.functions.iter().filter_map(fast_path).collect();
    if candidates.is_empty() {
        return false;
    }
    let mut any = false;
    for caller in &mut program.functions {
        let mut sites = 0;
        // The blocks that hold the real calls: their calls must stay calls.
        let mut stubs: Vec<BlockId> = Vec::new();
        let mut bi = 0;
        while bi < caller.blocks.len() {
            if stubs.contains(&(bi as BlockId)) {
                bi += 1;
                continue;
            }
            let found = caller.blocks[bi]
                .insts
                .iter()
                .enumerate()
                .find_map(|(k, i)| {
                    let Op::Call(index) = i.op else { return None };
                    if index == caller.index {
                        return None;
                    }
                    candidates.iter().find(|c| c.index == index).map(|c| (k, c))
                });
            match found {
                Some((k, fp)) if sites < FAST_SITES => {
                    let slow = splice_fast(caller, bi, k, fp);
                    stubs.push(slow);
                    sites += 1;
                    any = true;
                    // The rest of this block now sits in the tail block, which
                    // the scan reaches later.
                }
                _ => bi += 1,
            }
        }
    }
    any
}

/// Replaces the call at `caller.blocks[bi].insts[k]` by the fast path of
/// `fp` and, behind it, the real call.
fn splice_fast(caller: &mut Function, bi: usize, k: usize, fp: &FastPath) -> BlockId {
    let base = register_count(caller) as u32;
    let offset = caller.blocks.len() as u32;
    let rename = |r: Reg| Reg(r.0 + base);
    let call = caller.blocks[bi].insts[k].clone();
    let tail_insts: Vec<Inst> = caller.blocks[bi].insts.split_off(k + 1);
    caller.blocks[bi].insts.truncate(k);
    let old_term = core::mem::replace(
        &mut caller.blocks[bi].term,
        Terminator::Br {
            target: offset + fp.func.entry,
            args: call.src.clone(),
        },
    );
    // Ids: the region's blocks first, in order, then the slow block and the tail.
    let mut new_id = vec![u32::MAX; fp.func.blocks.len()];
    let mut next = offset;
    for (i, inr) in fp.region.iter().enumerate() {
        if *inr {
            new_id[i] = next;
            next += 1;
        }
    }
    let slow = next;
    let tail = next + 1;
    for (i, b) in fp.func.blocks.iter().enumerate() {
        if !fp.region[i] {
            continue;
        }
        let mut c = b.clone();
        c.params = c.params.iter().map(|r| rename(*r)).collect();
        for inst in &mut c.insts {
            inst.src = inst.src.iter().map(|r| rename(*r)).collect();
            inst.dst = inst.dst.iter().map(|r| rename(*r)).collect();
        }
        map_term_regs(&mut c.term, rename);
        // An edge into a block outside the region goes to the slow block,
        // which takes no values.
        const SLOW: u32 = u32::MAX - 1;
        match &mut c.term {
            Terminator::Br { target, args } if new_id[*target as usize] == u32::MAX => {
                *target = SLOW;
                args.clear();
            }
            Terminator::BrIf {
                target,
                args,
                other,
                ..
            } => {
                if new_id[*target as usize] == u32::MAX {
                    *target = SLOW;
                    args.clear();
                }
                if new_id[*other as usize] == u32::MAX {
                    *other = SLOW;
                }
            }
            Terminator::Fall(t) if new_id[*t as usize] == u32::MAX => *t = SLOW,
            _ => {}
        }
        map_targets(&mut c.term, |t| {
            if t == SLOW { slow } else { new_id[t as usize] }
        });
        if let Terminator::Return(vals) = &c.term {
            c.term = Terminator::Br {
                target: tail,
                args: vals.clone(),
            };
        }
        caller.blocks.push(c);
    }
    // The real call, with its results passed on to the tail.
    let temps: Vec<Reg> = (0..call.dst.len())
        .map(|i| Reg(base + register_count(&fp.func) as u32 + i as u32))
        .collect();
    caller.blocks.push(Block {
        params: Vec::new(),
        param_types: Vec::new(),
        insts: vec![Inst {
            op: call.op.clone(),
            src: call.src.clone(),
            dst: temps.clone(),
            dst_ty: call.dst_ty.clone(),
        }],
        term: Terminator::Br {
            target: tail,
            args: temps,
        },
    });
    caller.blocks.push(Block {
        params: call.dst.clone(),
        param_types: call.dst_ty.clone(),
        insts: tail_insts,
        term: old_term,
    });
    slow
}

/// Replaces the call at `caller.blocks[bi].insts[k]` by a copy of `callee`.
fn splice(caller: &mut Function, bi: usize, k: usize, callee: &Function) {
    let base = register_count(caller) as u32;
    let offset = caller.blocks.len() as u32;
    let rename = |r: Reg| Reg(r.0 + base);

    let call = caller.blocks[bi].insts[k].clone();
    let tail_insts: Vec<Inst> = caller.blocks[bi].insts.split_off(k + 1);
    caller.blocks[bi].insts.truncate(k);
    let old_term = core::mem::replace(
        &mut caller.blocks[bi].term,
        Terminator::Br {
            target: offset + callee.entry,
            args: call.src.clone(),
        },
    );
    // The block after the call takes the call's results as parameters; the
    // callee's returns pass them.
    let tail = caller.blocks.len() as u32 + callee.blocks.len() as u32;
    for b in &callee.blocks {
        let mut c = b.clone();
        c.params = c.params.iter().map(|r| rename(*r)).collect();
        for i in &mut c.insts {
            i.src = i.src.iter().map(|r| rename(*r)).collect();
            i.dst = i.dst.iter().map(|r| rename(*r)).collect();
        }
        map_term_regs(&mut c.term, rename);
        map_targets(&mut c.term, |t| t + offset);
        if let Terminator::Return(vals) = &c.term {
            c.term = Terminator::Br {
                target: tail,
                args: vals.clone(),
            };
        }
        caller.blocks.push(c);
    }
    caller.blocks.push(Block {
        params: call.dst.clone(),
        param_types: call.dst_ty.clone(),
        insts: tail_insts,
        term: old_term,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use varde_wasm::{FuncType, ValType};

    fn inst(op: Op, src: &[u32], dst: u32) -> Inst {
        Inst {
            op,
            src: src.iter().map(|r| Reg(*r)).collect(),
            dst: vec![Reg(dst)],
            dst_ty: vec![ValType::I32],
        }
    }

    fn konst(v: i32, dst: u32) -> Inst {
        inst(Op::Const(Const::I32(v)), &[], dst)
    }

    fn block(insts: Vec<Inst>, term: Terminator) -> Block {
        Block {
            params: Vec::new(),
            param_types: Vec::new(),
            insts,
            term,
        }
    }

    fn function(blocks: Vec<Block>) -> Function {
        Function {
            index: 0,
            ty: FuncType {
                params: vec![],
                results: vec![ValType::I32],
            },
            entry: 0,
            blocks,
        }
    }

    #[test]
    fn constants_fold_through_copies_and_arithmetic() {
        let mut f = function(vec![block(
            vec![
                konst(40, 0),
                konst(2, 1),
                inst(Op::Num(0x6A), &[0, 1], 2),
                inst(Op::Copy, &[2], 3),
            ],
            Terminator::Return(vec![Reg(3)]),
        )]);
        optimize_function(&mut f, Target::Portable);
        assert_eq!(f.blocks.len(), 1);
        assert_eq!(f.blocks[0].insts.len(), 1);
        assert_eq!(f.blocks[0].insts[0].op, Op::Const(Const::I32(42)));
    }

    #[test]
    fn a_branch_on_a_constant_becomes_a_jump_and_the_dead_side_goes() {
        let mut f = function(vec![
            block(
                vec![konst(0, 0)],
                Terminator::BrIf {
                    cond: Reg(0),
                    target: 1,
                    args: vec![],
                    other: 2,
                },
            ),
            block(vec![], Terminator::Unreachable),
            block(vec![konst(7, 1)], Terminator::Return(vec![Reg(1)])),
        ]);
        optimize_function(&mut f, Target::Portable);
        assert_eq!(f.blocks.len(), 1);
        assert!(matches!(f.blocks[0].term, Terminator::Return(_)));
    }

    #[test]
    fn a_division_by_zero_is_not_folded() {
        let mut f = function(vec![block(
            vec![konst(1, 0), konst(0, 1), inst(Op::Num(0x6D), &[0, 1], 2)],
            Terminator::Return(vec![Reg(2)]),
        )]);
        optimize_function(&mut f, Target::Portable);
        assert!(
            f.blocks[0]
                .insts
                .iter()
                .any(|i| matches!(i.op, Op::Num(0x6D)))
        );
    }

    #[test]
    fn a_register_with_two_definitions_is_not_a_constant() {
        // r0 = 1; if (r9) { r0 = 2 }; return r0 + 1
        let mut f = function(vec![
            Block {
                params: vec![Reg(9)],
                param_types: vec![ValType::I32],
                insts: vec![konst(1, 0)],
                term: Terminator::BrIf {
                    cond: Reg(9),
                    target: 1,
                    args: vec![],
                    other: 2,
                },
            },
            block(vec![konst(2, 0)], Terminator::Fall(2)),
            block(
                vec![konst(1, 1), inst(Op::Num(0x6A), &[0, 1], 2)],
                Terminator::Return(vec![Reg(2)]),
            ),
        ]);
        optimize_function(&mut f, Target::Portable);
        let returns_constant = f
            .blocks
            .iter()
            .flat_map(|b| &b.insts)
            .any(|i| matches!(i.op, Op::Const(Const::I32(2))) && i.dst[0] == Reg(2));
        assert!(!returns_constant, "folded a value that depends on r9");
    }

    #[test]
    fn empty_blocks_are_jumped_over_and_single_predecessors_merged() {
        let mut f = function(vec![
            block(vec![konst(5, 0)], Terminator::Fall(1)),
            block(
                vec![],
                Terminator::Br {
                    target: 2,
                    args: vec![],
                },
            ),
            block(
                vec![inst(Op::Copy, &[0], 1)],
                Terminator::Return(vec![Reg(1)]),
            ),
        ]);
        optimize_function(&mut f, Target::Portable);
        assert_eq!(f.blocks.len(), 1);
    }

    #[test]
    fn a_small_leaf_is_inlined_and_folds() {
        let callee = Function {
            index: 1,
            ty: FuncType {
                params: vec![ValType::I32],
                results: vec![ValType::I32],
            },
            entry: 0,
            blocks: vec![Block {
                params: vec![Reg(0)],
                param_types: vec![ValType::I32],
                insts: vec![konst(1, 1), inst(Op::Num(0x6A), &[0, 1], 2)],
                term: Terminator::Return(vec![Reg(2)]),
            }],
        };
        let caller = Function {
            index: 2,
            ty: FuncType {
                params: vec![],
                results: vec![ValType::I32],
            },
            entry: 0,
            blocks: vec![block(
                vec![
                    konst(41, 0),
                    Inst {
                        op: Op::Call(1),
                        src: vec![Reg(0)],
                        dst: vec![Reg(1)],
                        dst_ty: vec![ValType::I32],
                    },
                ],
                Terminator::Return(vec![Reg(1)]),
            )],
        };
        let mut p = Program {
            functions: vec![callee, caller],
        };
        optimize(&mut p, Target::Portable);
        let f = &p.functions[1];
        let calls = f
            .blocks
            .iter()
            .flat_map(|b| &b.insts)
            .filter(|i| i.op.is_call())
            .count();
        assert_eq!(calls, 0);
        assert!(
            f.blocks
                .iter()
                .flat_map(|b| &b.insts)
                .any(|i| i.op == Op::Const(Const::I32(42)))
        );
    }
}
