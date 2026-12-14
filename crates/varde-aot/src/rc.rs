// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Reference counting that cancels out (V11 performance).
//!
//! The Varde compiler retains an object before it reads a field and releases it
//! afterwards, so `k[i].x` costs two header updates and a branch on each even
//! though nothing in between can drop the last other reference. This pass finds
//! the two helpers by what they do, not by their index, and removes a `retain`
//! and the `release` of the same object when no call, and no access to a
//! reference-count word, sits between them on the only path from one to the
//! other.
//!
//! "By what they do": each candidate (a function of one `i32` parameter that
//! returns nothing) is run on a small simulated memory. `retain` adds one to the
//! count at offset 0 unless it is 0 or at least 2^30 (immortal), and calls
//! nothing. `release` subtracts one in the same range while the count is above
//! 1, calls out when it is 1, and leaves an immortal object alone. Both ignore
//! the null reference.

use alloc::vec;
use alloc::vec::Vec;

use crate::opt::eval;
use crate::{Const, Function, Op, Program, Reg, Terminator};
use varde_wasm::instr::{LoadOp, StoreOp};

/// The references with a count at or above this are immortal.
const IMMORTAL: i32 = 1 << 30;

/// What running a helper on a simulated memory did.
struct Run {
    /// The word at the object's address afterwards.
    count: i32,
    /// How many calls it made.
    calls: usize,
    /// Whether it wrote any memory but the count.
    wrote_elsewhere: bool,
}

/// Runs `f(address)` with the count word of an object at `address` set to
/// `count`. `None` when the function does something the simulation does not
/// model (so it is not one of the helpers).
fn run(f: &Function, address: i32, count: i32) -> Option<Run> {
    let mut regs: Vec<Option<Const>> = vec![None; crate::opt::register_count(f)];
    let mut memory: Vec<(i32, i32)> = vec![(address, count)];
    let mut calls = 0;
    let mut wrote_elsewhere = false;
    let entry = &f.blocks[f.entry as usize];
    if entry.params.len() != 1 {
        return None;
    }
    regs[entry.params[0].index()] = Some(Const::I32(address));
    let mut at = f.entry as usize;
    for _ in 0..200 {
        let block = &f.blocks[at];
        for inst in &block.insts {
            let get = |regs: &Vec<Option<Const>>, r: Reg| regs.get(r.index()).copied().flatten();
            match &inst.op {
                Op::Const(c) => regs[inst.dst[0].index()] = Some(*c),
                Op::Copy => regs[inst.dst[0].index()] = Some(get(&regs, inst.src[0])?),
                Op::Num(op) => {
                    let args: Option<Vec<Const>> =
                        inst.src.iter().map(|r| get(&regs, *r)).collect();
                    regs[inst.dst[0].index()] = Some(eval(*op, &args?)?);
                }
                Op::Load(LoadOp::I32, m) => {
                    let Const::I32(base) = get(&regs, inst.src[0])? else {
                        return None;
                    };
                    let a = base.wrapping_add(m.offset as i32);
                    let v = memory.iter().find(|(x, _)| *x == a).map_or(0, |(_, v)| *v);
                    regs[inst.dst[0].index()] = Some(Const::I32(v));
                }
                Op::Store(StoreOp::I32, m) => {
                    let (Const::I32(base), Const::I32(v)) =
                        (get(&regs, inst.src[0])?, get(&regs, inst.src[1])?)
                    else {
                        return None;
                    };
                    let a = base.wrapping_add(m.offset as i32);
                    if a != address {
                        wrote_elsewhere = true;
                    }
                    match memory.iter_mut().find(|(x, _)| *x == a) {
                        Some(cell) => cell.1 = v,
                        None => memory.push((a, v)),
                    }
                }
                Op::Call(_) | Op::CallIndirect { .. } if inst.dst.is_empty() => calls += 1,
                _ => return None,
            }
        }
        let go = |regs: &mut Vec<Option<Const>>, target: u32, args: &[Reg]| -> Option<usize> {
            let params = &f.blocks[target as usize].params;
            if params.len() != args.len() {
                return None;
            }
            let values: Option<Vec<Const>> = args
                .iter()
                .map(|r| regs.get(r.index()).copied().flatten())
                .collect();
            for (p, v) in params.iter().zip(values?) {
                regs[p.index()] = Some(v);
            }
            Some(target as usize)
        };
        at = match &block.term {
            Terminator::Fall(t) => go(&mut regs, *t, &[])?,
            Terminator::Br { target, args } => go(&mut regs, *target, args)?,
            Terminator::BrIf {
                cond,
                target,
                args,
                other,
            } => {
                let Const::I32(c) = regs.get(cond.index()).copied().flatten()? else {
                    return None;
                };
                if c != 0 {
                    go(&mut regs, *target, args)?
                } else {
                    go(&mut regs, *other, &[])?
                }
            }
            Terminator::Return(values) if values.is_empty() => {
                let count = memory
                    .iter()
                    .find(|(x, _)| *x == address)
                    .map_or(0, |(_, v)| *v);
                return Some(Run {
                    count,
                    calls,
                    wrote_elsewhere,
                });
            }
            _ => return None,
        };
    }
    None
}

fn is_helper_shape(f: &Function) -> bool {
    f.ty.params.len() == 1 && f.ty.params[0] == varde_wasm::ValType::I32 && f.ty.results.is_empty()
}

/// The indices of the `retain` and `release` helpers, if the program has both.
pub fn find_helpers(program: &Program) -> Option<(u32, u32)> {
    let mut retain = None;
    let mut release = None;
    for f in &program.functions {
        if !is_helper_shape(f) {
            continue;
        }
        let at = 4096;
        let probe = |count: i32| run(f, at, count);
        let Some(null) = run(f, 0, 3) else { continue };
        if null.calls != 0 || null.wrote_elsewhere || null.count != 3 {
            continue;
        }
        let (Some(five), Some(one), Some(two), Some(immortal)) =
            (probe(5), probe(1), probe(2), probe(IMMORTAL))
        else {
            continue;
        };
        let untouched = |r: &Run, count: i32| r.count == count && r.calls == 0;
        let quiet = [&five, &one, &two, &immortal]
            .iter()
            .all(|r| !r.wrote_elsewhere);
        if !quiet || !untouched(&immortal, IMMORTAL) {
            continue;
        }
        let is_retain = five.count == 6
            && five.calls == 0
            && one.count == 2
            && one.calls == 0
            && two.count == 3
            && two.calls == 0;
        let is_release = five.count == 4
            && five.calls == 0
            && two.count == 1
            && two.calls == 0
            && one.calls >= 1;
        if is_retain && retain.is_none() {
            retain = Some(f.index);
        } else if is_release && release.is_none() {
            release = Some(f.index);
        }
    }
    Some((retain?, release?))
}

/// How many edges lead into each block.
fn predecessor_counts(f: &Function) -> Vec<u32> {
    let mut n = vec![0u32; f.blocks.len()];
    for b in &f.blocks {
        for t in crate::opt::successors(&b.term) {
            n[t as usize] += 1;
        }
    }
    n[f.entry as usize] += 1;
    n
}

/// A block that does nothing but trap.
fn is_trap(f: &Function, b: u32) -> bool {
    let block = &f.blocks[b as usize];
    matches!(block.term, Terminator::Unreachable)
        && block.insts.iter().all(|i| matches!(i.op, Op::Unreachable))
}

/// Looks for the `release` that cancels the `retain` at `(block, index)`:
/// returns where it is. The path may pass only through blocks with one
/// predecessor, and the branches on it may only lead to a trap.
fn partner(
    f: &Function,
    preds: &[u32],
    (block, index): (usize, usize),
    helpers: (u32, u32),
    taken: &[(usize, usize)],
) -> Option<(usize, usize)> {
    let (retain, release) = helpers;
    let mut alias: Vec<Reg> = vec![f.blocks[block].insts[index].src[0]];
    let mut at = block;
    let mut from = index + 1;
    let mut seen = vec![block];
    loop {
        let b = &f.blocks[at];
        for (k, inst) in b.insts.iter().enumerate().skip(from) {
            match &inst.op {
                Op::Call(h) if *h == retain => {}
                Op::Call(h) if *h == release && alias.contains(&inst.src[0]) => {
                    return (!taken.contains(&(at, k))).then_some((at, k));
                }
                // Anything else that calls out could drop the last other reference.
                op if op.is_call() => return None,
                Op::MemoryCopy | Op::MemoryFill => return None,
                // A reference-count word is read or written at offset 0.
                Op::Load(LoadOp::I32, m) | Op::Store(StoreOp::I32, m) if m.offset == 0 => {
                    return None;
                }
                Op::Copy => {
                    let (d, s) = (inst.dst[0], inst.src[0]);
                    alias.retain(|r| *r != d);
                    if alias.contains(&s) {
                        alias.push(d);
                    }
                }
                _ => alias.retain(|r| !inst.dst.contains(r)),
            }
            if alias.is_empty() {
                return None;
            }
        }
        let next = match &b.term {
            Terminator::Fall(t) => *t,
            Terminator::Br { target, args } if args.is_empty() => *target,
            Terminator::BrIf {
                target,
                args,
                other,
                ..
            } if args.is_empty() => {
                if is_trap(f, *target) {
                    *other
                } else if is_trap(f, *other) {
                    *target
                } else {
                    return None;
                }
            }
            _ => return None,
        };
        if preds[next as usize] != 1 || seen.contains(&(next as usize)) {
            return None;
        }
        seen.push(next as usize);
        if seen.len() > 8 {
            return None;
        }
        at = next as usize;
        from = 0;
    }
}

/// Removes the cancelling `retain`/`release` pairs of every function but the
/// helpers; true if it removed any.
pub fn cancel_pairs(program: &mut Program) -> bool {
    let Some(helpers) = find_helpers(program) else {
        return false;
    };
    let mut changed = false;
    for f in &mut program.functions {
        if f.index == helpers.0 || f.index == helpers.1 {
            continue;
        }
        loop {
            let preds = predecessor_counts(f);
            let mut remove: Vec<(usize, usize)> = Vec::new();
            for (b, block) in f.blocks.iter().enumerate() {
                for (i, inst) in block.insts.iter().enumerate() {
                    if matches!(inst.op, Op::Call(h) if h == helpers.0)
                        && !remove.contains(&(b, i))
                        && let Some(p) = partner(f, &preds, (b, i), helpers, &remove)
                    {
                        remove.push((b, i));
                        remove.push(p);
                    }
                }
            }
            if remove.is_empty() {
                break;
            }
            changed = true;
            remove.sort_unstable_by(|a, b| b.cmp(a));
            for (b, i) in remove {
                f.blocks[b].insts.remove(i);
            }
        }
    }
    changed
}
