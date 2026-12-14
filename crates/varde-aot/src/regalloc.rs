// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Register allocation (V7 task 2, D42).
//!
//! Every virtual register gets a machine register or a frame slot. Liveness is
//! computed over the control-flow graph of `Function`, intervals are extended
//! conservatively across block boundaries, and a linear scan assigns the
//! registers. When no register is free the interval that ends last gives up
//! its register (or the new one takes a slot), which keeps the spill count
//! low without a graph-colouring pass.
//!
//! Integers and floats have separate register files; a value's class comes
//! from its type. Two values whose intervals overlap never share a register.

use alloc::vec;
use alloc::vec::Vec;

use crate::{BlockId, Function, Reg, Terminator};
use varde_wasm::ValType;

/// Integer registers the backends may use. `rax`, `rcx`, `rdx` and `r11`
/// are scratch (division, shift counts, addresses) and `r15` holds the
/// instance pointer, so nine are left for allocation (D43).
pub const INT_REGISTERS: usize = 9;
/// Float registers the backends may use.
pub const FLOAT_REGISTERS: usize = 14;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct PhysReg(pub u8);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    Int,
    Float,
}

impl Class {
    pub fn of(ty: ValType) -> Class {
        match ty {
            ValType::I32 | ValType::I64 => Class::Int,
            ValType::F32 | ValType::F64 => Class::Float,
        }
    }
}

/// The live range of one virtual register, in instruction positions. Both
/// ends are inclusive and a terminator counts as one position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Interval {
    pub start: u32,
    pub end: u32,
}

impl Interval {
    pub fn overlaps(&self, other: &Interval) -> bool {
        self.start <= other.end && other.start <= self.end
    }
}

/// The stack frame of one function.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FrameLayout {
    /// Size in bytes, a multiple of 16.
    pub size: u32,
    /// Bytes used by spilled values.
    pub slots: u32,
}

/// Where each virtual register lives.
#[derive(Debug, Clone, PartialEq)]
pub struct Allocation {
    pub regs: Vec<Option<PhysReg>>,
    pub slots: Vec<Option<u32>>,
    pub intervals: Vec<Interval>,
    pub types: Vec<ValType>,
    pub frame: FrameLayout,
}

impl Allocation {
    pub fn reg(&self, r: Reg) -> Option<PhysReg> {
        self.regs.get(r.0 as usize).copied().flatten()
    }

    pub fn slot(&self, r: Reg) -> Option<u32> {
        self.slots.get(r.0 as usize).copied().flatten()
    }

    pub fn class_of(&self, r: Reg) -> Class {
        Class::of(self.types[r.0 as usize])
    }

    /// The number of virtual registers that went to the frame.
    pub fn spilled(&self) -> usize {
        self.slots.iter().filter(|s| s.is_some()).count()
    }
}

fn succs(fun: &Function, b: BlockId) -> Vec<BlockId> {
    match &fun.blocks[b as usize].term {
        Terminator::Fall(t) => vec![*t],
        Terminator::Br { target, .. } => vec![*target],
        Terminator::BrIf { target, other, .. } => vec![*target, *other],
        Terminator::BrTable {
            targets, default, ..
        } => {
            let mut out = targets.clone();
            out.push(*default);
            out
        }
        Terminator::Return(_) | Terminator::Unreachable => Vec::new(),
    }
}

fn set(bits: &mut [u64], r: Reg) {
    let i = r.0 as usize;
    bits[i / 64] |= 1 << (i % 64);
}

fn get(bits: &[u64], i: usize) -> bool {
    bits[i / 64] & (1 << (i % 64)) != 0
}

fn use_reg(used: &mut [u64], defined: &[u64], r: Reg) {
    if !get(defined, r.0 as usize) {
        set(used, r);
    }
}

fn union(dst: &mut [u64], src: &[u64]) {
    for (d, s) in dst.iter_mut().zip(src) {
        *d |= *s;
    }
}

fn note_type(types: &mut Vec<ValType>, n_regs: &mut usize, r: Reg, ty: ValType) {
    let i = r.0 as usize;
    if types.len() <= i {
        types.resize(i + 1, ValType::I32);
    }
    types[i] = ty;
    *n_regs = (*n_regs).max(i + 1);
}

/// Allocates registers and frame slots for one lowered function.
pub fn allocate(fun: &Function) -> Allocation {
    allocate_with(fun, INT_REGISTERS, FLOAT_REGISTERS)
}

/// The same, with a given number of registers per class. A backend that keeps
/// float values in the frame only passes zero float registers, which turns
/// every float value into a slot.
pub fn allocate_with(fun: &Function, int_registers: usize, float_registers: usize) -> Allocation {
    allocate_pools(fun, int_registers, float_registers, 0)
}

/// The same, with `volatile` extra integer registers that a call destroys.
/// They are numbered after the callee-saved ones (`PhysReg(int_registers)` and
/// up) and only go to values no call can destroy (see `crosses_call` below for
/// the exact rule), so a value never has to survive a call in a register the
/// callee may overwrite. With
/// `volatile == 0` the result is the same as before the pool existed.
pub fn allocate_pools(
    fun: &Function,
    int_registers: usize,
    float_registers: usize,
    volatile: usize,
) -> Allocation {
    allocate_classes(fun, int_registers, float_registers, volatile, 0)
}

/// The same, with `float_volatile` float registers a call destroys, numbered
/// after the `float_registers` preserved ones and given, like the integer ones,
/// only to values no call can destroy.
pub fn allocate_classes(
    fun: &Function,
    int_registers: usize,
    float_registers: usize,
    volatile: usize,
    float_volatile: usize,
) -> Allocation {
    allocate_reusing(
        fun,
        int_registers,
        float_registers,
        volatile,
        float_volatile,
        &|_| false,
    )
}

/// The same, where `reuse(inst)` says an instruction reads all its operands
/// before it writes its result and so may give its result the register of its
/// first operand when that operand is not needed afterwards (`add x, y` in
/// place instead of `mov x', x; add x', y`). The default allocator never does
/// this: it counts an operand as live through the instruction that reads it.
pub fn allocate_reusing(
    fun: &Function,
    int_registers: usize,
    float_registers: usize,
    volatile: usize,
    float_volatile: usize,
    reuse: &dyn Fn(&crate::Inst) -> bool,
) -> Allocation {
    let n_blocks = fun.blocks.len();
    let mut n_regs = 0usize;
    let mut types: Vec<ValType> = Vec::new();
    for block in &fun.blocks {
        for (r, ty) in block.params.iter().zip(&block.param_types) {
            note_type(&mut types, &mut n_regs, *r, *ty);
        }
        for inst in &block.insts {
            for (r, ty) in inst.dst.iter().zip(&inst.dst_ty) {
                note_type(&mut types, &mut n_regs, *r, *ty);
            }
        }
    }
    // A register that is only read (a constant the backend folds into an
    // immediate and no longer defines) still needs a place in the tables.
    for block in &fun.blocks {
        for inst in &block.insts {
            for r in &inst.src {
                n_regs = n_regs.max(r.index() + 1);
            }
        }
    }
    if types.len() < n_regs {
        types.resize(n_regs, ValType::I32);
    }
    let words = n_regs.div_ceil(64).max(1);
    // Instruction positions: a block's instructions then its terminator.
    let mut block_start = vec![0u32; n_blocks];
    let mut block_end = vec![0u32; n_blocks];
    let mut pos = 0u32;
    for b in 0..n_blocks {
        block_start[b] = pos;
        pos += fun.blocks[b].insts.len() as u32;
        block_end[b] = pos;
        pos += 1;
    }

    // `used` holds the upward-exposed uses of each block: a register counts
    // only when it is read before being defined in the same block. Counting
    // every use would make values live all the way back to the entry and
    // spill everything.
    let mut used = vec![vec![0u64; words]; n_blocks];
    let mut defined = vec![vec![0u64; words]; n_blocks];
    for (b, block) in fun.blocks.iter().enumerate() {
        for (r, _) in block.params.iter().zip(&block.param_types) {
            set(&mut defined[b], *r);
        }
        for inst in &block.insts {
            for r in &inst.src {
                use_reg(&mut used[b], &defined[b], *r);
            }
            for r in &inst.dst {
                set(&mut defined[b], *r);
            }
        }
        match &block.term {
            Terminator::Fall(_) => {}
            Terminator::Br { args, .. } => {
                for r in args {
                    use_reg(&mut used[b], &defined[b], *r);
                }
            }
            Terminator::BrIf { cond, args, .. } => {
                use_reg(&mut used[b], &defined[b], *cond);
                for r in args {
                    use_reg(&mut used[b], &defined[b], *r);
                }
            }
            Terminator::BrTable { index, args, .. } => {
                use_reg(&mut used[b], &defined[b], *index);
                for r in args {
                    use_reg(&mut used[b], &defined[b], *r);
                }
            }
            Terminator::Return(args) => {
                for r in args {
                    use_reg(&mut used[b], &defined[b], *r);
                }
            }
            Terminator::Unreachable => {}
        }
    }

    // Backward liveness until nothing changes.
    let mut live_in = vec![vec![0u64; words]; n_blocks];
    let mut live_out = vec![vec![0u64; words]; n_blocks];
    loop {
        let mut changed = false;
        for b in (0..n_blocks).rev() {
            let mut out = vec![0u64; words];
            for s in succs(fun, b as BlockId) {
                union(&mut out, &live_in[s as usize]);
            }
            let mut inn = used[b].clone();
            for w in 0..words {
                inn[w] |= out[w] & !defined[b][w];
            }
            if inn != live_in[b] || out != live_out[b] {
                live_in[b] = inn;
                live_out[b] = out;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    let mut start = vec![u32::MAX; n_regs];
    let mut end = vec![0u32; n_regs];
    let mut has_def = vec![false; n_regs];
    for (b, block) in fun.blocks.iter().enumerate() {
        for (r, _) in block.params.iter().zip(&block.param_types) {
            let i = r.0 as usize;
            start[i] = start[i].min(block_start[b]);
            end[i] = end[i].max(block_start[b]);
            has_def[i] = true;
        }
        for (k, inst) in block.insts.iter().enumerate() {
            let at = block_start[b] + k as u32;
            for r in &inst.src {
                end[r.0 as usize] = end[r.0 as usize].max(at);
            }
            for r in &inst.dst {
                let i = r.0 as usize;
                start[i] = start[i].min(at);
                end[i] = end[i].max(at);
                has_def[i] = true;
            }
        }
        match &block.term {
            Terminator::Fall(_) => {}
            Terminator::Br { args, .. } => {
                for r in args {
                    end[r.0 as usize] = end[r.0 as usize].max(block_end[b]);
                }
            }
            Terminator::BrIf { cond, args, .. } => {
                end[cond.0 as usize] = end[cond.0 as usize].max(block_end[b]);
                for r in args {
                    end[r.0 as usize] = end[r.0 as usize].max(block_end[b]);
                }
            }
            Terminator::BrTable { index, args, .. } => {
                end[index.0 as usize] = end[index.0 as usize].max(block_end[b]);
                for r in args {
                    end[r.0 as usize] = end[r.0 as usize].max(block_end[b]);
                }
            }
            Terminator::Return(args) => {
                for r in args {
                    end[r.0 as usize] = end[r.0 as usize].max(block_end[b]);
                }
            }
            Terminator::Unreachable => {}
        }
        // A value live across a block boundary keeps its interval there.
        for i in 0..n_regs {
            if get(&live_in[b], i) {
                start[i] = start[i].min(block_start[b]);
            }
            if get(&live_out[b], i) {
                end[i] = end[i].max(block_end[b]);
            }
        }
    }
    let mut intervals = Vec::with_capacity(n_regs);
    for i in 0..n_regs {
        let s = if has_def[i] { start[i] } else { 0 };
        intervals.push(Interval {
            start: s,
            end: end[i].max(s),
        });
    }

    // How much a value is worth keeping in a register: every definition and
    // use counts 8^depth, where depth is the number of loops (a jump back to
    // an earlier block in the layout) around the block. When registers run
    // out, the value with the least weight goes to the frame.
    let mut depth = vec![0u32; n_blocks];
    for s in 0..n_blocks {
        for t in succs(fun, s as BlockId) {
            if (t as usize) <= s {
                for d in &mut depth[t as usize..=s] {
                    *d += 1;
                }
            }
        }
    }
    let mut weight = vec![0u64; n_regs];
    for (b, block) in fun.blocks.iter().enumerate() {
        let w = 8u64.pow(depth[b].min(6));
        for r in &block.params {
            weight[r.index()] += w;
        }
        for inst in &block.insts {
            for r in inst.src.iter().chain(&inst.dst) {
                weight[r.index()] += w;
            }
        }
        match &block.term {
            Terminator::Br { args, .. } | Terminator::Return(args) => {
                for r in args {
                    weight[r.index()] += w;
                }
            }
            Terminator::BrIf { cond, args, .. } => {
                weight[cond.index()] += w;
                for r in args {
                    weight[r.index()] += w;
                }
            }
            Terminator::BrTable { index, args, .. } => {
                weight[index.index()] += w;
                for r in args {
                    weight[r.index()] += w;
                }
            }
            Terminator::Fall(_) | Terminator::Unreachable => {}
        }
    }

    // Values a move connects: the destination of a `Copy` and its source, a
    // block parameter and the argument a branch passes for it. Giving both
    // the same register turns the move into nothing.
    let mut partners: Vec<Vec<Reg>> = vec![Vec::new(); n_regs];
    {
        let mut pair = |a: Reg, b: Reg| {
            partners[a.index()].push(b);
            partners[b.index()].push(a);
        };
        for block in &fun.blocks {
            for inst in &block.insts {
                if matches!(inst.op, crate::Op::Copy) {
                    pair(inst.dst[0], inst.src[0]);
                }
            }
            let jumps: Vec<(BlockId, &Vec<Reg>)> = match &block.term {
                Terminator::Br { target, args } => vec![(*target, args)],
                Terminator::BrIf {
                    target,
                    args,
                    other,
                    ..
                } => vec![(*target, args), (*other, args)],
                _ => Vec::new(),
            };
            for (target, args) in jumps {
                for (p, a) in fun.blocks[target as usize].params.iter().zip(args) {
                    pair(*p, *a);
                }
            }
        }
    }

    // The first operand a register's single defining instruction may take
    // over (see `allocate_reusing`).
    let mut takes_over: Vec<Option<(Reg, u32)>> = vec![None; n_regs];
    {
        let mut defs = vec![0u32; n_regs];
        for block in &fun.blocks {
            for r in &block.params {
                defs[r.index()] += 1;
            }
            for inst in &block.insts {
                for r in &inst.dst {
                    defs[r.index()] += 1;
                }
            }
        }
        for (b, block) in fun.blocks.iter().enumerate() {
            // Walk the block backwards with the set of registers live after
            // the current instruction.
            let mut live = live_out[b].clone();
            let mut later = |r: &Reg| set(&mut live, *r);
            match &block.term {
                Terminator::Fall(_) | Terminator::Unreachable => {}
                Terminator::Br { args, .. } | Terminator::Return(args) => {
                    args.iter().for_each(&mut later);
                }
                Terminator::BrIf { cond, args, .. } => {
                    later(cond);
                    args.iter().for_each(&mut later);
                }
                Terminator::BrTable { index, args, .. } => {
                    later(index);
                    args.iter().for_each(&mut later);
                }
            }
            for (k, inst) in block.insts.iter().enumerate().rev() {
                if inst.dst.len() == 1 && !inst.src.is_empty() && reuse(inst) {
                    let (d, a) = (inst.dst[0], inst.src[0]);
                    // The operand is read here and never again, on any path.
                    if d != a
                        && defs[d.index()] == 1
                        && defs[a.index()] == 1
                        && !get(&live, a.index())
                        && !inst.src[1..].contains(&d)
                        && Class::of(types[d.index()]) == Class::of(types[a.index()])
                    {
                        takes_over[d.index()] = Some((a, block_start[b] + k as u32));
                    }
                }
                for r in &inst.dst {
                    live[r.index() / 64] &= !(1u64 << (r.index() % 64));
                }
                for r in &inst.src {
                    set(&mut live, *r);
                }
            }
        }
    }

    // The instructions that call out, for the pool rule: where they are and
    // which registers they define.
    let mut calls: Vec<(u32, Vec<Reg>)> = Vec::new();
    for (b, block) in fun.blocks.iter().enumerate() {
        for (k, inst) in block.insts.iter().enumerate() {
            if inst.op.is_call() {
                calls.push((block_start[b] + k as u32, inst.dst.clone()));
            }
        }
    }
    // True when a call destroys a value that is still needed afterwards.
    //
    // A call at position `p` is crossed by `r` when `r` is defined before it
    // and used after it. The interval says where `r` is live, with two edge
    // cases. A call at the very start of the interval crosses `r` unless that
    // call is what defines `r`: a block parameter or a function parameter is
    // defined before the block's first instruction, which may itself be a call
    // (the value must survive it). A call at the very end only reads `r`.
    // Intervals are conservative over blocks, so this covers every value that
    // is live over the call in the control-flow graph.
    let crosses_call = |r: Reg, iv: &Interval| {
        let first = calls.partition_point(|(p, _)| *p < iv.start);
        calls[first..]
            .iter()
            .take_while(|(p, _)| *p < iv.end)
            .any(|(p, dsts)| *p > iv.start || !dsts.contains(&r))
    };

    // Linear scan in start order.
    let mut order: Vec<Reg> = (0..n_regs as u32).map(Reg).collect();
    order.sort_by_key(|r| (intervals[r.0 as usize].start, r.0));
    let mut regs: Vec<Option<PhysReg>> = vec![None; n_regs];
    let mut slots: Vec<Option<u32>> = vec![None; n_regs];
    let mut free_int: Vec<u8> = (0..int_registers as u8).rev().collect();
    let mut free_float: Vec<u8> = (0..float_registers as u8).rev().collect();
    let mut free_volatile: Vec<u8> = (int_registers as u8..(int_registers + volatile) as u8)
        .rev()
        .collect();
    let mut free_fvolatile: Vec<u8> = (float_registers as u8
        ..(float_registers + float_volatile) as u8)
        .rev()
        .collect();
    struct Active {
        end: u32,
        reg: Reg,
        phys: PhysReg,
        class: Class,
        /// Whether `phys` is one of the caller-saved registers.
        volatile: bool,
        /// The register is also the (dead, but still reserved) home of a
        /// first operand this value took over, so it cannot be given up.
        pinned: bool,
    }
    let mut active: Vec<Active> = Vec::new();
    let mut next_slot = 0u32;
    for r in order {
        let i = r.0 as usize;
        // A number nothing defines (the optimiser removed its instruction, or
        // the backend folded the constant into an immediate) needs no home.
        if !has_def[i] {
            continue;
        }
        let class = Class::of(types[i]);
        let (s, e) = (intervals[i].start, intervals[i].end);
        // Expire everything that ended before this interval begins.
        let mut k = 0;
        while k < active.len() {
            if active[k].end < s {
                let a = active.remove(k);
                match (a.class, a.volatile) {
                    (Class::Int, true) => free_volatile.push(a.phys.0),
                    (Class::Int, false) => free_int.push(a.phys.0),
                    (Class::Float, true) => free_fvolatile.push(a.phys.0),
                    (Class::Float, false) => free_float.push(a.phys.0),
                }
            } else {
                k += 1;
            }
        }
        // A value that lives over a call may only use a register the callee
        // preserves.
        let may_use_volatile = !crosses_call(r, &intervals[i]);
        // The first operand of the instruction that defines this value dies
        // there: hand its register over (it stays out of `active`, so it is
        // freed once, when this value expires).
        let mut inherited = None;
        if let Some((a, at)) = takes_over[i]
            && intervals[i].start == at
            && let Some(k) = active.iter().position(|x| x.reg == a)
            && (may_use_volatile || !active[k].volatile)
            && active[k].class == class
        {
            let a = active.remove(k);
            inherited = Some(a);
        }
        if let Some(a) = inherited {
            regs[i] = Some(a.phys);
            // The operand's interval may reach past this instruction (a block
            // laid out later that the operand flows through before it gets
            // here), so the register stays reserved until both are over.
            active.push(Active {
                end: e.max(a.end),
                reg: r,
                phys: a.phys,
                class,
                volatile: a.volatile,
                pinned: true,
            });
            continue;
        }
        let (free_volatile, free_plain, base) = match class {
            Class::Int => (&mut free_volatile, &mut free_int, int_registers),
            Class::Float => (&mut free_fvolatile, &mut free_float, float_registers),
        };
        // Prefer the register of a partner that has already given it up.
        let wanted = partners[i].iter().find_map(|h| {
            if Class::of(types[h.index()]) != class {
                return None;
            }
            let p = regs[h.index()]?.0;
            let free = if p as usize >= base {
                may_use_volatile && free_volatile.contains(&p)
            } else {
                free_plain.contains(&p)
            };
            free.then_some(p)
        });
        if let Some(p) = wanted {
            let volatile = p as usize >= base;
            let list = if volatile {
                &mut *free_volatile
            } else {
                &mut *free_plain
            };
            list.retain(|x| *x != p);
            regs[i] = Some(PhysReg(p));
            active.push(Active {
                end: e,
                reg: r,
                phys: PhysReg(p),
                class,
                volatile,
                pinned: false,
            });
            continue;
        }
        if may_use_volatile && let Some(phys) = free_volatile.pop() {
            regs[i] = Some(PhysReg(phys));
            active.push(Active {
                end: e,
                reg: r,
                phys: PhysReg(phys),
                class,
                volatile: true,
                pinned: false,
            });
            continue;
        }
        if let Some(phys) = free_plain.pop() {
            regs[i] = Some(PhysReg(phys));
            active.push(Active {
                end: e,
                reg: r,
                phys: PhysReg(phys),
                class,
                volatile: false,
                pinned: false,
            });
            continue;
        }
        // No free register: spill the interval that ends last, if it is not
        // this one, so short intervals stay in registers.
        let worst = active
            .iter()
            .enumerate()
            .filter(|(_, a)| a.class == class && !a.pinned && (may_use_volatile || !a.volatile))
            .min_by_key(|(_, a)| (weight[a.reg.index()], core::cmp::Reverse(a.end)))
            .map(|(k, a)| (k, weight[a.reg.index()], a.reg, a.phys, a.volatile));
        match worst {
            Some((k, worst_weight, worst_reg, worst_phys, worst_volatile))
                if worst_weight < weight[i] =>
            {
                slots[worst_reg.0 as usize] = Some(next_slot * 8);
                next_slot += 1;
                regs[worst_reg.0 as usize] = None;
                active.remove(k);
                regs[i] = Some(worst_phys);
                active.push(Active {
                    end: e,
                    reg: r,
                    phys: worst_phys,
                    class,
                    volatile: worst_volatile,
                    pinned: false,
                });
            }
            _ => {
                slots[r.0 as usize] = Some(next_slot * 8);
                next_slot += 1;
            }
        }
    }

    let used_bytes = next_slot * 8;
    Allocation {
        regs,
        slots,
        intervals,
        types,
        frame: FrameLayout {
            size: used_bytes.div_ceil(16) * 16,
            slots: used_bytes,
        },
    }
}
