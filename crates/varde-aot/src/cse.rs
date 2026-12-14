// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Common subexpressions and known branch conditions along a chain of blocks
//! (V11 performance).
//!
//! `liste[j].v` checks the index against the length, loads the element and
//! reads the field; the next access does the same, in the next block, because
//! the bounds check ends the previous one. This pass follows a block into its
//! only successor and remembers there what was computed: an operation or a
//! load whose operands were not redefined and no store or call intervened is
//! not done again (it becomes a copy of the first result), and a branch on a
//! condition that was already tested on the way in becomes a jump (the
//! condition's value is known to be 0 or 1, so a repeated test of it is
//! replaced by that constant and `fold` finishes the job).
//!
//! A register is not in SSA form, so every fact is dropped when one of the
//! registers it mentions is written. Only a block with exactly one predecessor
//! inherits anything; the others start empty.

use alloc::vec;
use alloc::vec::Vec;

use varde_wasm::instr::LoadOp;

use crate::{BlockId, Const, Function, Inst, Op, Reg, Terminator};

/// Most expressions remembered at once.
const LIMIT: usize = 96;

#[derive(Clone, PartialEq)]
enum Key {
    Num(u8, Vec<Reg>),
    Load(LoadOp, u32, Reg),
}

#[derive(Clone, Default)]
struct State {
    /// `(r, root)`: `r` holds the same value as `root`.
    alias: Vec<(Reg, Reg)>,
    /// Expressions and the register that holds each one's value.
    exprs: Vec<(Key, Reg)>,
    /// Registers known to be a constant `i32` (a tested condition).
    facts: Vec<(Reg, i32)>,
}

impl State {
    fn root(&self, r: Reg) -> Reg {
        self.alias
            .iter()
            .rev()
            .find(|(d, _)| *d == r)
            .map_or(r, |(_, s)| *s)
    }

    /// `d` is about to be written: nothing known about it holds any more.
    fn forget(&mut self, d: Reg) {
        self.alias.retain(|(a, b)| *a != d && *b != d);
        self.exprs.retain(|(k, v)| {
            *v != d
                && match k {
                    Key::Num(_, srcs) => !srcs.contains(&d),
                    Key::Load(_, _, s) => *s != d,
                }
        });
        self.facts.retain(|(r, _)| *r != d);
    }

    /// A write to memory: every remembered load is out of date, except those
    /// the write provably leaves alone: when the module keeps memory typed
    /// (`typed`) the loads of the other class (float or integer) than a
    /// store's, and in any module the loads through the same address register
    /// whose bytes do not overlap the store's.
    fn forget_memory(&mut self, store: Option<Written>, typed: bool) {
        self.exprs.retain(|(k, _)| match (k, &store) {
            (Key::Load(kind, offset, base), Some(w)) => {
                (typed && w.float != is_float_load(*kind))
                    || (*base == w.base
                        && (u64::from(*offset) + load_width(*kind) <= w.start
                            || w.end <= u64::from(*offset)))
            }
            (Key::Load(..), None) => false,
            _ => true,
        });
    }

    /// Whether `r` was computed by a comparison in this chain, so it is 0 or 1.
    fn is_boolean(&self, r: Reg) -> bool {
        self.exprs.iter().any(|(k, v)| {
            *v == r
                && matches!(k, Key::Num(op, _)
                    if (0x45..=0x66).contains(op) || (0xF0..=0xF2).contains(op))
        })
    }

    fn fact(&self, r: Reg) -> Option<i32> {
        self.facts.iter().find(|(x, _)| *x == r).map(|(_, v)| *v)
    }
}

/// `canon[r]` is the first register that holds the same constant as `r` (and
/// `r` itself for everything else), so `x << 8` computed with two different
/// registers that both hold 8 is still one expression.
fn key_of(inst: &Inst, canon: &[Reg]) -> Option<Key> {
    let c = |r: Reg| canon.get(r.index()).copied().unwrap_or(r);
    match &inst.op {
        Op::Num(op) if inst.dst.len() == 1 => {
            Some(Key::Num(*op, inst.src.iter().map(|r| c(*r)).collect()))
        }
        Op::Load(kind, m) => Some(Key::Load(*kind, m.offset, c(inst.src[0]))),
        _ => None,
    }
}

/// A store as far as the remembered loads are concerned.
struct Written {
    float: bool,
    /// The (canonical) register holding its address, and the byte range it
    /// writes relative to that register.
    base: Reg,
    start: u64,
    end: u64,
}

fn load_width(kind: varde_wasm::instr::LoadOp) -> u64 {
    use varde_wasm::instr::LoadOp::*;
    match kind {
        I32S8 | I32U8 | I64S8 | I64U8 => 1,
        I32S16 | I32U16 | I64S16 | I64U16 => 2,
        I32 | F32 | I64S32 | I64U32 => 4,
        I64 | F64 => 8,
    }
}

fn store_width(kind: varde_wasm::instr::StoreOp) -> u64 {
    use varde_wasm::instr::StoreOp::*;
    match kind {
        I32_8 | I64_8 => 1,
        I32_16 | I64_16 => 2,
        I32 | F32 | I64_32 => 4,
        I64 | F64 => 8,
    }
}

fn is_float_load(kind: varde_wasm::instr::LoadOp) -> bool {
    matches!(
        kind,
        varde_wasm::instr::LoadOp::F32 | varde_wasm::instr::LoadOp::F64
    )
}

fn writes_memory(op: &Op) -> bool {
    matches!(
        op,
        Op::Store(..)
            | Op::Call(_)
            | Op::CallIndirect { .. }
            | Op::MemoryGrow
            | Op::MemoryCopy
            | Op::MemoryFill
    )
}

/// Runs the pass over one function; true if it changed anything.
///
/// With `typed`, the module keeps its memory typed (`Target::X86_64Typed`): a
/// float store leaves remembered integer loads valid and the other way round.
pub fn run(f: &mut Function, typed: bool) -> bool {
    let n = f.blocks.len();
    let mut preds = vec![0u32; n];
    let mut parent: Vec<Option<BlockId>> = vec![None; n];
    for (b, block) in f.blocks.iter().enumerate() {
        for t in crate::opt::successors(&block.term) {
            preds[t as usize] += 1;
            parent[t as usize] = Some(b as BlockId);
        }
    }
    preds[f.entry as usize] += 1;

    // Depth-first order from the entry: a block comes after its only predecessor.
    let mut order = Vec::with_capacity(n);
    let mut seen = vec![false; n];
    let mut stack = vec![f.entry];
    while let Some(b) = stack.pop() {
        if core::mem::replace(&mut seen[b as usize], true) {
            continue;
        }
        order.push(b);
        for t in crate::opt::successors(&f.blocks[b as usize].term)
            .into_iter()
            .rev()
        {
            stack.push(t);
        }
    }

    // Registers that hold the same constant everywhere share one name in keys.
    let regs = crate::opt::register_count(f);
    let known = crate::opt::global_constants(f, regs);
    let mut canon: Vec<Reg> = (0..regs as u32).map(Reg).collect();
    for r in 0..regs {
        if let Some(c) = known[r]
            && let Some(first) = (0..r).find(|q| known[*q] == Some(c))
        {
            canon[r] = Reg(first as u32);
        }
    }

    let mut exit: Vec<Option<State>> = vec![None; n];
    let mut changed = false;
    for b in order {
        let mut st = State::default();
        if preds[b as usize] == 1
            && let Some(p) = parent[b as usize]
            && let Some(ps) = &exit[p as usize]
        {
            st = ps.clone();
            // What the edge from `p` tells.
            match &f.blocks[p as usize].term {
                Terminator::BrIf {
                    cond,
                    target,
                    other,
                    args,
                } => {
                    let c = st.root(*cond);
                    if *target == b && *other != b {
                        // "Not zero" is exactly 1 only for a comparison.
                        if st.is_boolean(c) {
                            st.facts.push((c, 1));
                        }
                        enter(&mut st, f, b, args);
                    } else if *other == b && *target != b {
                        st.facts.push((c, 0));
                    }
                }
                Terminator::Br { args, .. } => enter(&mut st, f, b, args),
                _ => {}
            }
        }
        let block = &mut f.blocks[b as usize];
        for inst in &mut block.insts {
            for s in &mut inst.src {
                let r = st.root(*s);
                if r != *s {
                    *s = r;
                    changed = true;
                }
            }
            if let Some(key) = key_of(inst, &canon) {
                let hit = st.exprs.iter().find(|(k, _)| *k == key).map(|(_, v)| *v);
                if let Some(v) = hit {
                    let replacement = match st.fact(v) {
                        Some(c) if matches!(inst.dst_ty[0], varde_wasm::ValType::I32) => {
                            Op::Const(Const::I32(c))
                        }
                        _ => Op::Copy,
                    };
                    let is_const = matches!(replacement, Op::Const(_));
                    inst.op = replacement;
                    inst.src = if is_const { Vec::new() } else { vec![v] };
                    changed = true;
                } else {
                    let d = inst.dst[0];
                    st.forget(d);
                    if !inst.src.contains(&d) {
                        if st.exprs.len() >= LIMIT {
                            st.exprs.remove(0);
                        }
                        st.exprs.push((key, d));
                    }
                    continue;
                }
            }
            match inst.op {
                Op::Copy => {
                    let (d, s) = (inst.dst[0], inst.src[0]);
                    st.forget(d);
                    if d != s {
                        st.alias.push((d, s));
                        if let Some(v) = st.fact(s) {
                            st.facts.push((d, v));
                        }
                    }
                }
                _ => {
                    for d in &inst.dst {
                        st.forget(*d);
                    }
                    if writes_memory(&inst.op) {
                        let written = match &inst.op {
                            Op::Store(kind, m) => Some(Written {
                                float: matches!(
                                    kind,
                                    varde_wasm::instr::StoreOp::F32
                                        | varde_wasm::instr::StoreOp::F64
                                ),
                                base: canon
                                    .get(inst.src[0].index())
                                    .copied()
                                    .unwrap_or(inst.src[0]),
                                start: u64::from(m.offset),
                                end: u64::from(m.offset) + store_width(*kind),
                            }),
                            _ => None,
                        };
                        st.forget_memory(written, typed);
                    }
                }
            }
        }
        // The terminator reads through the aliases too.
        let mut rewrite = |r: &mut Reg| {
            let x = st.root(*r);
            if x != *r {
                *r = x;
                changed = true;
            }
        };
        match &mut block.term {
            Terminator::Br { args, .. } | Terminator::Return(args) => {
                args.iter_mut().for_each(&mut rewrite);
            }
            Terminator::BrIf { cond, args, .. } => {
                rewrite(cond);
                args.iter_mut().for_each(&mut rewrite);
            }
            Terminator::BrTable { index, args, .. } => {
                rewrite(index);
                args.iter_mut().for_each(&mut rewrite);
            }
            Terminator::Fall(_) | Terminator::Unreachable => {}
        }
        exit[b as usize] = Some(st);
    }
    changed
}

/// The edge into `b` writes its parameters from `args` at once.
fn enter(st: &mut State, f: &Function, b: BlockId, args: &[Reg]) {
    let params = &f.blocks[b as usize].params;
    if params.len() != args.len() {
        return;
    }
    let roots: Vec<Reg> = args.iter().map(|a| st.root(*a)).collect();
    let facts: Vec<Option<i32>> = roots.iter().map(|r| st.fact(*r)).collect();
    for p in params {
        st.forget(*p);
    }
    for ((p, r), fact) in params.iter().zip(roots).zip(facts) {
        if *p != r {
            st.alias.push((*p, r));
            if let Some(v) = fact {
                st.facts.push((*p, v));
            }
        }
    }
}
