// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Optimisations on the IR (docs/milestones/v4.md, task 13): constant
//! folding, inlining of small functions and removal of dead code. Each
//! pass keeps the program's behaviour: folding never removes a trap, and
//! only functions nothing can reach are dropped.

use std::collections::HashMap;

use crate::ir::{BlockType, Func, FuncId, Instr, Module, Op, ValType};

/// The runtime's checked arithmetic, which folding may evaluate.
#[derive(Debug, Clone, Copy)]
pub struct Checked {
    pub add: FuncId,
    pub sub: FuncId,
    pub mul: FuncId,
}

/// Runs every pass.
pub fn optimize(m: &mut Module, checked: Checked) {
    for f in &mut m.funcs {
        // A `return` as the very last instruction is falling off the end. It
        // goes before folding: after folding, a last `return` may be one
        // that folding pulled out of a block, with operands left beneath it
        // (`-do { return 5 }`), and falling off the end with those is
        // invalid (D135).
        let mut body = std::mem::take(&mut f.body);
        if body.last() == Some(&Instr::Return) {
            body.pop();
        }
        f.body = fold(body, checked);
    }
    for _ in 0..2 {
        inline(m);
        for f in &mut m.funcs {
            f.body = fold(std::mem::take(&mut f.body), checked);
        }
    }
    remove_unreachable(m);
    for f in &mut m.funcs {
        coalesce_locals(f);
    }
}

// ----- sharing locals -----

/// One use of a local: where (pre-order position), whether it reads, whether
/// it sits inside an `if` arm (so it may not run), and the loops around it
/// (by their start position).
struct Use {
    at: usize,
    read: bool,
    cond: bool,
    loops: Vec<usize>,
}

fn collect_uses(
    body: &[Instr],
    pos: &mut usize,
    loops: &mut Vec<usize>,
    cond: bool,
    uses: &mut HashMap<u32, Vec<Use>>,
    loop_end: &mut HashMap<usize, usize>,
) {
    for i in body {
        *pos += 1;
        let here = *pos;
        let mut note = |l: u32, read: bool| {
            uses.entry(l).or_default().push(Use {
                at: here,
                read,
                cond,
                loops: loops.clone(),
            })
        };
        match i {
            Instr::LocalGet(l) => note(*l, true),
            Instr::LocalSet(l) | Instr::LocalTee(l) => note(*l, false),
            Instr::Block(_, b) => collect_uses(b, pos, loops, cond, uses, loop_end),
            Instr::Loop(_, b) => {
                loops.push(here);
                collect_uses(b, pos, loops, cond, uses, loop_end);
                loops.pop();
                loop_end.insert(here, *pos);
            }
            Instr::If(_, t, e) => {
                collect_uses(t, pos, loops, true, uses, loop_end);
                collect_uses(e, pos, loops, true, uses, loop_end);
            }
            _ => {}
        }
    }
}

/// Gives locals whose lifetimes do not overlap the same slot. A local
/// read before it is written, or first written inside an `if` arm, relies
/// on starting at zero and keeps a slot of its own; one used in a loop it was set before lives to the loop's
/// end, since the next round may read it.
pub fn coalesce_locals(f: &mut Func) {
    let first_local = f.params.len() as u32;
    let mut uses: HashMap<u32, Vec<Use>> = HashMap::new();
    let mut loop_end: HashMap<usize, usize> = HashMap::new();
    collect_uses(
        &f.body,
        &mut 0,
        &mut Vec::new(),
        false,
        &mut uses,
        &mut loop_end,
    );
    let mut intervals: Vec<(usize, usize, u32, bool)> = Vec::new();
    for (&l, list) in &uses {
        if l < first_local {
            continue;
        }
        let start = list.iter().map(|u| u.at).min().unwrap_or(0);
        let mut end = list.iter().map(|u| u.at).max().unwrap_or(0);
        // A first use that reads, or writes only on some paths, leaves the
        // other paths to the zero the local starts at.
        let first_read = list
            .iter()
            .min_by_key(|u| u.at)
            .is_some_and(|u| u.read || u.cond);
        for u in list {
            for lp in &u.loops {
                // Set before the loop, used in it: live to its end.
                if start < *lp {
                    end = end.max(loop_end[lp]);
                }
            }
        }
        intervals.push((start, end, l, first_read));
    }
    intervals.sort();
    // Slots per type: (slot index, busy until).
    let mut slots: Vec<(ValType, usize)> = Vec::new();
    let mut map: HashMap<u32, u32> = HashMap::new();
    for (start, end, l, exclusive) in intervals {
        let t = f.locals[(l - first_local) as usize];
        let free = (!exclusive)
            .then(|| {
                slots
                    .iter()
                    .position(|(st, busy)| *st == t && *busy < start && *busy != usize::MAX)
            })
            .flatten();
        let slot = match free {
            Some(k) => k,
            None => {
                slots.push((t, 0));
                slots.len() - 1
            }
        };
        slots[slot].1 = if exclusive { usize::MAX } else { end };
        map.insert(l, first_local + slot as u32);
    }
    fn rename(body: &mut [Instr], map: &HashMap<u32, u32>) {
        for i in body {
            match i {
                Instr::LocalGet(l) | Instr::LocalSet(l) | Instr::LocalTee(l) => {
                    if let Some(n) = map.get(l) {
                        *l = *n;
                    }
                }
                Instr::Block(_, b) | Instr::Loop(_, b) => rename(b, map),
                Instr::If(_, t, e) => {
                    rename(t, map);
                    rename(e, map);
                }
                _ => {}
            }
        }
    }
    rename(&mut f.body, &map);
    f.locals = slots.into_iter().map(|(t, _)| t).collect();
}

// ----- folding and dead code -----

/// Folds constants and drops code after an unconditional branch, in this
/// list and every nested one.
pub fn fold(body: Vec<Instr>, checked: Checked) -> Vec<Instr> {
    let mut out: Vec<Instr> = Vec::with_capacity(body.len());
    for i in body {
        if push(&mut out, i, checked) {
            // Nothing after an unconditional branch can run.
            break;
        }
    }
    out
}

/// Adds one instruction to `out`, simplified; true if it ends the list.
fn push(out: &mut Vec<Instr>, i: Instr, checked: Checked) -> bool {
    let i = match i {
        Instr::Block(bt, b) => {
            let mut b = fold(b, checked);
            // A branch to the block's own end, last in it, is falling out.
            while b.last() == Some(&Instr::Br(0)) {
                b.pop();
            }
            if !targets(&b, 0) {
                // Nobody branches to it: its body can stand in its place.
                for x in outer(b, 0) {
                    if push(out, x, checked) {
                        return true;
                    }
                }
                return false;
            }
            Instr::Block(bt, b)
        }
        Instr::Loop(bt, b) => Instr::Loop(bt, fold(b, checked)),
        Instr::If(bt, t, e) => Instr::If(bt, fold(t, checked), fold(e, checked)),
        other => other,
    };
    let ends = matches!(i, Instr::Br(_) | Instr::Return | Instr::Unreachable);
    out.push(i);
    while reduce(out, checked) {}
    // A rewrite (`if` on a constant) may have produced a block to flatten.
    if let Some(Instr::Block(..)) = out.last()
        && let Some(Instr::Block(bt, b)) = out.pop()
    {
        if !targets(&b, 0) || b.last() == Some(&Instr::Br(0)) {
            return push(out, Instr::Block(bt, b), checked) || ends;
        }
        out.push(Instr::Block(bt, b));
    }
    ends || matches!(
        out.last(),
        Some(Instr::Br(_) | Instr::Return | Instr::Unreachable)
    )
}

/// Whether something at nesting `level` in `body` branches to the label
/// `level` levels out (0: the list's own block).
fn targets(body: &[Instr], level: u32) -> bool {
    body.iter().any(|i| match i {
        Instr::Br(d) | Instr::BrIf(d) => *d == level,
        Instr::Block(_, b) | Instr::Loop(_, b) => targets(b, level + 1),
        Instr::If(_, t, e) => targets(t, level + 1) || targets(e, level + 1),
        _ => false,
    })
}

/// The body of a removed block: branches out of it now cross one label
/// fewer.
fn outer(body: Vec<Instr>, level: u32) -> Vec<Instr> {
    body.into_iter()
        .map(|i| match i {
            Instr::Br(d) if d > level => Instr::Br(d - 1),
            Instr::BrIf(d) if d > level => Instr::BrIf(d - 1),
            Instr::Block(bt, b) => Instr::Block(bt, outer(b, level + 1)),
            Instr::Loop(bt, b) => Instr::Loop(bt, outer(b, level + 1)),
            Instr::If(bt, t, e) => Instr::If(bt, outer(t, level + 1), outer(e, level + 1)),
            other => other,
        })
        .collect()
}

/// One rewrite at the end of `out`, if any applies.
fn reduce(out: &mut Vec<Instr>, checked: Checked) -> bool {
    let n = out.len();
    if n >= 3
        && let Some(c) = binary(&out[n - 3], &out[n - 2], &out[n - 1], checked)
    {
        out.truncate(n - 3);
        out.push(c);
        return true;
    }
    if n >= 2 {
        let replaced = match (&out[n - 2], &out[n - 1]) {
            (Instr::I32Const(x), Instr::Op(Op::I32Eqz)) => {
                Some(vec![Instr::I32Const(i32::from(*x == 0))])
            }
            (Instr::I64Const(x), Instr::Op(Op::I64Eqz)) => {
                Some(vec![Instr::I32Const(i32::from(*x == 0))])
            }
            (Instr::I64Const(x), Instr::Op(Op::F64ConvertI64S)) => {
                Some(vec![Instr::F64Const(*x as f64)])
            }
            (Instr::I64Const(x), Instr::Op(Op::I32WrapI64)) => {
                Some(vec![Instr::I32Const(*x as i32)])
            }
            (Instr::I32Const(x), Instr::Op(Op::I64ExtendI32U)) => {
                Some(vec![Instr::I64Const(*x as u32 as i64)])
            }
            (Instr::I32Const(x), Instr::Op(Op::I64ExtendI32S)) => {
                Some(vec![Instr::I64Const(*x as i64)])
            }
            (Instr::F64Const(x), Instr::Op(Op::F64Neg)) => Some(vec![Instr::F64Const(-*x)]),
            // A value computed for nothing.
            (
                Instr::I32Const(_) | Instr::I64Const(_) | Instr::F64Const(_) | Instr::LocalGet(_),
                Instr::Drop,
            ) => Some(vec![]),
            (Instr::I32Const(c), Instr::If(bt, t, e)) => Some(vec![Instr::Block(
                *bt,
                if *c != 0 { t.clone() } else { e.clone() },
            )]),
            (Instr::LocalSet(a), Instr::LocalGet(b)) if a == b => Some(vec![Instr::LocalTee(*a)]),
            (Instr::I32Const(c), Instr::BrIf(d)) => {
                Some(if *c != 0 { vec![Instr::Br(*d)] } else { vec![] })
            }
            _ => None,
        };
        if let Some(r) = replaced {
            out.truncate(n - 2);
            out.extend(r);
            return true;
        }
    }
    false
}

/// `a b op` with constant `a` and `b`, when the result is certain.
fn binary(a: &Instr, b: &Instr, op: &Instr, checked: Checked) -> Option<Instr> {
    use Instr::{F64Const, I32Const, I64Const};
    match (a, b, op) {
        (I64Const(x), I64Const(y), Instr::Call(f)) => {
            // Checked arithmetic folds only when it does not overflow; an
            // overflow must still trap when the program runs.
            let r = if *f == checked.add {
                x.checked_add(*y)
            } else if *f == checked.sub {
                x.checked_sub(*y)
            } else if *f == checked.mul {
                x.checked_mul(*y)
            } else {
                None
            };
            r.map(I64Const)
        }
        (I64Const(x), I64Const(y), Instr::Op(o)) => {
            let (x, y) = (*x, *y);
            let b = |v: bool| Some(I32Const(i32::from(v)));
            match o {
                Op::I64Add => Some(I64Const(x.wrapping_add(y))),
                Op::I64Sub => Some(I64Const(x.wrapping_sub(y))),
                Op::I64Mul => Some(I64Const(x.wrapping_mul(y))),
                Op::I64And => Some(I64Const(x & y)),
                Op::I64Or => Some(I64Const(x | y)),
                Op::I64Xor => Some(I64Const(x ^ y)),
                Op::I64Shl => Some(I64Const(x.wrapping_shl(y as u32))),
                Op::I64ShrS => Some(I64Const(x.wrapping_shr(y as u32))),
                Op::I64ShrU => Some(I64Const((x as u64).wrapping_shr(y as u32) as i64)),
                // Division by zero and MIN / -1 trap: leave them.
                Op::I64DivS => x.checked_div(y).map(I64Const),
                Op::I64RemS => x.checked_rem(y).map(I64Const),
                Op::I64DivU => (x as u64).checked_div(y as u64).map(|v| I64Const(v as i64)),
                Op::I64RemU => (x as u64).checked_rem(y as u64).map(|v| I64Const(v as i64)),
                Op::I64Eq => b(x == y),
                Op::I64Ne => b(x != y),
                Op::I64LtS => b(x < y),
                Op::I64LeS => b(x <= y),
                Op::I64GtS => b(x > y),
                Op::I64GeS => b(x >= y),
                Op::I64LtU => b((x as u64) < y as u64),
                Op::I64LeU => b((x as u64) <= y as u64),
                Op::I64GtU => b((x as u64) > y as u64),
                Op::I64GeU => b((x as u64) >= y as u64),
                _ => None,
            }
        }
        (I32Const(x), I32Const(y), Instr::Op(o)) => {
            let (x, y) = (*x, *y);
            let b = |v: bool| Some(I32Const(i32::from(v)));
            match o {
                Op::I32Add => Some(I32Const(x.wrapping_add(y))),
                Op::I32Sub => Some(I32Const(x.wrapping_sub(y))),
                Op::I32Mul => Some(I32Const(x.wrapping_mul(y))),
                Op::I32And => Some(I32Const(x & y)),
                Op::I32Or => Some(I32Const(x | y)),
                Op::I32Xor => Some(I32Const(x ^ y)),
                Op::I32Eq => b(x == y),
                Op::I32Ne => b(x != y),
                Op::I32LtS => b(x < y),
                Op::I32LeS => b(x <= y),
                Op::I32GtS => b(x > y),
                Op::I32GeS => b(x >= y),
                Op::I32LtU => b((x as u32) < y as u32),
                Op::I32LeU => b((x as u32) <= y as u32),
                Op::I32GtU => b((x as u32) > y as u32),
                Op::I32GeU => b((x as u32) >= y as u32),
                _ => None,
            }
        }
        (F64Const(x), F64Const(y), Instr::Op(o)) => {
            let (x, y) = (*x, *y);
            let b = |v: bool| Some(I32Const(i32::from(v)));
            match o {
                Op::F64Add => Some(F64Const(canonical_nan(x + y))),
                Op::F64Sub => Some(F64Const(canonical_nan(x - y))),
                Op::F64Mul => Some(F64Const(canonical_nan(x * y))),
                Op::F64Div => Some(F64Const(canonical_nan(x / y))),
                Op::F64Eq => b(x == y),
                Op::F64Ne => b(x != y),
                Op::F64Lt => b(x < y),
                Op::F64Le => b(x <= y),
                Op::F64Gt => b(x > y),
                Op::F64Ge => b(x >= y),
                _ => None,
            }
        }
        _ => None,
    }
}

// ----- inlining -----

/// Largest body (counted in instructions, nested ones included) copied
/// into a function's only caller, and into every caller.
const INLINE_ONCE: usize = 64;
const INLINE_ALWAYS: usize = 6;

fn size(body: &[Instr]) -> usize {
    body.iter()
        .map(|i| match i {
            Instr::Block(_, b) | Instr::Loop(_, b) => 1 + size(b),
            Instr::If(_, t, e) => 1 + size(t) + size(e),
            _ => 1,
        })
        .sum()
}

fn has_return_or_call_to(body: &[Instr], me: FuncId) -> bool {
    body.iter().any(|i| match i {
        Instr::Return => true,
        Instr::Call(f) => *f == me,
        Instr::Block(_, b) | Instr::Loop(_, b) => has_return_or_call_to(b, me),
        Instr::If(_, t, e) => has_return_or_call_to(t, me) || has_return_or_call_to(e, me),
        _ => false,
    })
}

/// Replaces calls of small functions by their bodies. The body goes in a
/// block, so its branches to the function's end land after the call.
fn inline(m: &mut Module) {
    let mut uses: HashMap<FuncId, usize> = HashMap::new();
    for f in &m.funcs {
        let mut c = Vec::new();
        calls(&f.body, &mut c);
        for g in c {
            *uses.entry(g).or_default() += 1;
        }
    }
    let small: HashMap<FuncId, Func> = m
        .funcs
        .iter()
        .enumerate()
        .filter(|(i, f)| {
            let id = FuncId(*i as u32);
            let once = uses.get(&id) == Some(&1) && !m.table.contains(&id);
            f.export.is_none()
                && f.results.len() <= 1
                && size(&f.body) <= if once { INLINE_ONCE } else { INLINE_ALWAYS }
                && !has_return_or_call_to(&f.body, id)
        })
        .map(|(i, f)| (FuncId(i as u32), f.clone()))
        .collect();
    for (i, f) in m.funcs.iter_mut().enumerate() {
        let me = FuncId(i as u32);
        let body = std::mem::take(&mut f.body);
        let mut locals = std::mem::take(&mut f.locals);
        let base = f.params.len() as u32;
        f.body = inline_in(body, me, &small, base, &mut locals);
        f.locals = locals;
    }
}

fn inline_in(
    body: Vec<Instr>,
    me: FuncId,
    small: &HashMap<FuncId, Func>,
    base: u32,
    locals: &mut Vec<ValType>,
) -> Vec<Instr> {
    let mut out = Vec::with_capacity(body.len());
    for i in body {
        match i {
            Instr::Block(bt, b) => {
                out.push(Instr::Block(bt, inline_in(b, me, small, base, locals)))
            }
            Instr::Loop(bt, b) => out.push(Instr::Loop(bt, inline_in(b, me, small, base, locals))),
            Instr::If(bt, t, e) => out.push(Instr::If(
                bt,
                inline_in(t, me, small, base, locals),
                inline_in(e, me, small, base, locals),
            )),
            Instr::Call(callee) if callee != me && small.contains_key(&callee) => {
                let g = &small[&callee];
                // The callee's parameters and locals become new locals here.
                let first = base + locals.len() as u32;
                locals.extend(g.params.iter().chain(&g.locals).copied());
                for p in (0..g.params.len() as u32).rev() {
                    out.push(Instr::LocalSet(first + p));
                }
                // A function's locals start at zero; these must too.
                for (k, t) in g.locals.iter().enumerate() {
                    out.push(match t {
                        ValType::I32 => Instr::I32Const(0),
                        ValType::I64 => Instr::I64Const(0),
                        ValType::F64 => Instr::F64Const(0.0),
                    });
                    out.push(Instr::LocalSet(first + g.params.len() as u32 + k as u32));
                }
                let bt = g
                    .results
                    .first()
                    .map_or(BlockType::Empty, |t| BlockType::Value(*t));
                out.push(Instr::Block(bt, shift_locals(g.body.clone(), first)));
            }
            other => out.push(other),
        }
    }
    out
}

fn shift_locals(body: Vec<Instr>, by: u32) -> Vec<Instr> {
    body.into_iter()
        .map(|i| match i {
            Instr::LocalGet(l) => Instr::LocalGet(l + by),
            Instr::LocalSet(l) => Instr::LocalSet(l + by),
            Instr::LocalTee(l) => Instr::LocalTee(l + by),
            Instr::Block(bt, b) => Instr::Block(bt, shift_locals(b, by)),
            Instr::Loop(bt, b) => Instr::Loop(bt, shift_locals(b, by)),
            Instr::If(bt, t, e) => Instr::If(bt, shift_locals(t, by), shift_locals(e, by)),
            other => other,
        })
        .collect()
}

// ----- unreachable functions -----

fn calls(body: &[Instr], out: &mut Vec<FuncId>) {
    for i in body {
        match i {
            Instr::Call(f) => out.push(*f),
            Instr::Block(_, b) | Instr::Loop(_, b) => calls(b, out),
            Instr::If(_, t, e) => {
                calls(t, out);
                calls(e, out);
            }
            _ => {}
        }
    }
}

/// Drops functions that no export, table entry or kept function calls,
/// and renumbers the rest.
fn remove_unreachable(m: &mut Module) {
    let mut keep = vec![false; m.funcs.len()];
    let mut todo: Vec<FuncId> = m.table.clone();
    for (i, f) in m.funcs.iter().enumerate() {
        if f.export.is_some() {
            todo.push(FuncId(i as u32));
        }
    }
    while let Some(f) = todo.pop() {
        let i = f.0 as usize;
        if keep[i] {
            continue;
        }
        keep[i] = true;
        calls(&m.funcs[i].body, &mut todo);
    }
    let mut new_id = vec![FuncId(u32::MAX); m.funcs.len()];
    let mut funcs = Vec::new();
    for (i, f) in std::mem::take(&mut m.funcs).into_iter().enumerate() {
        if keep[i] {
            new_id[i] = FuncId(funcs.len() as u32);
            funcs.push(f);
        }
    }
    fn renumber(body: &mut [Instr], new_id: &[FuncId]) {
        for i in body {
            match i {
                Instr::Call(f) => *f = new_id[f.0 as usize],
                Instr::Block(_, b) | Instr::Loop(_, b) => renumber(b, new_id),
                Instr::If(_, t, e) => {
                    renumber(t, new_id);
                    renumber(e, new_id);
                }
                _ => {}
            }
        }
    }
    for f in &mut funcs {
        renumber(&mut f.body, &new_id);
    }
    for t in &mut m.table {
        *t = new_id[t.0 as usize];
    }
    m.funcs = funcs;
    // The debug entries follow their functions.
    let entries = std::mem::take(&mut m.debug.0);
    m.debug.0 = entries
        .into_iter()
        .filter(|d| keep[d.func.0 as usize])
        .map(|mut d| {
            d.func = new_id[d.func.0 as usize];
            d
        })
        .collect();
}

/// The payload and sign of a NaN made by arithmetic depend on the machine
/// that folds it (x86 gives `0xfff8…` for `0.0 / 0.0`, ARM `0x7ff8…`). A
/// module must not depend on the build host, so every folded NaN is the
/// canonical quiet NaN (D132).
fn canonical_nan(v: f64) -> f64 {
    if v.is_nan() {
        f64::from_bits(0x7ff8_0000_0000_0000)
    } else {
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const C: Checked = Checked {
        add: FuncId(0),
        sub: FuncId(1),
        mul: FuncId(2),
    };

    #[test]
    fn folds_but_keeps_traps() {
        use Instr::*;
        assert_eq!(
            fold(vec![I64Const(2), I64Const(3), Call(C.add)], C),
            vec![I64Const(5)]
        );
        // Overflow must still trap at run time.
        let over = vec![I64Const(i64::MAX), I64Const(1), Call(C.add)];
        assert_eq!(fold(over.clone(), C), over);
        let div0 = vec![I64Const(1), I64Const(0), Op(super::Op::I64DivS)];
        assert_eq!(fold(div0.clone(), C), div0);
        assert_eq!(
            fold(
                vec![
                    I32Const(1),
                    If(BlockType::Empty, vec![Nop], vec![Unreachable])
                ],
                C
            ),
            vec![Nop]
        );
        assert_eq!(fold(vec![Return, I32Const(1), Drop], C), vec![Return]);
        // Blocks nobody branches to are flattened; a branch further out
        // crosses fewer labels afterwards.
        let nested = vec![Block(
            BlockType::Empty,
            vec![Nop, Block(BlockType::Empty, vec![LocalGet(0), BrIf(2)])],
        )];
        assert_eq!(fold(nested, C), vec![Nop, LocalGet(0), BrIf(0)]);
        // A block that is branched to stays.
        let kept = vec![Block(BlockType::Empty, vec![LocalGet(0), BrIf(0), Nop])];
        assert_eq!(fold(kept.clone(), C), kept);
    }

    #[test]
    fn locals_share_slots_only_when_lifetimes_do_not_overlap() {
        use Instr::*;
        let func = |body: Vec<Instr>, locals: usize| Func {
            name: "f".into(),
            params: vec![],
            results: vec![],
            locals: vec![ValType::I32; locals],
            body,
            export: None,
        };
        // Two temporaries one after the other: one slot.
        let mut f = func(
            vec![
                I32Const(1),
                LocalSet(0),
                LocalGet(0),
                Drop,
                I32Const(2),
                LocalSet(1),
                LocalGet(1),
                Drop,
            ],
            2,
        );
        coalesce_locals(&mut f);
        assert_eq!(f.locals.len(), 1);
        // A counter set before a loop and a temporary inside it: two slots,
        // or the temporary would overwrite the counter.
        let mut f = func(
            vec![
                I32Const(0),
                LocalSet(0),
                Loop(
                    BlockType::Empty,
                    vec![
                        I32Const(5),
                        LocalSet(1),
                        LocalGet(1),
                        Drop,
                        LocalGet(0),
                        I32Const(1),
                        Op(super::Op::I32Add),
                        LocalSet(0),
                        Br(0),
                    ],
                ),
            ],
            2,
        );
        coalesce_locals(&mut f);
        assert_eq!(f.locals.len(), 2);
        // Read before written: relies on the zero start, never shared.
        let mut f = func(
            vec![
                LocalGet(0),
                Drop,
                I32Const(1),
                LocalSet(1),
                LocalGet(1),
                Drop,
            ],
            2,
        );
        coalesce_locals(&mut f);
        assert_eq!(f.locals.len(), 2);
        // First written in one arm of an `if`, read after it: the other arm
        // leaves the zero start, so it never shares a slot either.
        let mut f = func(
            vec![
                I32Const(1),
                LocalSet(0),
                LocalGet(0),
                Drop,
                I32Const(1),
                If(BlockType::Empty, vec![I32Const(1), LocalSet(1)], vec![]),
                LocalGet(1),
                Drop,
            ],
            2,
        );
        coalesce_locals(&mut f);
        assert_eq!(f.locals.len(), 2);
    }

    #[test]
    fn folded_nan_is_the_canonical_quiet_nan() {
        let zero = Instr::F64Const(0.0);
        let r = fold(vec![zero.clone(), zero, Instr::Op(Op::F64Div)], C);
        match r.as_slice() {
            [Instr::F64Const(v)] => assert_eq!(v.to_bits(), 0x7ff8_0000_0000_0000),
            other => panic!("not folded: {other:?}"),
        }
        assert_eq!(canonical_nan(-f64::NAN).to_bits(), 0x7ff8_0000_0000_0000);
        assert_eq!(canonical_nan(1.5).to_bits(), 1.5f64.to_bits());
    }
}
