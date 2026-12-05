// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Dead-store elimination over the block graph (V10 follow-up to D60/D61).
//!
//! The front end writes every local back to its canonical register at the end
//! of a block and starts every declared local as a constant zero. Many of those
//! writes are never read: a local that every path overwrites before reading
//! still costs a `mov`, and it keeps a callee-saved register alive, which the
//! prologue and epilogue then save and restore on every call. This pass finds
//! them with a liveness analysis and removes
//!
//! - instructions that have no effect except writing registers nobody reads,
//!   and
//! - block parameters nobody reads, together with the argument every edge
//!   passes for them.
//!
//! Registers are not in SSA form (a local has several definitions), so
//! liveness is the classic backward dataflow over the blocks. An instruction
//! that can trap, touches memory or calls is never removed, and neither is a
//! parameter of the entry block (it belongs to the calling convention) or of a
//! block that a `br_table` targets (all arms share one argument list).

use alloc::vec;
use alloc::vec::Vec;

use crate::{Block, BlockId, Inst, Op, Reg, Terminator};

/// Above this many (block x register) bits the analysis is skipped: the
/// bitsets would cost more than the pass can win.
const MAX_BITS: usize = 1 << 28;

/// Rounds of "remove, then recompute liveness". Removing a copy can make its
/// source dead, so one round is not always enough.
const MAX_ROUNDS: usize = 8;

/// A set of registers.
#[derive(Clone, PartialEq)]
struct Bits(Vec<u64>);

impl Bits {
    fn new(n: usize) -> Bits {
        Bits(vec![0; n.div_ceil(64)])
    }
    fn get(&self, r: Reg) -> bool {
        let i = r.index();
        self.0[i / 64] >> (i % 64) & 1 != 0
    }
    fn set(&mut self, r: Reg) {
        let i = r.index();
        self.0[i / 64] |= 1 << (i % 64);
    }
    fn clear(&mut self, r: Reg) {
        let i = r.index();
        self.0[i / 64] &= !(1 << (i % 64));
    }
    /// Adds `other`; true when something new came in.
    fn union(&mut self, other: &Bits) -> bool {
        let mut changed = false;
        for (a, b) in self.0.iter_mut().zip(&other.0) {
            let merged = *a | *b;
            changed |= merged != *a;
            *a = merged;
        }
        changed
    }
}

/// True for an instruction that only reads registers and writes registers.
pub(crate) fn is_pure(inst: &Inst) -> bool {
    match inst.op {
        Op::Const(_) | Op::Copy | Op::GlobalGet(_) | Op::MemorySize => true,
        // Integer division and remainder trap on zero and overflow, and the
        // non-saturating truncations trap on NaN and out-of-range values.
        Op::Num(op) => !matches!(op, 0x6D..=0x70 | 0x7F..=0x82 | 0xA8..=0xAB | 0xAE..=0xB1),
        _ => false,
    }
}

/// The edges of a terminator: each target with the arguments it receives.
fn edges(term: &Terminator) -> Vec<(BlockId, &[Reg])> {
    match term {
        Terminator::Fall(t) => vec![(*t, &[][..])],
        Terminator::Br { target, args } => vec![(*target, args.as_slice())],
        Terminator::BrIf {
            target,
            args,
            other,
            ..
        } => vec![(*target, args.as_slice()), (*other, &[][..])],
        Terminator::BrTable {
            targets,
            default,
            args,
            ..
        } => targets
            .iter()
            .chain(core::iter::once(default))
            .map(|t| (*t, args.as_slice()))
            .collect(),
        Terminator::Return(_) | Terminator::Unreachable => Vec::new(),
    }
}

/// The registers a terminator reads besides edge arguments.
fn direct_uses(term: &Terminator, out: &mut Vec<Reg>) {
    match term {
        Terminator::BrIf { cond, .. } => out.push(*cond),
        Terminator::BrTable { index, .. } => out.push(*index),
        Terminator::Return(values) => out.extend_from_slice(values),
        _ => {}
    }
}

/// What reaches the end of `block` from its successors, plus what the
/// terminator itself reads.
fn live_out(blocks: &[Block], live_in: &[Bits], block: &Block, n: usize) -> Bits {
    let mut live = Bits::new(n);
    for (target, args) in edges(&block.term) {
        let t = &blocks[target as usize];
        let incoming = &live_in[target as usize];
        // The target's parameters are written by the edge, so they do not
        // flow further back; the arguments feeding live ones do.
        let mut through = incoming.clone();
        for p in &t.params {
            through.clear(*p);
        }
        live.union(&through);
        for (p, a) in t.params.iter().zip(args) {
            if incoming.get(*p) {
                live.set(*a);
            }
        }
    }
    let mut direct = Vec::new();
    direct_uses(&block.term, &mut direct);
    for r in direct {
        live.set(r);
    }
    live
}

/// Liveness at the start of every block, to a fixed point.
fn liveness(blocks: &[Block], n: usize) -> Vec<Bits> {
    let mut live_in = vec![Bits::new(n); blocks.len()];
    loop {
        let mut changed = false;
        for (i, block) in blocks.iter().enumerate().rev() {
            let mut live = live_out(blocks, &live_in, block, n);
            for inst in block.insts.iter().rev() {
                for d in &inst.dst {
                    live.clear(*d);
                }
                for s in &inst.src {
                    live.set(*s);
                }
            }
            changed |= live_in[i].union(&live);
        }
        if !changed {
            return live_in;
        }
    }
}

/// Removes dead pure instructions and dead block parameters. The register
/// count `n` is one past the highest register in use.
pub(crate) fn eliminate(blocks: &mut [Block]) {
    let n = blocks
        .iter()
        .flat_map(|b| {
            let params = b.params.iter().copied();
            let insts = b
                .insts
                .iter()
                .flat_map(|i| i.dst.iter().chain(&i.src).copied());
            params.chain(insts)
        })
        .map(|r| r.index() + 1)
        .max()
        .unwrap_or(0)
        .max(
            blocks
                .iter()
                .flat_map(|b| {
                    let mut v = Vec::new();
                    direct_uses(&b.term, &mut v);
                    for (_, args) in edges(&b.term) {
                        v.extend_from_slice(args);
                    }
                    v
                })
                .map(|r| r.index() + 1)
                .max()
                .unwrap_or(0),
        );
    if n == 0 || blocks.len().saturating_mul(n) > MAX_BITS {
        return;
    }
    for _ in 0..MAX_ROUNDS {
        let live_in = liveness(blocks, n);
        let mut removed = false;
        for i in 0..blocks.len() {
            let mut live = live_out(blocks, &live_in, &blocks[i], n);
            let mut keep: Vec<bool> = vec![true; blocks[i].insts.len()];
            for (k, inst) in blocks[i].insts.iter().enumerate().rev() {
                if is_pure(inst) && inst.dst.iter().all(|d| !live.get(*d)) {
                    keep[k] = false;
                    removed = true;
                    continue;
                }
                for d in &inst.dst {
                    live.clear(*d);
                }
                for s in &inst.src {
                    live.set(*s);
                }
            }
            let mut k = 0;
            blocks[i].insts.retain(|_| {
                k += 1;
                keep[k - 1]
            });
        }
        if !removed {
            break;
        }
    }
    drop_dead_params(blocks, n);
}

/// Removes the parameters nobody reads, and the matching edge arguments.
fn drop_dead_params(blocks: &mut [Block], n: usize) {
    let live_in = liveness(blocks, n);
    let mut shared = vec![false; blocks.len()];
    for b in blocks.iter() {
        if let Terminator::BrTable {
            targets, default, ..
        } = &b.term
        {
            for t in targets.iter().chain(core::iter::once(default)) {
                shared[*t as usize] = true;
            }
        }
    }
    // For each block (not the entry), which parameter positions are dead.
    let mut dead: Vec<Vec<usize>> = vec![Vec::new(); blocks.len()];
    for (i, b) in blocks.iter().enumerate().skip(1) {
        if shared[i] {
            continue;
        }
        for (j, p) in b.params.iter().enumerate() {
            if !live_in[i].get(*p) {
                dead[i].push(j);
            }
        }
    }
    for b in blocks.iter_mut() {
        match &mut b.term {
            Terminator::Br { target, args } | Terminator::BrIf { target, args, .. } => {
                let mut j = 0;
                let drop = &dead[*target as usize];
                args.retain(|_| {
                    j += 1;
                    !drop.contains(&(j - 1))
                });
            }
            _ => {}
        }
    }
    for (i, b) in blocks.iter_mut().enumerate() {
        if dead[i].is_empty() {
            continue;
        }
        let mut j = 0;
        b.params.retain(|_| {
            j += 1;
            !dead[i].contains(&(j - 1))
        });
        let mut j = 0;
        b.param_types.retain(|_| {
            j += 1;
            !dead[i].contains(&(j - 1))
        });
    }
}

/// The blocks a terminator can continue in.
pub(crate) fn successors(term: &Terminator) -> Vec<BlockId> {
    edges(term).into_iter().map(|(t, _)| t).collect()
}
