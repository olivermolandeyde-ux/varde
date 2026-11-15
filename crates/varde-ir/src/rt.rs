// SPDX-License-Identifier: Apache-2.0
//! The runtime every compiled module carries (docs/decisions.md D23):
//! allocation, reference counting, strings and number formatting, written
//! as IR. Runtime helpers *borrow* their arguments and return owned (+1)
//! results; the caller releases what it passed.

use varde_rt::layout::{DROP, HEADER, IMMORTAL, RC, SIZE, STR_BYTES, STR_LEN, WEAK};

use crate::builder::FuncBuilder;
use crate::ir::{
    BlockType, Func, FuncId, Global, GlobalId, Import, Instr, Mem, Module, Op, ValType,
};

use ValType::{F64, I32, I64};

/// Largest payload served from the free lists; larger blocks are not reused.
const SMALL: i32 = 512;

pub struct Rt {
    pub log_write: u32,
    pub live: GlobalId,
    pub heap_top: GlobalId,
    freelists: u32,
    scratch: u32,
    pub alloc: FuncId,
    pub free: FuncId,
    pub retain: FuncId,
    pub release: FuncId,
    pub str_new: FuncId,
    pub str_concat: FuncId,
    pub str_eq: FuncId,
    pub str_cmp: FuncId,
    pub int_to_str: FuncId,
    pub uint_to_str: FuncId,
    pub float_to_str: FuncId,
    pub bool_to_str: FuncId,
    pub char_to_str: FuncId,
    pub print: FuncId,
    pub str_chars: FuncId,
    pub str_next: FuncId,
    pub add_ovf: FuncId,
    pub sub_ovf: FuncId,
    pub mul_ovf: FuncId,
    pub live_count: FuncId,
    pub weak_of: FuncId,
    pub weak_get: FuncId,
    true_str: u32,
    false_str: u32,
    pub empty_str: u32,
}

fn placeholder(m: &mut Module, name: &str) -> FuncId {
    m.add_func(Func {
        name: name.to_string(),
        params: vec![],
        results: vec![],
        locals: vec![],
        body: vec![],
        export: None,
    })
}

/// A string literal as static data: an immortal block.
pub fn static_str(m: &mut Module, s: &str) -> u32 {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&IMMORTAL.to_le_bytes());
    bytes.extend_from_slice(&(-1i32).to_le_bytes());
    let size = (8 + s.len()).next_multiple_of(8) as i32;
    bytes.extend_from_slice(&size.to_le_bytes());
    bytes.extend_from_slice(&0i32.to_le_bytes());
    bytes.extend_from_slice(&(s.len() as i32).to_le_bytes());
    bytes.extend_from_slice(&[0; 4]);
    bytes.extend_from_slice(s.as_bytes());
    m.add_data(&bytes)
}

impl Rt {
    /// Adds the runtime to `m`. Call before adding user functions; the
    /// imports must not change afterwards.
    pub fn new(m: &mut Module) -> Rt {
        m.imports.push(Import {
            module: varde_rt::HOST_MODULE.into(),
            name: varde_rt::LOG_WRITE.into(),
            params: vec![I32, I32, I32],
            results: vec![],
        });
        m.memory_export = Some(varde_rt::MEMORY.into());
        let freelists = m.add_data(&[0; (SMALL as usize / 8 + 1) * 4]);
        let scratch = m.add_data(&[0; 32]);
        let true_str = static_str(m, "true");
        let false_str = static_str(m, "false");
        let empty_str = static_str(m, "");
        let live = m.add_global(Global {
            name: "live".into(),
            ty: I32,
            mutable: true,
            init: Instr::I32Const(0),
        });
        // Set to the end of static data when the module is finished.
        let heap_top = m.add_global(Global {
            name: "heap_top".into(),
            ty: I32,
            mutable: true,
            init: Instr::I32Const(0),
        });
        let mut rt = Rt {
            log_write: 0,
            live,
            heap_top,
            freelists,
            scratch,
            alloc: placeholder(m, "rt_alloc"),
            free: placeholder(m, "rt_free"),
            retain: placeholder(m, "rt_retain"),
            release: placeholder(m, "rt_release"),
            str_new: placeholder(m, "rt_str_new"),
            str_concat: placeholder(m, "rt_str_concat"),
            str_eq: placeholder(m, "rt_str_eq"),
            str_cmp: placeholder(m, "rt_str_cmp"),
            int_to_str: placeholder(m, "rt_int_to_str"),
            uint_to_str: placeholder(m, "rt_uint_to_str"),
            float_to_str: placeholder(m, "rt_float_to_str"),
            bool_to_str: placeholder(m, "rt_bool_to_str"),
            char_to_str: placeholder(m, "rt_char_to_str"),
            print: placeholder(m, "rt_print"),
            str_chars: placeholder(m, "rt_str_chars"),
            str_next: placeholder(m, "rt_str_next"),
            add_ovf: placeholder(m, "rt_add_ovf"),
            sub_ovf: placeholder(m, "rt_sub_ovf"),
            mul_ovf: placeholder(m, "rt_mul_ovf"),
            live_count: placeholder(m, "rt_live"),
            weak_of: placeholder(m, "rt_weak_of"),
            weak_get: placeholder(m, "rt_weak_get"),
            true_str,
            false_str,
            empty_str,
        };
        rt.build(m);
        rt
    }

    /// Sets where the heap starts, after all static data. Call last.
    pub fn finish(&self, m: &mut Module) {
        let top = (crate::ir::DATA_BASE as usize + m.data.len()).next_multiple_of(16) as i32;
        m.globals[self.heap_top.0 as usize].init = Instr::I32Const(top);
        m.memory_pages = (top as usize).div_ceil(65536) as u32 + 1;
    }

    fn put(m: &mut Module, id: FuncId, f: Func) {
        *m.func_mut(id) = f;
    }

    fn build(&mut self, m: &mut Module) {
        Self::put(m, self.alloc, self.alloc_fn());
        Self::put(m, self.free, self.free_fn());
        Self::put(m, self.retain, self.retain_fn());
        Self::put(m, self.release, self.release_fn());
        Self::put(m, self.str_new, self.str_new_fn());
        Self::put(m, self.str_concat, self.str_concat_fn());
        Self::put(m, self.str_eq, self.str_eq_fn());
        Self::put(m, self.str_cmp, self.str_cmp_fn());
        Self::put(m, self.int_to_str, self.int_to_str_fn(true));
        Self::put(m, self.uint_to_str, self.int_to_str_fn(false));
        let float_to_str = self.float_to_str_fn(m);
        Self::put(m, self.float_to_str, float_to_str);
        Self::put(m, self.bool_to_str, self.bool_to_str_fn());
        Self::put(m, self.char_to_str, self.char_to_str_fn());
        Self::put(m, self.print, self.print_fn());
        Self::put(m, self.str_chars, self.str_chars_fn());
        Self::put(m, self.str_next, self.str_next_fn());
        Self::put(m, self.add_ovf, Self::ovf_fn("rt_add_ovf", Op::I64Add));
        Self::put(m, self.sub_ovf, Self::ovf_fn("rt_sub_ovf", Op::I64Sub));
        Self::put(m, self.mul_ovf, Self::mul_ovf_fn());
        Self::put(m, self.weak_of, self.weak_of_fn());
        Self::put(m, self.weak_get, self.weak_get_fn());
        let mut b = FuncBuilder::new(&[], &[I32]);
        b.global_get(self.live);
        Self::put(
            m,
            self.live_count,
            b.finish("rt_live", Some(varde_rt::LIVE_EXPORT)),
        );
    }

    /// `weak_of(object) -> cell`: the object's weak cell (+1), made on
    /// first use, or 0 for nil. The cell's one slot points at the object
    /// without owning it; `free` clears it.
    fn weak_of_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32], &[I32]);
        let cell = b.local(I32);
        b.get(0);
        b.if_(|b| {
            b.get(0);
            b.load(Mem::I32, WEAK);
            b.tee(cell);
            b.op(Op::I32Eqz);
            b.if_(|b| {
                // The object holds the first reference to its cell.
                b.i32(8);
                b.i32(-1);
                b.call(self.alloc);
                b.tee(cell);
                b.get(0);
                b.store(Mem::I32, HEADER);
                b.get(0);
                b.get(cell);
                b.store(Mem::I32, WEAK);
            });
            b.get(cell);
            b.call(self.retain);
        });
        b.get(cell);
        b.finish("rt_weak_of", None)
    }

    /// `weak_get(cell) -> object`: the object (+1), or 0 once it is gone.
    fn weak_get_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32], &[I32]);
        let obj = b.local(I32);
        b.get(0);
        b.if_(|b| {
            b.get(0);
            b.load(Mem::I32, HEADER);
            b.tee(obj);
            b.call(self.retain);
        });
        b.get(obj);
        b.finish("rt_weak_get", None)
    }

    /// `alloc(payload_bytes, drop_index) -> block`, zeroed, count 1.
    fn alloc_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32, I32], &[I32]);
        let (payload, drop) = (0, 1);
        let size = b.local(I32);
        let p = b.local(I32);
        let cls = b.local(I32);
        let need = b.local(I32);
        let i = b.local(I32);
        // size = (payload + 7) & !7
        b.get(payload);
        b.i32(7);
        b.op(Op::I32Add);
        b.i32(!7);
        b.op(Op::I32And);
        b.set(size);
        b.block(BlockType::Empty, |b, got| {
            // From the free list of this size, if there is one.
            b.get(size);
            b.i32(SMALL);
            b.op(Op::I32LeU);
            b.if_(|b| {
                b.i32(self.freelists as i32);
                b.get(size);
                b.i32(1);
                b.op(Op::I32ShrU);
                b.op(Op::I32Add);
                b.set(cls);
                b.get(cls);
                b.load(Mem::I32, 0);
                b.tee(p);
                b.if_(|b| {
                    b.get(cls);
                    b.get(p);
                    b.load(Mem::I32, HEADER);
                    b.store(Mem::I32, 0);
                    b.br(got);
                });
            });
            // Otherwise from the top of the heap, growing memory if needed.
            b.global_get(self.heap_top);
            b.tee(p);
            b.i32(HEADER as i32);
            b.op(Op::I32Add);
            b.get(size);
            b.op(Op::I32Add);
            b.tee(need);
            b.emit(Instr::MemorySize);
            b.i32(16);
            b.op(Op::I32Shl);
            b.op(Op::I32GtU);
            b.if_(|b| {
                b.get(need);
                b.emit(Instr::MemorySize);
                b.i32(16);
                b.op(Op::I32Shl);
                b.op(Op::I32Sub);
                b.i32(65535);
                b.op(Op::I32Add);
                b.i32(16);
                b.op(Op::I32ShrU);
                b.emit(Instr::MemoryGrow);
                b.i32(-1);
                b.op(Op::I32Eq);
                b.if_(|b| b.trap());
            });
            b.get(need);
            b.global_set(self.heap_top);
        });
        for (offset, local) in [
            (RC, None),
            (DROP, Some(drop)),
            (SIZE, Some(size)),
            (WEAK, None),
        ] {
            b.get(p);
            match local {
                Some(l) => b.get(l),
                None => b.i32(i32::from(offset == RC)),
            }
            b.store(Mem::I32, offset);
        }
        // Zero the payload.
        b.i32(0);
        b.set(i);
        b.while_(
            |b| {
                b.get(i);
                b.get(size);
                b.op(Op::I32LtU);
            },
            |b, _, _| {
                b.get(p);
                b.get(i);
                b.op(Op::I32Add);
                b.i64(0);
                b.store(Mem::I64, HEADER);
                b.get(i);
                b.i32(8);
                b.op(Op::I32Add);
                b.set(i);
            },
        );
        b.global_get(self.live);
        b.i32(1);
        b.op(Op::I32Add);
        b.global_set(self.live);
        b.get(p);
        b.finish("rt_alloc", None)
    }

    /// Gives a block back. Weak references to it start reading nil.
    fn free_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32], &[]);
        let p = 0;
        let weak = b.local(I32);
        let size = b.local(I32);
        let cls = b.local(I32);
        b.global_get(self.live);
        b.i32(1);
        b.op(Op::I32Sub);
        b.global_set(self.live);
        b.get(p);
        b.load(Mem::I32, WEAK);
        b.tee(weak);
        b.if_(|b| {
            b.get(weak);
            b.i32(0);
            b.store(Mem::I32, HEADER);
            b.get(weak);
            b.call(self.release);
        });
        b.get(p);
        b.load(Mem::I32, SIZE);
        b.tee(size);
        b.i32(SMALL);
        b.op(Op::I32LeU);
        // ponytail: large blocks are not reused; a size-sorted list would
        // help programs that free many big arrays.
        b.if_(|b| {
            b.i32(self.freelists as i32);
            b.get(size);
            b.i32(1);
            b.op(Op::I32ShrU);
            b.op(Op::I32Add);
            b.set(cls);
            b.get(p);
            b.get(cls);
            b.load(Mem::I32, 0);
            b.store(Mem::I32, HEADER);
            b.get(cls);
            b.get(p);
            b.store(Mem::I32, 0);
        });
        b.finish("rt_free", None)
    }

    fn retain_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32], &[]);
        let rc = b.local(I32);
        b.get(0);
        b.if_(|b| {
            b.get(0);
            b.load(Mem::I32, RC);
            b.tee(rc);
            b.i32(IMMORTAL);
            b.op(Op::I32LtU);
            b.if_(|b| {
                b.get(0);
                b.get(rc);
                b.i32(1);
                b.op(Op::I32Add);
                b.store(Mem::I32, RC);
            });
        });
        b.finish("rt_retain", None)
    }

    fn release_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32], &[]);
        let rc = b.local(I32);
        let d = b.local(I32);
        b.get(0);
        b.if_(|b| {
            b.get(0);
            b.load(Mem::I32, RC);
            b.tee(rc);
            b.i32(IMMORTAL);
            b.op(Op::I32LtU);
            b.if_(|b| {
                b.get(rc);
                b.i32(1);
                b.op(Op::I32GtU);
                b.if_else(
                    BlockType::Empty,
                    |b| {
                        b.get(0);
                        b.get(rc);
                        b.i32(1);
                        b.op(Op::I32Sub);
                        b.store(Mem::I32, RC);
                    },
                    |b| {
                        // Last owner: release what the block holds, then free it.
                        b.get(0);
                        b.load(Mem::I32, DROP);
                        b.tee(d);
                        b.i32(-1);
                        b.op(Op::I32Ne);
                        b.if_(|b| {
                            b.get(0);
                            b.get(d);
                            b.emit(Instr::CallIndirect {
                                params: vec![I32],
                                results: vec![],
                            });
                        });
                        b.get(0);
                        b.call(self.free);
                    },
                );
            });
        });
        b.finish("rt_release", None)
    }

    fn str_new_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32], &[I32]);
        let p = b.local(I32);
        b.get(0);
        b.i32(8);
        b.op(Op::I32Add);
        b.i32(-1);
        b.call(self.alloc);
        b.tee(p);
        b.get(0);
        b.store(Mem::I32, STR_LEN);
        b.get(p);
        b.finish("rt_str_new", None)
    }

    fn str_concat_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32, I32], &[I32]);
        let (a, c) = (0, 1);
        let la = b.local(I32);
        let lc = b.local(I32);
        let p = b.local(I32);
        b.get(a);
        b.load(Mem::I32, STR_LEN);
        b.set(la);
        b.get(c);
        b.load(Mem::I32, STR_LEN);
        b.set(lc);
        b.get(la);
        b.get(lc);
        b.op(Op::I32Add);
        b.call(self.str_new);
        b.set(p);
        for (src, len, dst_extra) in [(a, la, None), (c, lc, Some(la))] {
            b.get(p);
            b.i32(STR_BYTES as i32);
            b.op(Op::I32Add);
            if let Some(extra) = dst_extra {
                b.get(extra);
                b.op(Op::I32Add);
            }
            b.get(src);
            b.i32(STR_BYTES as i32);
            b.op(Op::I32Add);
            b.get(len);
            b.emit(Instr::MemoryCopy);
        }
        b.get(p);
        b.finish("rt_str_concat", None)
    }

    /// Byte-wise comparison: -1, 0 or 1. UTF-8 byte order is code point order.
    fn str_cmp_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32, I32], &[I32]);
        let (x, y) = (0, 1);
        let lx = b.local(I32);
        let ly = b.local(I32);
        let i = b.local(I32);
        let bx = b.local(I32);
        let by = b.local(I32);
        let result = b.local(I32);
        b.get(x);
        b.load(Mem::I32, STR_LEN);
        b.set(lx);
        b.get(y);
        b.load(Mem::I32, STR_LEN);
        b.set(ly);
        b.block(BlockType::Empty, |b, done| {
            b.while_(
                |b| {
                    b.get(i);
                    b.get(lx);
                    b.op(Op::I32LtU);
                    b.get(i);
                    b.get(ly);
                    b.op(Op::I32LtU);
                    b.op(Op::I32And);
                },
                |b, _, _| {
                    for (s, slot) in [(x, bx), (y, by)] {
                        b.get(s);
                        b.get(i);
                        b.op(Op::I32Add);
                        b.load(Mem::I32U8, STR_BYTES);
                        b.set(slot);
                    }
                    b.get(bx);
                    b.get(by);
                    b.op(Op::I32Ne);
                    b.if_(|b| {
                        b.i32(-1);
                        b.i32(1);
                        b.get(bx);
                        b.get(by);
                        b.op(Op::I32LtU);
                        b.emit(Instr::Select);
                        b.set(result);
                        b.br(done);
                    });
                    b.get(i);
                    b.i32(1);
                    b.op(Op::I32Add);
                    b.set(i);
                },
            );
            // Equal so far: the shorter one comes first.
            b.get(lx);
            b.get(ly);
            b.op(Op::I32GtU);
            b.get(lx);
            b.get(ly);
            b.op(Op::I32LtU);
            b.op(Op::I32Sub);
            b.set(result);
        });
        b.get(result);
        b.finish("rt_str_cmp", None)
    }

    fn str_eq_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32, I32], &[I32]);
        b.get(0);
        b.get(1);
        b.call(self.str_cmp);
        b.op(Op::I32Eqz);
        b.finish("rt_str_eq", None)
    }

    /// Decimal text of an i64 (`signed`) or a u64.
    fn int_to_str_fn(&self, signed: bool) -> Func {
        let mut b = FuncBuilder::new(&[I64], &[I32]);
        let v = 0;
        let neg = b.local(I32);
        let u = b.local(I64);
        let t = b.local(I64);
        let n = b.local(I32);
        let p = b.local(I32);
        let i = b.local(I32);
        if signed {
            b.get(v);
            b.i64(0);
            b.op(Op::I64LtS);
            b.set(neg);
        }
        // |v| as unsigned; for i64::MIN, 0 - v wraps to 2^63, which is right.
        b.get(neg);
        b.if_else(
            BlockType::Value(I64),
            |b| {
                b.i64(0);
                b.get(v);
                b.op(Op::I64Sub);
            },
            |b| b.get(v),
        );
        b.tee(u);
        b.set(t);
        b.i32(1);
        b.set(n);
        b.while_(
            |b| {
                b.get(t);
                b.i64(10);
                b.op(Op::I64GeU);
            },
            |b, _, _| {
                b.get(t);
                b.i64(10);
                b.op(Op::I64DivU);
                b.set(t);
                b.get(n);
                b.i32(1);
                b.op(Op::I32Add);
                b.set(n);
            },
        );
        b.get(n);
        b.get(neg);
        b.op(Op::I32Add);
        b.call(self.str_new);
        b.set(p);
        b.get(n);
        b.get(neg);
        b.op(Op::I32Add);
        b.set(i);
        b.loop_(BlockType::Empty, |b, again| {
            b.get(i);
            b.i32(1);
            b.op(Op::I32Sub);
            b.set(i);
            b.get(p);
            b.get(i);
            b.op(Op::I32Add);
            b.get(u);
            b.i64(10);
            b.op(Op::I64RemU);
            b.op(Op::I32WrapI64);
            b.i32(b'0' as i32);
            b.op(Op::I32Add);
            b.store(Mem::I32Store8, STR_BYTES);
            b.get(u);
            b.i64(10);
            b.op(Op::I64DivU);
            b.tee(u);
            b.op(Op::I64Eqz);
            b.op(Op::I32Eqz);
            b.br_if(again);
        });
        b.get(neg);
        b.if_(|b| {
            b.get(p);
            b.i32(b'-' as i32);
            b.store(Mem::I32Store8, STR_BYTES);
        });
        b.get(p);
        b.finish(
            if signed {
                "rt_int_to_str"
            } else {
                "rt_uint_to_str"
            },
            None,
        )
    }

    /// Text of a Float by D24: up to 15 significant digits, at least one
    /// decimal, exponent form outside 1e-5..1e16.
    fn float_to_str_fn(&self, m: &mut Module) -> Func {
        let nan = static_str(m, "nan");
        let inf = static_str(m, "inf");
        let minus_inf = static_str(m, "-inf");
        let zero = static_str(m, "0.0");
        let mut b = FuncBuilder::new(&[F64], &[I32]);
        let x = 0;
        let a = b.local(F64);
        let e = b.local(I32);
        let d = b.local(I64);
        let n = b.local(I32);
        let p = b.local(I32);
        let o = b.local(I32);
        let i = b.local(I32);
        let digits = self.scratch;
        // Writes the byte on the stack at p + o, o += 1.
        let put = |b: &mut FuncBuilder, byte: &dyn Fn(&mut FuncBuilder)| {
            b.get(p);
            b.get(o);
            b.op(Op::I32Add);
            byte(b);
            b.store(Mem::I32Store8, STR_BYTES);
            b.get(o);
            b.i32(1);
            b.op(Op::I32Add);
            b.set(o);
        };
        let digit_at = |b: &mut FuncBuilder, index: &dyn Fn(&mut FuncBuilder)| {
            index(b);
            b.load(Mem::I32U8, digits);
        };
        b.block(BlockType::Empty, |b, done| {
            for (test, s) in [
                (Op::F64Ne, nan),
                (Op::F64Eq, inf),
                (Op::F64Eq, minus_inf),
                (Op::F64Eq, zero),
            ] {
                b.get(x);
                if s == nan {
                    b.get(x);
                } else if s == inf {
                    b.f64(f64::INFINITY);
                } else if s == minus_inf {
                    b.f64(f64::NEG_INFINITY);
                } else {
                    b.f64(0.0);
                }
                b.op(test);
                b.if_(|b| {
                    b.i32(s as i32);
                    b.set(p);
                    b.br(done);
                });
            }
            b.get(x);
            b.op(Op::F64Abs);
            b.set(a);
            b.while_(
                |b| {
                    b.get(a);
                    b.f64(10.0);
                    b.op(Op::F64Ge);
                },
                |b, _, _| {
                    b.get(a);
                    b.f64(10.0);
                    b.op(Op::F64Div);
                    b.set(a);
                    b.get(e);
                    b.i32(1);
                    b.op(Op::I32Add);
                    b.set(e);
                },
            );
            b.while_(
                |b| {
                    b.get(a);
                    b.f64(1.0);
                    b.op(Op::F64Lt);
                },
                |b, _, _| {
                    b.get(a);
                    b.f64(10.0);
                    b.op(Op::F64Mul);
                    b.set(a);
                    b.get(e);
                    b.i32(1);
                    b.op(Op::I32Sub);
                    b.set(e);
                },
            );
            b.get(a);
            b.f64(1e14);
            b.op(Op::F64Mul);
            b.op(Op::F64Nearest);
            b.op(Op::I64TruncF64S);
            b.tee(d);
            b.i64(1_000_000_000_000_000);
            b.op(Op::I64GeS);
            b.if_(|b| {
                b.get(d);
                b.i64(10);
                b.op(Op::I64DivS);
                b.set(d);
                b.get(e);
                b.i32(1);
                b.op(Op::I32Add);
                b.set(e);
            });
            // Drop trailing zeros: d keeps n significant digits.
            b.i32(15);
            b.set(n);
            b.while_(
                |b| {
                    b.get(n);
                    b.i32(1);
                    b.op(Op::I32GtU);
                    b.get(d);
                    b.i64(10);
                    b.op(Op::I64RemU);
                    b.op(Op::I64Eqz);
                    b.op(Op::I32And);
                },
                |b, _, _| {
                    b.get(d);
                    b.i64(10);
                    b.op(Op::I64DivU);
                    b.set(d);
                    b.get(n);
                    b.i32(1);
                    b.op(Op::I32Sub);
                    b.set(n);
                },
            );
            // Digits as ASCII into the scratch buffer, right to left.
            b.get(n);
            b.set(i);
            b.while_(
                |b| {
                    b.get(i);
                },
                |b, _, _| {
                    b.get(i);
                    b.i32(1);
                    b.op(Op::I32Sub);
                    b.tee(i);
                    b.get(d);
                    b.i64(10);
                    b.op(Op::I64RemU);
                    b.op(Op::I32WrapI64);
                    b.i32(b'0' as i32);
                    b.op(Op::I32Add);
                    b.store(Mem::I32Store8, digits);
                    b.get(d);
                    b.i64(10);
                    b.op(Op::I64DivU);
                    b.set(d);
                },
            );
            b.i32(40);
            b.call(self.str_new);
            b.set(p);
            b.get(x);
            b.f64(0.0);
            b.op(Op::F64Lt);
            b.if_(|b| put(b, &|b| b.i32(b'-' as i32)));
            // Positional form for -5 <= e < 16.
            b.get(e);
            b.i32(-5);
            b.op(Op::I32GeS);
            b.get(e);
            b.i32(16);
            b.op(Op::I32LtS);
            b.op(Op::I32And);
            b.if_else(
                BlockType::Empty,
                |b| {
                    b.get(e);
                    b.i32(0);
                    b.op(Op::I32GeS);
                    b.if_else(
                        BlockType::Empty,
                        |b| {
                            // Integer part: digits 0..=e, padded with zeros.
                            b.i32(0);
                            b.set(i);
                            b.while_(
                                |b| {
                                    b.get(i);
                                    b.get(e);
                                    b.op(Op::I32LeS);
                                },
                                |b, _, _| {
                                    put(b, &|b| {
                                        b.get(i);
                                        b.get(n);
                                        b.op(Op::I32LtS);
                                        b.if_else(
                                            BlockType::Value(I32),
                                            |b| digit_at(b, &|b| b.get(i)),
                                            |b| b.i32(b'0' as i32),
                                        );
                                    });
                                    b.get(i);
                                    b.i32(1);
                                    b.op(Op::I32Add);
                                    b.set(i);
                                },
                            );
                            put(b, &|b| b.i32(b'.' as i32));
                            b.get(n);
                            b.get(e);
                            b.i32(1);
                            b.op(Op::I32Add);
                            b.op(Op::I32GtS);
                            b.if_else(
                                BlockType::Empty,
                                |b| {
                                    b.while_(
                                        |b| {
                                            b.get(i);
                                            b.get(n);
                                            b.op(Op::I32LtS);
                                        },
                                        |b, _, _| {
                                            put(b, &|b| digit_at(b, &|b| b.get(i)));
                                            b.get(i);
                                            b.i32(1);
                                            b.op(Op::I32Add);
                                            b.set(i);
                                        },
                                    );
                                },
                                |b| put(b, &|b| b.i32(b'0' as i32)),
                            );
                        },
                        |b| {
                            // 0.000ddd
                            put(b, &|b| b.i32(b'0' as i32));
                            put(b, &|b| b.i32(b'.' as i32));
                            b.i32(-1);
                            b.set(i);
                            b.while_(
                                |b| {
                                    b.get(i);
                                    b.get(e);
                                    b.op(Op::I32GtS);
                                },
                                |b, _, _| {
                                    put(b, &|b| b.i32(b'0' as i32));
                                    b.get(i);
                                    b.i32(1);
                                    b.op(Op::I32Sub);
                                    b.set(i);
                                },
                            );
                            b.i32(0);
                            b.set(i);
                            b.while_(
                                |b| {
                                    b.get(i);
                                    b.get(n);
                                    b.op(Op::I32LtS);
                                },
                                |b, _, _| {
                                    put(b, &|b| digit_at(b, &|b| b.get(i)));
                                    b.get(i);
                                    b.i32(1);
                                    b.op(Op::I32Add);
                                    b.set(i);
                                },
                            );
                        },
                    );
                },
                |b| {
                    // d.ddde±x
                    put(b, &|b| digit_at(b, &|b| b.i32(0)));
                    put(b, &|b| b.i32(b'.' as i32));
                    b.get(n);
                    b.i32(1);
                    b.op(Op::I32GtS);
                    b.if_else(
                        BlockType::Empty,
                        |b| {
                            b.i32(1);
                            b.set(i);
                            b.while_(
                                |b| {
                                    b.get(i);
                                    b.get(n);
                                    b.op(Op::I32LtS);
                                },
                                |b, _, _| {
                                    put(b, &|b| digit_at(b, &|b| b.get(i)));
                                    b.get(i);
                                    b.i32(1);
                                    b.op(Op::I32Add);
                                    b.set(i);
                                },
                            );
                        },
                        |b| put(b, &|b| b.i32(b'0' as i32)),
                    );
                    put(b, &|b| b.i32(b'e' as i32));
                    b.get(e);
                    b.i32(0);
                    b.op(Op::I32LtS);
                    b.if_(|b| {
                        put(b, &|b| b.i32(b'-' as i32));
                        b.i32(0);
                        b.get(e);
                        b.op(Op::I32Sub);
                        b.set(e);
                    });
                    // Exponent, at most three digits.
                    for (div, always) in [(100, false), (10, false), (1, true)] {
                        let emit = |b: &mut FuncBuilder| {
                            put(b, &|b| {
                                b.get(e);
                                b.i32(div);
                                b.op(Op::I32DivU);
                                b.i32(10);
                                b.op(Op::I32RemU);
                                b.i32(b'0' as i32);
                                b.op(Op::I32Add);
                            })
                        };
                        if always {
                            emit(b);
                        } else {
                            b.get(e);
                            b.i32(div);
                            b.op(Op::I32GeU);
                            b.if_(emit);
                        }
                    }
                },
            );
            b.get(p);
            b.get(o);
            b.store(Mem::I32, STR_LEN);
        });
        b.get(p);
        b.finish("rt_float_to_str", None)
    }

    fn bool_to_str_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32], &[I32]);
        b.i32(self.true_str as i32);
        b.i32(self.false_str as i32);
        b.get(0);
        b.emit(Instr::Select);
        b.finish("rt_bool_to_str", None)
    }

    /// UTF-8 encoding of one code point.
    fn char_to_str_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32], &[I32]);
        let c = 0;
        let n = b.local(I32);
        let p = b.local(I32);
        // n = 1, 2, 3 or 4 bytes
        b.i32(1);
        b.set(n);
        for limit in [0x80, 0x800, 0x10000] {
            b.get(c);
            b.i32(limit);
            b.op(Op::I32GeU);
            b.if_(|b| {
                b.get(n);
                b.i32(1);
                b.op(Op::I32Add);
                b.set(n);
            });
        }
        b.get(n);
        b.call(self.str_new);
        b.set(p);
        // Write continuation bytes from the end, then the lead byte.
        let i = b.local(I32);
        let rest = b.local(I32);
        b.get(c);
        b.set(rest);
        b.get(n);
        b.set(i);
        b.while_(
            |b| {
                b.get(i);
                b.i32(1);
                b.op(Op::I32GtU);
            },
            |b, _, _| {
                b.get(i);
                b.i32(1);
                b.op(Op::I32Sub);
                b.set(i);
                b.get(p);
                b.get(i);
                b.op(Op::I32Add);
                b.get(rest);
                b.i32(0x3f);
                b.op(Op::I32And);
                b.i32(0x80);
                b.op(Op::I32Or);
                b.store(Mem::I32Store8, STR_BYTES);
                b.get(rest);
                b.i32(6);
                b.op(Op::I32ShrU);
                b.set(rest);
            },
        );
        // Lead byte: what is left of the code point, with the length marker
        // 0x00, 0xC0, 0xE0 or 0xF0.
        b.get(p);
        b.get(rest);
        b.get(n);
        b.i32(1);
        b.op(Op::I32Eq);
        b.if_else(
            BlockType::Value(I32),
            |b| b.i32(0),
            |b| {
                b.get(n);
                b.i32(2);
                b.op(Op::I32Eq);
                b.if_else(
                    BlockType::Value(I32),
                    |b| b.i32(0xC0),
                    |b| {
                        b.get(n);
                        b.i32(3);
                        b.op(Op::I32Eq);
                        b.if_else(BlockType::Value(I32), |b| b.i32(0xE0), |b| b.i32(0xF0));
                    },
                );
            },
        );
        b.op(Op::I32Or);
        b.store(Mem::I32Store8, STR_BYTES);
        b.get(p);
        b.finish("rt_char_to_str", None)
    }

    fn print_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32], &[]);
        b.i32(varde_rt::LOG_HANDLE);
        b.get(0);
        b.i32(STR_BYTES as i32);
        b.op(Op::I32Add);
        b.get(0);
        b.load(Mem::I32, STR_LEN);
        b.emit(Instr::CallImport(self.log_write));
        b.finish("rt_print", None)
    }

    /// Number of code points: bytes that are not continuation bytes.
    fn str_chars_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32], &[I64]);
        let len = b.local(I32);
        let i = b.local(I32);
        let n = b.local(I64);
        b.get(0);
        b.load(Mem::I32, STR_LEN);
        b.set(len);
        b.while_(
            |b| {
                b.get(i);
                b.get(len);
                b.op(Op::I32LtU);
            },
            |b, _, _| {
                b.get(0);
                b.get(i);
                b.op(Op::I32Add);
                b.load(Mem::I32U8, STR_BYTES);
                b.i32(0xC0);
                b.op(Op::I32And);
                b.i32(0x80);
                b.op(Op::I32Ne);
                b.if_(|b| {
                    b.get(n);
                    b.i64(1);
                    b.op(Op::I64Add);
                    b.set(n);
                });
                b.get(i);
                b.i32(1);
                b.op(Op::I32Add);
                b.set(i);
            },
        );
        b.get(n);
        b.finish("rt_str_chars", None)
    }

    /// Decodes the code point at byte `i`: `(code_point << 32) | next_i`.
    fn str_next_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32, I32], &[I64]);
        let (s, i) = (0, 1);
        let c = b.local(I32);
        let extra = b.local(I32);
        let byte = |b: &mut FuncBuilder, at: &dyn Fn(&mut FuncBuilder)| {
            b.get(s);
            at(b);
            b.op(Op::I32Add);
            b.load(Mem::I32U8, STR_BYTES);
        };
        byte(&mut b, &|b| b.get(i));
        b.set(c);
        // Lead byte: how many continuation bytes follow, and its own bits.
        b.get(c);
        b.i32(0x80);
        b.op(Op::I32GeU);
        b.if_(|b| {
            b.get(c);
            b.i32(0xF0);
            b.op(Op::I32GeU);
            b.if_else(
                BlockType::Empty,
                |b| {
                    b.i32(3);
                    b.set(extra);
                    b.get(c);
                    b.i32(0x07);
                    b.op(Op::I32And);
                    b.set(c);
                },
                |b| {
                    b.get(c);
                    b.i32(0xE0);
                    b.op(Op::I32GeU);
                    b.if_else(
                        BlockType::Empty,
                        |b| {
                            b.i32(2);
                            b.set(extra);
                            b.get(c);
                            b.i32(0x0F);
                            b.op(Op::I32And);
                            b.set(c);
                        },
                        |b| {
                            b.i32(1);
                            b.set(extra);
                            b.get(c);
                            b.i32(0x1F);
                            b.op(Op::I32And);
                            b.set(c);
                        },
                    );
                },
            );
        });
        b.while_(
            |b| b.get(extra),
            |b, _, _| {
                b.get(i);
                b.i32(1);
                b.op(Op::I32Add);
                b.set(i);
                b.get(c);
                b.i32(6);
                b.op(Op::I32Shl);
                byte(b, &|b| b.get(i));
                b.i32(0x3F);
                b.op(Op::I32And);
                b.op(Op::I32Or);
                b.set(c);
                b.get(extra);
                b.i32(1);
                b.op(Op::I32Sub);
                b.set(extra);
            },
        );
        b.get(c);
        b.op(Op::I64ExtendI32U);
        b.i64(32);
        b.op(Op::I64Shl);
        b.get(i);
        b.i32(1);
        b.op(Op::I32Add);
        b.op(Op::I64ExtendI32U);
        b.op(Op::I64Or);
        b.finish("rt_str_next", None)
    }

    /// Checked add or subtract: traps on overflow instead of wrapping.
    fn ovf_fn(name: &str, op: Op) -> Func {
        let mut b = FuncBuilder::new(&[I64, I64], &[I64]);
        let r = b.local(I64);
        b.get(0);
        b.get(1);
        b.op(op);
        b.set(r);
        // add: (a ^ r) & (b ^ r) < 0; sub: (a ^ b) & (a ^ r) < 0
        if op == Op::I64Add {
            b.get(0);
            b.get(r);
            b.op(Op::I64Xor);
            b.get(1);
            b.get(r);
            b.op(Op::I64Xor);
        } else {
            b.get(0);
            b.get(1);
            b.op(Op::I64Xor);
            b.get(0);
            b.get(r);
            b.op(Op::I64Xor);
        }
        b.op(Op::I64And);
        b.i64(0);
        b.op(Op::I64LtS);
        b.if_(|b| b.trap());
        b.get(r);
        b.finish(name, None)
    }

    fn mul_ovf_fn() -> Func {
        let mut b = FuncBuilder::new(&[I64, I64], &[I64]);
        let r = b.local(I64);
        b.get(0);
        b.get(1);
        b.op(Op::I64Mul);
        b.set(r);
        // Overflow if a != 0 and (r / a != b, or a == -1 and b == MIN).
        b.get(0);
        b.op(Op::I64Eqz);
        b.op(Op::I32Eqz);
        b.if_(|b| {
            b.get(0);
            b.i64(-1);
            b.op(Op::I64Eq);
            b.get(1);
            b.i64(i64::MIN);
            b.op(Op::I64Eq);
            b.op(Op::I32And);
            b.if_(|b| b.trap());
            b.get(r);
            b.get(0);
            b.op(Op::I64DivS);
            b.get(1);
            b.op(Op::I64Ne);
            b.if_(|b| b.trap());
        });
        b.get(r);
        b.finish("rt_mul_ovf", None)
    }
}
