// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Shrink-wrapping as an early-exit fast path (D80).
//!
//! A recursive function usually starts with a test whose one side returns
//! without calling anything: the base case. With the frame set up on entry,
//! that side still pays for the saves, the restores and the stack check. This
//! pass moves the frame past the test, without changing what any path computes:
//!
//! ```text
//!   before                       after
//!   E0: tests, br_if c           E':  copy of E0's tests, br_if c' X' | S
//!        X: ... return           X':  copy of the chain X, ending in return
//!        Y: ... calls ...        S:   br E0(parameters)       <- frame set up here
//!                                E0:  the original entry, now an ordinary block
//!                                X, Y, ...  unchanged
//! ```
//!
//! `E'` and `X'` are copies with fresh registers, made only of pure
//! instructions (no stores, no calls, nothing that can trap), so running them
//! and then letting `E0` do the same work again cannot be observed. The backend
//! sets the frame up at the start of `S`; the blocks before it run with no frame
//! and, because they contain no call, can use caller-saved registers only. The
//! backend checks that after allocation and drops the split if it does not hold.
//!
//! This is deliberately not general shrink-wrapping. The general form needs
//! live-range splitting, because a value computed before the frame (the
//! `left` of a tree walk) may live over the first call and then has to be in a
//! callee-saved register. A copy of a short, pure prefix avoids that: the values
//! of the fast path are never the values of the slow path.

use alloc::vec;
use alloc::vec::Vec;

use crate::dce::is_pure;
use crate::{Block, BlockId, Function, Inst, Reg, Terminator};
use varde_wasm::ValType;

/// Most instructions copied from the entry block.
const MAX_PREFIX: usize = 8;
/// Most blocks and instructions copied from the fast side.
const MAX_CHAIN: usize = 4;
const MAX_CHAIN_INSTS: usize = 8;
/// The integer argument registers of the backend: more parameters than this
/// arrive on the stack, which needs the frame.
const MAX_PARAMS: usize = 6;

pub(crate) struct Split {
    /// The function with the fast path in front. Block 0 is the new entry.
    pub fun: Function,
    /// The block that starts the framed region; the blocks before it are the
    /// frameless ones.
    pub frame_block: usize,
}

/// Renames registers while copying blocks. A register with no entry was not
/// defined by anything copied, so the copy cannot be made.
struct Renamer {
    map: Vec<Option<Reg>>,
    next: u32,
}

impl Renamer {
    fn fresh(&mut self, old: Reg) -> Reg {
        let r = Reg(self.next);
        self.next += 1;
        self.map[old.index()] = Some(r);
        r
    }

    fn get(&self, old: Reg) -> Option<Reg> {
        self.map.get(old.index()).copied().flatten()
    }

    fn all(&self, olds: &[Reg]) -> Option<Vec<Reg>> {
        olds.iter().map(|r| self.get(*r)).collect()
    }
}

fn registers(fun: &Function) -> usize {
    let mut n = 0;
    for b in &fun.blocks {
        for r in b.params.iter() {
            n = n.max(r.index() + 1);
        }
        for i in &b.insts {
            for r in i.src.iter().chain(&i.dst) {
                n = n.max(r.index() + 1);
            }
        }
        let mut see = |rs: &[Reg]| {
            for r in rs {
                n = n.max(r.index() + 1);
            }
        };
        match &b.term {
            Terminator::Br { args, .. } => see(args),
            Terminator::BrIf { cond, args, .. } => {
                see(args);
                see(&[*cond]);
            }
            Terminator::BrTable { index, args, .. } => {
                see(args);
                see(&[*index]);
            }
            Terminator::Return(v) => see(v),
            _ => {}
        }
    }
    n
}

/// The blocks of a short straight line of pure blocks that ends in `return`,
/// starting at `start`. `None` when it does not have that shape.
fn chain(fun: &Function, start: BlockId) -> Option<Vec<BlockId>> {
    let mut out: Vec<BlockId> = Vec::new();
    let mut insts = 0;
    let mut at = start;
    loop {
        // No loops, no re-entering the entry, and the entry is the block
        // that is being copied from.
        if at == 0 || out.contains(&at) || out.len() == MAX_CHAIN {
            return None;
        }
        let block = fun.blocks.get(at as usize)?;
        if !block.insts.iter().all(is_pure) {
            return None;
        }
        insts += block.insts.len();
        if insts > MAX_CHAIN_INSTS {
            return None;
        }
        out.push(at);
        match &block.term {
            Terminator::Return(_) => return Some(out),
            Terminator::Fall(next) => at = *next,
            Terminator::Br { target, .. } => at = *target,
            _ => return None,
        }
    }
}

fn copy_insts(src: &[Inst], rn: &mut Renamer) -> Option<Vec<Inst>> {
    let mut out = Vec::with_capacity(src.len());
    for inst in src {
        let s = rn.all(&inst.src)?;
        // Every register of the copy is written once, so a copy of a value is
        // the value: the new name stands for the old one and no `mov` is made.
        if matches!(inst.op, crate::Op::Copy) && inst.dst.len() == 1 && s.len() == 1 {
            rn.map[inst.dst[0].index()] = Some(s[0]);
            continue;
        }
        let dst = inst.dst.iter().map(|d| rn.fresh(*d)).collect();
        out.push(Inst {
            op: inst.op.clone(),
            src: s,
            dst,
            dst_ty: inst.dst_ty.clone(),
        });
    }
    Some(out)
}

/// Tries to put a frameless fast path in front of `fun`.
pub(crate) fn split(fun: &Function) -> Option<Split> {
    if fun.entry != 0 || fun.blocks.is_empty() {
        return None;
    }
    // Only a function that calls something has a frame worth postponing.
    if !fun
        .blocks
        .iter()
        .any(|b| b.insts.iter().any(|i| i.op.is_call()))
    {
        return None;
    }
    let e0 = &fun.blocks[0];
    // Integer parameters in registers only: the fast path cannot read the
    // stack, and floats have no caller-saved registers in this convention.
    if e0.params.len() > MAX_PARAMS
        || e0
            .param_types
            .iter()
            .any(|t| !matches!(t, ValType::I32 | ValType::I64))
        || e0.insts.len() > MAX_PREFIX
        || !e0.insts.iter().all(is_pure)
        || e0.insts.iter().any(|i| {
            i.dst_ty
                .iter()
                .any(|t| !matches!(t, ValType::I32 | ValType::I64))
        })
    {
        return None;
    }
    let Terminator::BrIf {
        cond,
        target,
        args,
        other,
    } = &e0.term
    else {
        return None;
    };
    if !args.is_empty() {
        return None;
    }
    // The side that returns early. A chain that holds floats is refused for
    // the same reason as above.
    let (fast_is_target, fast) =
        [(true, *target), (false, *other)]
            .into_iter()
            .find_map(|(is_target, start)| {
                let blocks = chain(fun, start)?;
                let ints = blocks.iter().all(|b| {
                    let blk = &fun.blocks[*b as usize];
                    blk.param_types
                        .iter()
                        .all(|t| matches!(t, ValType::I32 | ValType::I64))
                        && blk.insts.iter().all(|i| {
                            i.dst_ty
                                .iter()
                                .all(|t| matches!(t, ValType::I32 | ValType::I64))
                        })
                });
                // The first block is entered over a branch that carries no values.
                (ints && fun.blocks[start as usize].params.is_empty())
                    .then_some((is_target, blocks))
            })?;

    let mut rn = Renamer {
        map: vec![None; registers(fun)],
        next: registers(fun) as u32,
    };
    // E': the entry. Its parameters are the ABI's.
    let params: Vec<Reg> = e0.params.iter().map(|p| rn.fresh(*p)).collect();
    let prefix = copy_insts(&e0.insts, &mut rn)?;
    let cond = rn.get(*cond)?;

    // X': copies of the fast chain, in order. The copy is a straight line, so a
    // block's parameters are simply the values its predecessor passed: they
    // become other names for them and no `mov` is made at the edge.
    let base = 1usize;
    let mut copies: Vec<Block> = Vec::new();
    let mut incoming: Vec<Reg> = Vec::new();
    for (k, id) in fast.iter().enumerate() {
        let src = &fun.blocks[*id as usize];
        if src.params.len() != incoming.len() && k > 0 {
            return None;
        }
        for (p, a) in src.params.iter().zip(&incoming) {
            rn.map[p.index()] = Some(*a);
        }
        let insts = copy_insts(&src.insts, &mut rn)?;
        incoming = Vec::new();
        let term = match &src.term {
            Terminator::Return(values) => Terminator::Return(rn.all(values)?),
            Terminator::Fall(_) => Terminator::Fall((base + k + 1) as BlockId),
            Terminator::Br { args, .. } => {
                incoming = rn.all(args)?;
                Terminator::Br {
                    target: (base + k + 1) as BlockId,
                    args: Vec::new(),
                }
            }
            _ => return None,
        };
        copies.push(Block {
            params: Vec::new(),
            param_types: Vec::new(),
            insts,
            term,
        });
    }
    // The renamer hands out the copy's parameters before the arguments that
    // feed them are renamed, so the arguments above refer to the previous
    // block's registers, as they should.

    let s = (base + copies.len()) as BlockId;
    let shift = s + 1;
    let first_copy = base as BlockId;
    let entry_term = if fast_is_target {
        Terminator::BrIf {
            cond,
            target: first_copy,
            args: Vec::new(),
            other: s,
        }
    } else {
        Terminator::BrIf {
            cond,
            target: s,
            args: Vec::new(),
            other: first_copy,
        }
    };

    let mut blocks: Vec<Block> = Vec::new();
    blocks.push(Block {
        params: params.clone(),
        param_types: e0.param_types.clone(),
        insts: prefix,
        term: entry_term,
    });
    blocks.extend(copies);
    // S: the frame goes here, then the parameters go to the original entry.
    blocks.push(Block {
        params: Vec::new(),
        param_types: Vec::new(),
        insts: Vec::new(),
        term: Terminator::Br {
            target: shift,
            args: params,
        },
    });
    for b in &fun.blocks {
        blocks.push(Block {
            params: b.params.clone(),
            param_types: b.param_types.clone(),
            insts: b.insts.clone(),
            term: shifted(&b.term, shift),
        });
    }
    // The original entry is reached from `S` only when the copied test chose
    // the slow side, and the test is pure, so the original would choose the
    // same side again. When nothing else branches to it, it can go straight
    // there and the test is not made twice. (A branch back to the entry block
    // would need the real test, so then it stays.)
    let e0_at = shift as usize;
    let entered_elsewhere = blocks
        .iter()
        .enumerate()
        .any(|(i, b)| i != s as usize && crate::dce::successors(&b.term).contains(&shift));
    if !entered_elsewhere && let Terminator::BrIf { target, other, .. } = blocks[e0_at].term.clone()
    {
        let slow = if fast_is_target { other } else { target };
        blocks[e0_at].term = Terminator::Br {
            target: slow,
            args: Vec::new(),
        };
        // The side that returned early may now be unreachable.
        blocks = crate::prune(blocks).ok()?;
    }
    // The copied entry computes the same locals the original does, and the
    // slow path recomputes them, so most of what the copy writes is never read.
    crate::dce::eliminate(&mut blocks);
    Some(Split {
        fun: Function {
            index: fun.index,
            ty: fun.ty.clone(),
            entry: 0,
            blocks,
        },
        frame_block: s as usize,
    })
}

fn shifted(term: &Terminator, by: BlockId) -> Terminator {
    let m = |b: BlockId| b + by;
    match term {
        Terminator::Fall(t) => Terminator::Fall(m(*t)),
        Terminator::Br { target, args } => Terminator::Br {
            target: m(*target),
            args: args.clone(),
        },
        Terminator::BrIf {
            cond,
            target,
            args,
            other,
        } => Terminator::BrIf {
            cond: *cond,
            target: m(*target),
            args: args.clone(),
            other: m(*other),
        },
        Terminator::BrTable {
            index,
            targets,
            default,
            args,
        } => Terminator::BrTable {
            index: *index,
            targets: targets.iter().map(|t| m(*t)).collect(),
            default: m(*default),
            args: args.clone(),
        },
        Terminator::Return(v) => Terminator::Return(v.clone()),
        Terminator::Unreachable => Terminator::Unreachable,
    }
}
