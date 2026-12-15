// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! The runtime every compiled module carries (docs/decisions.md D23):
//! allocation, reference counting, strings and number formatting, written
//! as IR. Runtime helpers *borrow* their arguments and return owned (+1)
//! results; the caller releases what it passed.

use varde_rt::layout::{
    ARR_CAP, ARR_ELEMS, ARR_LEN, DROP, HEADER, IMMORTAL, RC, SIZE, STR_BYTES, STR_LEN, WEAK,
};

use crate::builder::{FuncBuilder, Label};
use crate::ir::{
    BlockType, Func, FuncId, Global, GlobalId, Import, Instr, Mem, Module, Op, ValType,
};

use ValType::{F64, I32, I64};

/// Largest payload served from the exact-size free lists. A larger block is
/// rounded up to a power of two (at least 1024) and has one free list per
/// class, so a freed block serves any later request of its class (D139).
const SMALL: i32 = 512;
/// Where the lists of the large classes start, in bytes from `freelists`:
/// the list of class `c` (1024 bytes is 10, 2 GiB is 31) is at
/// `BIG_LISTS + 4 * c`.
const BIG_LISTS: i32 = (SMALL / 8 + 1) * 4;
/// The exact float parser's numbers: 128 limbs of 32 bits, at most 770
/// significant digits (D155).
const BIG_LIMBS: i32 = 128;
const BIG_BYTES: i32 = BIG_LIMBS * 4;
const BIG_DIGITS: i32 = 770;

/// Simple Unicode case mapping (D159): runs of `lo, hi, delta, step` for the
/// one-to-one mappings of Latin-1, Latin Extended-A, Greek and Cyrillic;
/// `step` 2 means every second code point starting at `lo`. Generated from
/// the Unicode data and checked against Rust's `char` case mapping by
/// `crates/varde-cli/tests/unicode_case.rs`.
#[rustfmt::skip]
const CASE_UP: [i32; 164] = [
    181, 181, 743, 1, 224, 246, -32, 1, 248, 254, -32, 1, 255, 255, 121, 1,
    257, 303, -1, 2, 305, 305, -232, 1, 307, 311, -1, 2, 314, 328, -1, 2,
    331, 375, -1, 2, 378, 382, -1, 2, 383, 383, -300, 1, 881, 883, -1, 2,
    887, 887, -1, 1, 891, 893, 130, 1, 940, 940, -38, 1, 941, 943, -37, 1,
    945, 961, -32, 1, 962, 962, -31, 1, 963, 971, -32, 1, 972, 972, -64, 1,
    973, 974, -63, 1, 976, 976, -62, 1, 977, 977, -57, 1, 981, 981, -47, 1,
    982, 982, -54, 1, 983, 983, -8, 1, 985, 1007, -1, 2, 1008, 1008, -86, 1,
    1009, 1009, -80, 1, 1010, 1010, 7, 1, 1011, 1011, -116, 1, 1013, 1013, -96, 1,
    1016, 1016, -1, 1, 1019, 1019, -1, 1, 1072, 1103, -32, 1, 1104, 1119, -80, 1,
    1121, 1153, -1, 2, 1163, 1215, -1, 2, 1218, 1230, -1, 2, 1231, 1231, -15, 1,
    1233, 1279, -1, 2,
];
#[rustfmt::skip]
const CASE_LOW: [i32; 124] = [
    192, 214, 32, 1, 216, 222, 32, 1, 256, 302, 1, 2, 306, 310, 1, 2,
    313, 327, 1, 2, 330, 374, 1, 2, 376, 376, -121, 1, 377, 381, 1, 2,
    880, 882, 1, 2, 886, 886, 1, 1, 895, 895, 116, 1, 902, 902, 38, 1,
    904, 906, 37, 1, 908, 908, 64, 1, 910, 911, 63, 1, 913, 929, 32, 1,
    931, 939, 32, 1, 975, 975, 8, 1, 984, 1006, 1, 2, 1012, 1012, -60, 1,
    1015, 1015, 1, 1, 1017, 1017, -7, 1, 1018, 1018, 1, 1, 1021, 1023, -130, 1,
    1024, 1039, 80, 1, 1040, 1071, 32, 1, 1120, 1152, 1, 2, 1162, 1214, 1, 2,
    1216, 1216, 15, 1, 1217, 1229, 1, 2, 1232, 1278, 1, 2,
];

#[derive(Clone)]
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
    pub str_append: FuncId,
    pub str_eq: FuncId,
    pub str_cmp: FuncId,
    pub int_to_str: FuncId,
    pub uint_to_str: FuncId,
    pub float_to_str: FuncId,
    pub float32_to_str: FuncId,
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
    pub arr_alloc: FuncId,
    pub arr_reserve: FuncId,
    /// Drop function of an array whose elements are pointers.
    pub arr_ptr_drop: FuncId,
    /// Packs an array of bytes into one contiguous string block.
    pub bytes_pack: FuncId,
    /// Copies bytes from a string block into an array of UInt8.
    pub bytes_unpack: FuncId,
    /// Whether a string block's bytes are valid UTF-8.
    pub utf8_valid: FuncId,
    pub str_sub: FuncId,
    pub str_starts: FuncId,
    pub str_find: FuncId,
    pub str_bytes: FuncId,
    pub str_split: FuncId,
    pub str_repeat: FuncId,
    pub str_case: FuncId,
    pub parse_int: FuncId,
    pub parse_uint: FuncId,
    pub parse_float: FuncId,
    big_mul_add: FuncId,
    big_shl: FuncId,
    big_cmp: FuncId,
    big_sub: FuncId,
    big_bitlen: FuncId,
    float_exact: FuncId,
    pub hash_int: FuncId,
    pub hash_str: FuncId,
    pub dict_index: FuncId,
    pub dict_find_int: FuncId,
    pub dict_find_str: FuncId,
    pub dict_added: FuncId,
    pub dict_forget: FuncId,
    pub dict_find_gen: FuncId,
    pub sort: FuncId,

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
        let freelists = m.add_data(&[0; BIG_LISTS as usize + 32 * 4]);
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
            str_append: placeholder(m, "rt_str_append"),
            str_eq: placeholder(m, "rt_str_eq"),
            str_cmp: placeholder(m, "rt_str_cmp"),
            int_to_str: placeholder(m, "rt_int_to_str"),
            uint_to_str: placeholder(m, "rt_uint_to_str"),
            float_to_str: placeholder(m, "rt_float_to_str"),
            float32_to_str: placeholder(m, "rt_float32_to_str"),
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
            arr_alloc: placeholder(m, "rt_arr_alloc"),
            arr_reserve: placeholder(m, "rt_arr_reserve"),
            arr_ptr_drop: placeholder(m, "rt_arr_ptr_drop"),
            bytes_pack: placeholder(m, "rt_bytes_pack"),
            bytes_unpack: placeholder(m, "rt_bytes_unpack"),
            utf8_valid: placeholder(m, "rt_utf8_valid"),
            str_sub: placeholder(m, "rt_str_sub"),
            str_starts: placeholder(m, "rt_str_starts"),
            str_find: placeholder(m, "rt_str_find"),
            str_bytes: placeholder(m, "rt_str_bytes"),
            str_split: placeholder(m, "rt_str_split"),
            str_repeat: placeholder(m, "rt_str_repeat"),
            str_case: placeholder(m, "rt_str_case"),
            parse_int: placeholder(m, "rt_parse_int"),
            parse_uint: placeholder(m, "rt_parse_uint"),
            parse_float: placeholder(m, "rt_parse_float"),
            big_mul_add: placeholder(m, "rt_big_mul_add"),
            big_shl: placeholder(m, "rt_big_shl"),
            big_cmp: placeholder(m, "rt_big_cmp"),
            big_sub: placeholder(m, "rt_big_sub"),
            big_bitlen: placeholder(m, "rt_big_bitlen"),
            float_exact: placeholder(m, "rt_float_exact"),
            hash_int: placeholder(m, "rt_hash_int"),
            hash_str: placeholder(m, "rt_hash_str"),
            dict_index: placeholder(m, "rt_dict_index"),
            dict_find_int: placeholder(m, "rt_dict_find_int"),
            dict_find_str: placeholder(m, "rt_dict_find_str"),
            dict_added: placeholder(m, "rt_dict_added"),
            dict_forget: placeholder(m, "rt_dict_forget"),
            dict_find_gen: placeholder(m, "rt_dict_find_gen"),
            sort: placeholder(m, "rt_sort"),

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
        Self::put(m, self.str_append, self.str_append_fn());
        Self::put(m, self.str_eq, self.str_eq_fn());
        Self::put(m, self.str_cmp, self.str_cmp_fn());
        Self::put(m, self.int_to_str, self.int_to_str_fn(true));
        Self::put(m, self.uint_to_str, self.int_to_str_fn(false));
        let float_to_str = self.float_to_str_fn(m, false);
        Self::put(m, self.float_to_str, float_to_str);
        let float32_to_str = self.float_to_str_fn(m, true);
        Self::put(m, self.float32_to_str, float32_to_str);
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
        Self::put(m, self.arr_alloc, self.arr_alloc_fn());
        Self::put(m, self.arr_reserve, self.arr_reserve_fn());
        Self::put(m, self.arr_ptr_drop, self.arr_ptr_drop_fn());
        Self::put(m, self.bytes_pack, self.bytes_pack_fn());
        Self::put(m, self.bytes_unpack, self.bytes_unpack_fn());
        Self::put(m, self.utf8_valid, self.utf8_valid_fn());
        Self::put(m, self.str_sub, self.str_sub_fn());
        Self::put(m, self.str_starts, self.str_starts_fn());
        Self::put(m, self.str_find, self.str_find_fn());
        Self::put(m, self.str_bytes, self.str_bytes_fn());
        let split = self.str_split_fn(m);
        Self::put(m, self.str_split, split);
        Self::put(m, self.str_repeat, self.str_repeat_fn());
        Self::put(m, self.str_case, self.str_case_fn());
        Self::put(m, self.parse_int, self.parse_int_fn());
        Self::put(m, self.parse_uint, self.parse_uint_fn());
        Self::put(m, self.parse_float, self.parse_float_fn());
        Self::put(m, self.big_mul_add, self.big_mul_add_fn());
        Self::put(m, self.big_shl, self.big_shl_fn());
        Self::put(m, self.big_cmp, self.big_cmp_fn());
        Self::put(m, self.big_sub, self.big_sub_fn());
        Self::put(m, self.big_bitlen, self.big_bitlen_fn());
        Self::put(m, self.float_exact, self.float_exact_fn());
        Self::put(m, self.hash_int, self.hash_int_fn());
        Self::put(m, self.hash_str, self.hash_str_fn());
        Self::put(m, self.dict_index, self.dict_index_fn());
        Self::put(m, self.dict_find_int, self.dict_find_fn(false));
        Self::put(m, self.dict_find_str, self.dict_find_fn(true));
        Self::put(m, self.dict_added, self.dict_added_fn());
        Self::put(m, self.dict_forget, self.dict_forget_fn());
        Self::put(m, self.dict_find_gen, self.dict_find_gen_fn());
        Self::put(m, self.sort, self.sort_fn());
        let mut b = FuncBuilder::new(&[], &[I32]);
        b.global_get(self.live);
        Self::put(
            m,
            self.live_count,
            b.finish("rt_live", Some(varde_rt::LIVE_EXPORT)),
        );
    }

    /// Address of byte `i` of string `s`, minus `STR_BYTES`.
    fn byte_at(b: &mut FuncBuilder, s: u32, i: u32) {
        b.get(s);
        b.get(i);
        b.op(Op::I32Add);
    }

    fn str_len(b: &mut FuncBuilder, s: u32) {
        b.get(s);
        b.load(Mem::I32, STR_LEN);
    }

    /// `for i in from..<to` over i32 locals.
    fn range(b: &mut FuncBuilder, i: u32, to: u32, body: impl FnOnce(&mut FuncBuilder, Label)) {
        b.while_(
            |b| {
                b.get(i);
                b.get(to);
                b.op(Op::I32LtS);
            },
            |b, exit, _| {
                body(b, exit);
                b.get(i);
                b.i32(1);
                b.op(Op::I32Add);
                b.set(i);
            },
        );
    }

    /// `str_sub(s, start, len) -> String`: bytes `start..<start+len`.
    fn str_sub_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32, I32, I32], &[I32]);
        let r = b.local(I32);
        b.get(2);
        b.call(self.str_new);
        b.tee(r);
        b.i32(STR_BYTES as i32);
        b.op(Op::I32Add);
        Self::byte_at(&mut b, 0, 1);
        b.i32(STR_BYTES as i32);
        b.op(Op::I32Add);
        b.get(2);
        b.emit(Instr::MemoryCopy);
        b.get(r);
        b.finish("rt_str_sub", None)
    }

    /// `str_starts(s, p, at) -> Bool`: whether `p` is in `s` at byte `at`.
    fn str_starts_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32, I32, I32], &[I32]);
        let (s, p, at) = (0, 1, 2);
        let (n, i) = (b.local(I32), b.local(I32));
        Self::str_len(&mut b, p);
        b.set(n);
        b.get(at);
        b.get(n);
        b.op(Op::I32Add);
        Self::str_len(&mut b, s);
        b.op(Op::I32GtU);
        b.if_(|b| {
            b.i32(0);
            b.emit(Instr::Return);
        });
        Self::range(&mut b, i, n, |b, _| {
            b.get(s);
            b.get(at);
            b.op(Op::I32Add);
            b.get(i);
            b.op(Op::I32Add);
            b.load(Mem::I32U8, STR_BYTES);
            Self::byte_at(b, p, i);
            b.load(Mem::I32U8, STR_BYTES);
            b.op(Op::I32Ne);
            b.if_(|b| {
                b.i32(0);
                b.emit(Instr::Return);
            });
        });
        b.i32(1);
        b.finish("rt_str_starts", None)
    }

    /// `str_find(s, p, from) -> i32`: first byte position of `p` in `s`
    /// at or after `from`, or -1.
    fn str_find_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32, I32, I32], &[I32]);
        let (s, p, from) = (0, 1, 2);
        let last = b.local(I32);
        Self::str_len(&mut b, s);
        Self::str_len(&mut b, p);
        b.op(Op::I32Sub);
        b.i32(1);
        b.op(Op::I32Add);
        b.set(last);
        Self::range(&mut b, from, last, |b, _| {
            b.get(s);
            b.get(p);
            b.get(from);
            b.call(self.str_starts);
            b.if_(|b| {
                b.get(from);
                b.emit(Instr::Return);
            });
        });
        b.i32(-1);
        b.finish("rt_str_find", None)
    }

    /// `str_bytes(s) -> [UInt8]`.
    fn str_bytes_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32], &[I32]);
        let (n, a, i) = (b.local(I32), b.local(I32), b.local(I32));
        Self::str_len(&mut b, 0);
        b.tee(n);
        b.i32(-1);
        b.call(self.arr_alloc);
        b.tee(a);
        b.get(n);
        b.store(Mem::I32, ARR_LEN);
        Self::range(&mut b, i, n, |b, _| {
            b.get(a);
            b.get(i);
            b.i32(8);
            b.op(Op::I32Mul);
            b.op(Op::I32Add);
            Self::byte_at(b, 0, i);
            b.load(Mem::I32U8, STR_BYTES);
            b.op(Op::I64ExtendI32U);
            b.store(Mem::I64, ARR_ELEMS);
        });
        b.get(a);
        b.finish("rt_str_bytes", None)
    }

    /// `str_split(s, sep) -> [String]`, keeping empty parts; an empty
    /// separator gives `[s]`.
    fn str_split_fn(&self, m: &mut Module) -> Func {
        let drop = m.table_index(self.arr_ptr_drop) as i32;
        let mut b = FuncBuilder::new(&[I32, I32], &[I32]);
        let (s, sep) = (0, 1);
        let (a, at, hit, n) = (b.local(I32), b.local(I32), b.local(I32), b.local(I32));
        b.i32(4);
        b.i32(drop);
        b.call(self.arr_alloc);
        b.set(a);
        // Appends s[at..<end] to a.
        let push = |b: &mut FuncBuilder, end: &dyn Fn(&mut FuncBuilder)| {
            b.get(a);
            b.get(a);
            b.load(Mem::I32, ARR_LEN);
            b.i32(1);
            b.op(Op::I32Add);
            b.i32(1);
            b.call(self.arr_reserve);
            b.set(a);
            b.get(a);
            b.load(Mem::I32, ARR_LEN);
            b.set(n);
            b.get(a);
            b.get(n);
            b.i32(8);
            b.op(Op::I32Mul);
            b.op(Op::I32Add);
            b.get(s);
            b.get(at);
            end(b);
            b.get(at);
            b.op(Op::I32Sub);
            b.call(self.str_sub);
            b.store(Mem::I32, ARR_ELEMS);
            b.get(a);
            b.get(n);
            b.i32(1);
            b.op(Op::I32Add);
            b.store(Mem::I32, ARR_LEN);
        };
        Self::str_len(&mut b, sep);
        b.if_(|b| {
            b.loop_(BlockType::Empty, |b, again| {
                b.get(s);
                b.get(sep);
                b.get(at);
                b.call(self.str_find);
                b.tee(hit);
                b.i32(0);
                b.op(Op::I32GeS);
                b.if_(|b| {
                    push(b, &|b| b.get(hit));
                    b.get(hit);
                    Self::str_len(b, sep);
                    b.op(Op::I32Add);
                    b.set(at);
                    b.br(again);
                });
            });
        });
        push(&mut b, &|b| Self::str_len(b, s));
        b.get(a);
        b.finish("rt_str_split", None)
    }

    /// `str_repeat(s, n) -> String`; traps for negative `n`.
    fn str_repeat_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32, I64], &[I32]);
        let (len, r, i, n) = (b.local(I32), b.local(I32), b.local(I32), b.local(I32));
        b.get(1);
        b.i64(0x7fff_ffff);
        b.op(Op::I64GtU);
        b.if_(|b| b.trap());
        b.get(1);
        b.op(Op::I32WrapI64);
        b.set(n);
        Self::str_len(&mut b, 0);
        b.tee(len);
        b.op(Op::I64ExtendI32U);
        b.get(1);
        b.op(Op::I64Mul);
        b.i64(0x7fff_ffff);
        b.op(Op::I64GtU);
        b.if_(|b| b.trap());
        b.get(len);
        b.get(n);
        b.op(Op::I32Mul);
        b.call(self.str_new);
        b.set(r);
        Self::range(&mut b, i, n, |b, _| {
            b.get(r);
            b.get(i);
            b.get(len);
            b.op(Op::I32Mul);
            b.op(Op::I32Add);
            b.i32(STR_BYTES as i32);
            b.op(Op::I32Add);
            b.get(0);
            b.i32(STR_BYTES as i32);
            b.op(Op::I32Add);
            b.get(len);
            b.emit(Instr::MemoryCopy);
        });
        b.get(r);
        b.finish("rt_str_repeat", None)
    }

    /// Applies the case mapping `rules` to the code point in local `orig`,
    /// leaving the result in `cp`. The runs are disjoint, so at most one
    /// of them fires.
    fn case_rules(b: &mut FuncBuilder, orig: u32, cp: u32, rules: &[i32]) {
        for r in rules.chunks(4) {
            let (lo, hi, delta, step) = (r[0], r[1], r[2], r[3]);
            b.get(orig);
            b.i32(lo);
            b.op(Op::I32GeU);
            b.get(orig);
            b.i32(hi);
            b.op(Op::I32LeU);
            b.op(Op::I32And);
            if step == 2 {
                b.get(orig);
                b.i32(lo);
                b.op(Op::I32Sub);
                b.i32(1);
                b.op(Op::I32And);
                b.op(Op::I32Eqz);
                b.op(Op::I32And);
            }
            b.if_(|b| {
                b.get(orig);
                b.i32(delta);
                b.op(Op::I32Add);
                b.set(cp);
            });
        }
    }

    /// `str_case(s, upper) -> String`: the letters of Latin-1, Latin
    /// Extended-A, Greek and Cyrillic that have a one-to-one case mapping
    /// change case; everything else stays (D159).
    fn str_case_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32, I32], &[I32]);
        let (acc, at, v, cp, piece, next, orig) = (
            b.local(I32),
            b.local(I32),
            b.local(I64),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
        );
        b.i32(0);
        b.call(self.str_new);
        b.set(acc);
        b.while_(
            |b| {
                b.get(at);
                Self::str_len(b, 0);
                b.op(Op::I32LtU);
            },
            |b, _, _| {
                b.get(0);
                b.get(at);
                b.call(self.str_next);
                b.tee(v);
                b.op(Op::I32WrapI64);
                b.set(next);
                b.get(v);
                b.i64(32);
                b.op(Op::I64ShrU);
                b.op(Op::I32WrapI64);
                b.tee(orig);
                b.set(cp);
                // a–z and A–Z, then the table for the rest.
                b.get(1);
                b.if_else(
                    BlockType::Empty,
                    |b| {
                        Self::case_rules(b, orig, cp, &[0x61, 0x7a, -0x20, 1]);
                        Self::case_rules(b, orig, cp, &CASE_UP);
                    },
                    |b| {
                        Self::case_rules(b, orig, cp, &[0x41, 0x5a, 0x20, 1]);
                        Self::case_rules(b, orig, cp, &CASE_LOW);
                    },
                );
                // acc = acc + char
                b.get(acc);
                b.get(cp);
                b.call(self.char_to_str);
                b.tee(piece);
                b.call(self.str_concat);
                b.get(acc);
                b.call(self.release);
                b.get(piece);
                b.call(self.release);
                b.set(acc);
                b.get(next);
                b.set(at);
            },
        );
        b.get(acc);
        b.finish("rt_str_case", None)
    }

    /// `parse_int(s) -> (value, ok)`: optional sign and decimal digits,
    /// nothing else; not ok on overflow.
    fn parse_int_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32], &[I64, I32]);
        let (i, n, neg, d, v) = (
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I64),
        );
        Self::str_len(&mut b, 0);
        b.set(n);
        Self::byte_at(&mut b, 0, i);
        b.load(Mem::I32U8, STR_BYTES);
        b.set(d);
        b.get(n);
        b.i32(0);
        b.op(Op::I32Ne);
        b.get(d);
        b.i32(0x2d);
        b.op(Op::I32Eq);
        b.get(d);
        b.i32(0x2b);
        b.op(Op::I32Eq);
        b.op(Op::I32Or);
        b.op(Op::I32And);
        b.if_(|b| {
            b.get(d);
            b.i32(0x2d);
            b.op(Op::I32Eq);
            b.set(neg);
            b.i32(1);
            b.set(i);
        });
        // No digits at all is not a number.
        b.get(i);
        b.get(n);
        b.op(Op::I32GeU);
        b.if_(|b| {
            b.i64(0);
            b.i32(0);
            b.emit(Instr::Return);
        });
        Self::range(&mut b, i, n, |b, _| {
            Self::byte_at(b, 0, i);
            b.load(Mem::I32U8, STR_BYTES);
            b.i32(0x30);
            b.op(Op::I32Sub);
            b.tee(d);
            b.i32(9);
            b.op(Op::I32GtU);
            // Accumulate negatively so Int.min fits.
            b.get(v);
            b.i64(-922337203685477580);
            b.op(Op::I64LtS);
            b.op(Op::I32Or);
            b.if_(|b| {
                b.i64(0);
                b.i32(0);
                b.emit(Instr::Return);
            });
            b.get(v);
            b.i64(10);
            b.op(Op::I64Mul);
            b.get(d);
            b.op(Op::I64ExtendI32U);
            b.op(Op::I64Sub);
            b.tee(v);
            b.i64(0);
            b.op(Op::I64GtS);
            b.if_(|b| {
                b.i64(0);
                b.i32(0);
                b.emit(Instr::Return);
            });
        });
        b.get(neg);
        b.if_else(
            BlockType::Empty,
            |_| {},
            |b| {
                // -Int.min does not fit.
                b.get(v);
                b.i64(i64::MIN);
                b.op(Op::I64Eq);
                b.if_(|b| {
                    b.i64(0);
                    b.i32(0);
                    b.emit(Instr::Return);
                });
                b.i64(0);
                b.get(v);
                b.op(Op::I64Sub);
                b.set(v);
            },
        );
        b.get(v);
        b.i32(1);
        b.finish("rt_parse_int", None)
    }

    /// `parse_uint(s) -> (value, ok)`: `[+]digits` (or `-` before zeros) as a
    /// `UInt64`, the whole range of the type (D156). `ok` is 0 for anything
    /// else, including a value of 2^64 or more.
    fn parse_uint_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32], &[I64, I32]);
        let (i, n, neg, d, v) = (
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I64),
        );
        Self::str_len(&mut b, 0);
        b.set(n);
        Self::byte_at(&mut b, 0, i);
        b.load(Mem::I32U8, STR_BYTES);
        b.set(d);
        b.get(n);
        b.i32(0);
        b.op(Op::I32Ne);
        b.get(d);
        b.i32(0x2d);
        b.op(Op::I32Eq);
        b.get(d);
        b.i32(0x2b);
        b.op(Op::I32Eq);
        b.op(Op::I32Or);
        b.op(Op::I32And);
        b.if_(|b| {
            b.get(d);
            b.i32(0x2d);
            b.op(Op::I32Eq);
            b.set(neg);
            b.i32(1);
            b.set(i);
        });
        // No digits at all is not a number.
        b.get(i);
        b.get(n);
        b.op(Op::I32GeU);
        b.if_(|b| {
            b.i64(0);
            b.i32(0);
            b.emit(Instr::Return);
        });
        Self::range(&mut b, i, n, |b, _| {
            Self::byte_at(b, 0, i);
            b.load(Mem::I32U8, STR_BYTES);
            b.i32(0x30);
            b.op(Op::I32Sub);
            b.tee(d);
            b.i32(9);
            b.op(Op::I32GtU);
            // v * 10 + d must stay below 2^64: v <= (2^64 - 1) / 10, and
            // when it is equal, the digit is at most 5.
            b.get(v);
            b.i64(1_844_674_407_370_955_161);
            b.op(Op::I64GtU);
            b.op(Op::I32Or);
            b.get(v);
            b.i64(1_844_674_407_370_955_161);
            b.op(Op::I64Eq);
            b.get(d);
            b.i32(5);
            b.op(Op::I32GtU);
            b.op(Op::I32And);
            b.op(Op::I32Or);
            b.if_(|b| {
                b.i64(0);
                b.i32(0);
                b.emit(Instr::Return);
            });
            b.get(v);
            b.i64(10);
            b.op(Op::I64Mul);
            b.get(d);
            b.op(Op::I64ExtendI32U);
            b.op(Op::I64Add);
            b.set(v);
        });
        // A minus sign only goes with zero.
        b.get(neg);
        b.get(v);
        b.i64(0);
        b.op(Op::I64Ne);
        b.op(Op::I32And);
        b.if_(|b| {
            b.i64(0);
            b.i32(0);
            b.emit(Instr::Return);
        });
        b.get(v);
        b.i32(1);
        b.finish("rt_parse_uint", None)
    }

    /// `big_mul_add(x, len, m, a) -> len`: `x = x * m + a` on a number of `len`
    /// 32-bit limbs (little endian, top limb not zero); returns the new length.
    fn big_mul_add_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32, I32, I32, I32], &[I32]);
        let (i, carry, t, limb) = (b.local(I32), b.local(I64), b.local(I64), b.local(I64));
        b.get(3);
        b.op(Op::I64ExtendI32U);
        b.set(carry);
        b.block(BlockType::Empty, |b, done| {
            b.loop_(BlockType::Empty, |b, again| {
                // Stop once the limbs are used up and nothing carries.
                b.get(i);
                b.get(1);
                b.op(Op::I32GeU);
                b.get(carry);
                b.op(Op::I64Eqz);
                b.op(Op::I32And);
                b.br_if(done);
                b.get(i);
                b.get(1);
                b.op(Op::I32LtU);
                b.if_else(
                    BlockType::Value(I64),
                    |b| {
                        b.get(0);
                        b.get(i);
                        b.i32(2);
                        b.op(Op::I32Shl);
                        b.op(Op::I32Add);
                        b.load(Mem::I32, 0);
                        b.op(Op::I64ExtendI32U);
                    },
                    |b| b.i64(0),
                );
                b.set(limb);
                b.get(limb);
                b.get(2);
                b.op(Op::I64ExtendI32U);
                b.op(Op::I64Mul);
                b.get(carry);
                b.op(Op::I64Add);
                b.set(t);
                b.get(0);
                b.get(i);
                b.i32(2);
                b.op(Op::I32Shl);
                b.op(Op::I32Add);
                b.get(t);
                b.op(Op::I32WrapI64);
                b.store(Mem::I32, 0);
                b.get(t);
                b.i64(32);
                b.op(Op::I64ShrU);
                b.set(carry);
                b.get(i);
                b.i32(1);
                b.op(Op::I32Add);
                b.set(i);
                b.br(again);
            });
        });
        b.get(i);
        b.finish("rt_big_mul_add", None)
    }

    /// `big_shl(dst, src, len, bits) -> len`: `dst = src << bits` (`dst` may be
    /// `src`); returns the new length.
    fn big_shl_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32, I32, I32, I32], &[I32]);
        let (i, limbs, sh, j, out) = (
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
        );
        let (hi, lo) = (b.local(I64), b.local(I64));
        b.get(3);
        b.i32(5);
        b.op(Op::I32ShrU);
        b.set(limbs);
        b.get(3);
        b.i32(31);
        b.op(Op::I32And);
        b.set(sh);
        // Zero stays zero.
        b.get(2);
        b.op(Op::I32Eqz);
        b.if_(|b| {
            b.i32(0);
            b.emit(Instr::Return);
        });
        b.get(2);
        b.get(limbs);
        b.op(Op::I32Add);
        b.set(out);
        // `out` limbs hold the number, plus one more for what spills over.
        b.get(out);
        b.set(i);
        b.while_(
            |b| {
                b.get(i);
                b.i32(0);
                b.op(Op::I32GeS);
            },
            |b, _, _| {
                b.get(i);
                b.get(limbs);
                b.op(Op::I32Sub);
                b.set(j);
                // hi = src[j], lo = src[j - 1]; 0 outside 0..len.
                for (target, back) in [(hi, 0), (lo, 1)] {
                    b.get(j);
                    b.i32(back);
                    b.op(Op::I32Sub);
                    b.i32(0);
                    b.op(Op::I32GeS);
                    b.get(j);
                    b.i32(back);
                    b.op(Op::I32Sub);
                    b.get(2);
                    b.op(Op::I32LtS);
                    b.op(Op::I32And);
                    b.if_else(
                        BlockType::Value(I64),
                        |b| {
                            b.get(1);
                            b.get(j);
                            b.i32(back);
                            b.op(Op::I32Sub);
                            b.i32(2);
                            b.op(Op::I32Shl);
                            b.op(Op::I32Add);
                            b.load(Mem::I32, 0);
                            b.op(Op::I64ExtendI32U);
                        },
                        |b| b.i64(0),
                    );
                    b.set(target);
                }
                b.get(0);
                b.get(i);
                b.i32(2);
                b.op(Op::I32Shl);
                b.op(Op::I32Add);
                b.get(hi);
                b.i64(32);
                b.op(Op::I64Shl);
                b.get(lo);
                b.op(Op::I64Or);
                b.i64(32);
                b.get(sh);
                b.op(Op::I64ExtendI32U);
                b.op(Op::I64Sub);
                b.op(Op::I64ShrU);
                b.op(Op::I32WrapI64);
                b.store(Mem::I32, 0);
                b.get(i);
                b.i32(1);
                b.op(Op::I32Sub);
                b.set(i);
            },
        );
        // The length is `out` or `out + 1`, whichever has a top limb.
        b.get(out);
        b.i32(1);
        b.op(Op::I32Add);
        b.set(out);
        b.while_(
            |b| {
                b.get(out);
                b.i32(0);
                b.op(Op::I32GtU);
                b.get(0);
                b.get(out);
                b.i32(1);
                b.op(Op::I32Sub);
                b.i32(2);
                b.op(Op::I32Shl);
                b.op(Op::I32Add);
                b.load(Mem::I32, 0);
                b.op(Op::I32Eqz);
                b.op(Op::I32And);
            },
            |b, _, _| {
                b.get(out);
                b.i32(1);
                b.op(Op::I32Sub);
                b.set(out);
            },
        );
        b.get(out);
        b.finish("rt_big_shl", None)
    }

    /// `big_cmp(a, la, b, lb) -> -1, 0 or 1`.
    fn big_cmp_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32, I32, I32, I32], &[I32]);
        let (i, x, y) = (b.local(I32), b.local(I32), b.local(I32));
        b.get(1);
        b.get(3);
        b.op(Op::I32Ne);
        b.if_(|b| {
            b.get(1);
            b.get(3);
            b.op(Op::I32LtU);
            b.if_else(BlockType::Value(I32), |b| b.i32(-1), |b| b.i32(1));
            b.emit(Instr::Return);
        });
        b.get(1);
        b.set(i);
        b.while_(
            |b| {
                b.get(i);
                b.i32(0);
                b.op(Op::I32GtS);
            },
            |b, _, _| {
                b.get(i);
                b.i32(1);
                b.op(Op::I32Sub);
                b.set(i);
                for (value, base) in [(x, 0), (y, 2)] {
                    b.get(base);
                    b.get(i);
                    b.i32(2);
                    b.op(Op::I32Shl);
                    b.op(Op::I32Add);
                    b.load(Mem::I32, 0);
                    b.set(value);
                }
                b.get(x);
                b.get(y);
                b.op(Op::I32Ne);
                b.if_(|b| {
                    b.get(x);
                    b.get(y);
                    b.op(Op::I32LtU);
                    b.if_else(BlockType::Value(I32), |b| b.i32(-1), |b| b.i32(1));
                    b.emit(Instr::Return);
                });
            },
        );
        b.i32(0);
        b.finish("rt_big_cmp", None)
    }

    /// `big_sub(a, la, b, lb) -> len`: `a -= b`, where `a >= b`; returns the
    /// new length of `a`.
    fn big_sub_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32, I32, I32, I32], &[I32]);
        let (i, len) = (b.local(I32), b.local(I32));
        let (borrow, t, y) = (b.local(I64), b.local(I64), b.local(I64));
        b.while_(
            |b| {
                b.get(i);
                b.get(1);
                b.op(Op::I32LtU);
            },
            |b, _, _| {
                b.get(i);
                b.get(3);
                b.op(Op::I32LtU);
                b.if_else(
                    BlockType::Value(I64),
                    |b| {
                        b.get(2);
                        b.get(i);
                        b.i32(2);
                        b.op(Op::I32Shl);
                        b.op(Op::I32Add);
                        b.load(Mem::I32, 0);
                        b.op(Op::I64ExtendI32U);
                    },
                    |b| b.i64(0),
                );
                b.set(y);
                b.get(0);
                b.get(i);
                b.i32(2);
                b.op(Op::I32Shl);
                b.op(Op::I32Add);
                b.load(Mem::I32, 0);
                b.op(Op::I64ExtendI32U);
                b.get(y);
                b.op(Op::I64Sub);
                b.get(borrow);
                b.op(Op::I64Sub);
                b.set(t);
                b.get(0);
                b.get(i);
                b.i32(2);
                b.op(Op::I32Shl);
                b.op(Op::I32Add);
                b.get(t);
                b.op(Op::I32WrapI64);
                b.store(Mem::I32, 0);
                b.get(t);
                b.i64(63);
                b.op(Op::I64ShrU);
                b.set(borrow);
                b.get(i);
                b.i32(1);
                b.op(Op::I32Add);
                b.set(i);
            },
        );
        b.get(1);
        b.set(len);
        b.while_(
            |b| {
                b.get(len);
                b.i32(0);
                b.op(Op::I32GtU);
                b.get(0);
                b.get(len);
                b.i32(1);
                b.op(Op::I32Sub);
                b.i32(2);
                b.op(Op::I32Shl);
                b.op(Op::I32Add);
                b.load(Mem::I32, 0);
                b.op(Op::I32Eqz);
                b.op(Op::I32And);
            },
            |b, _, _| {
                b.get(len);
                b.i32(1);
                b.op(Op::I32Sub);
                b.set(len);
            },
        );
        b.get(len);
        b.finish("rt_big_sub", None)
    }

    /// `big_bitlen(x, len)`: the number of bits of `x`, 0 for zero.
    fn big_bitlen_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32, I32], &[I32]);
        let (v, n) = (b.local(I32), b.local(I32));
        b.get(1);
        b.op(Op::I32Eqz);
        b.if_(|b| {
            b.i32(0);
            b.emit(Instr::Return);
        });
        b.get(0);
        b.get(1);
        b.i32(1);
        b.op(Op::I32Sub);
        b.i32(2);
        b.op(Op::I32Shl);
        b.op(Op::I32Add);
        b.load(Mem::I32, 0);
        b.set(v);
        b.while_(
            |b| b.get(v),
            |b, _, _| {
                b.get(v);
                b.i32(1);
                b.op(Op::I32ShrU);
                b.set(v);
                b.get(n);
                b.i32(1);
                b.op(Op::I32Add);
                b.set(n);
            },
        );
        b.get(1);
        b.i32(1);
        b.op(Op::I32Sub);
        b.i32(5);
        b.op(Op::I32Shl);
        b.get(n);
        b.op(Op::I32Add);
        b.finish("rt_big_bitlen", None)
    }

    /// `float_exact(s, e) -> (value, ok)`: the digits of the number text `s`
    /// (a validated `[-]digits[.digits][e[-]digits]`) times `10^e`, rounded to
    /// the nearest double with ties to even. Exact: the digits go into a
    /// binary integer, the quotient of the two integers is found bit by bit,
    /// and what is left over decides the rounding. `ok` is 0 on overflow.
    fn float_exact_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32, I32], &[F64, I32]);
        let (p, nn, mm, tt, i, n, d, sig, trunc, la, lb, sh) = (
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
        );
        let (j, nbits, ex, prec, shift, k, c) = (
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
        );
        let (q, mant, rem, half, bits, tmp) = (
            b.local(I64),
            b.local(I64),
            b.local(I64),
            b.local(I64),
            b.local(I64),
            b.local(I64),
        );
        let result = b.local(F64);
        let (ok, cnt, ln, lm, lt, pw) = (
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
        );
        b.i32(BIG_BYTES * 3 + 8);
        b.i32(-1);
        b.call(self.alloc);
        b.set(p);
        b.get(p);
        b.i32(STR_BYTES as i32);
        b.op(Op::I32Add);
        b.set(nn);
        b.get(nn);
        b.i32(BIG_BYTES);
        b.op(Op::I32Add);
        b.set(mm);
        b.get(mm);
        b.i32(BIG_BYTES);
        b.op(Op::I32Add);
        b.set(tt);
        // N = 0 and M = 1.
        b.get(mm);
        b.i32(1);
        b.store(Mem::I32, 0);
        b.i32(1);
        b.set(lm);
        // The digits go into N; those past `BIG_DIGITS` only set `trunc`.
        Self::str_len(&mut b, 0);
        b.set(n);
        b.i32(0);
        b.set(i);
        b.get(0);
        b.load(Mem::I32U8, STR_BYTES);
        b.i32(0x2d);
        b.op(Op::I32Eq);
        b.if_(|b| {
            b.i32(1);
            b.set(i);
        });
        b.block(BlockType::Empty, |b, done| {
            b.loop_(BlockType::Empty, |b, again| {
                b.get(i);
                b.get(n);
                b.op(Op::I32GeU);
                b.br_if(done);
                Self::byte_at(b, 0, i);
                b.load(Mem::I32U8, STR_BYTES);
                b.set(c);
                b.get(c);
                b.i32(0x20);
                b.op(Op::I32Or);
                b.i32(0x65);
                b.op(Op::I32Eq);
                b.br_if(done);
                b.get(i);
                b.i32(1);
                b.op(Op::I32Add);
                b.set(i);
                b.get(c);
                b.i32(0x2e);
                b.op(Op::I32Eq);
                b.br_if(again);
                b.get(c);
                b.i32(0x30);
                b.op(Op::I32Sub);
                b.set(d);
                // A leading zero adds nothing.
                b.get(sig);
                b.get(d);
                b.op(Op::I32Or);
                b.op(Op::I32Eqz);
                b.br_if(again);
                b.get(sig);
                b.i32(BIG_DIGITS);
                b.op(Op::I32LtU);
                b.if_else(
                    BlockType::Empty,
                    |b| {
                        b.get(nn);
                        b.get(ln);
                        b.i32(10);
                        b.get(d);
                        b.call(self.big_mul_add);
                        b.set(ln);
                    },
                    |b| {
                        b.get(d);
                        b.if_(|b| {
                            b.i32(1);
                            b.set(trunc);
                        });
                    },
                );
                b.get(sig);
                b.i32(1);
                b.op(Op::I32Add);
                b.set(sig);
                b.br(again);
            });
        });
        b.get(sig);
        b.op(Op::I32Eqz);
        b.if_(|b| {
            b.get(p);
            b.call(self.release);
            b.f64(0.0);
            b.i32(1);
            b.emit(Instr::Return);
        });
        // N = digits * 10^e if e >= 0, else M = 10^-e: nine digits at a time.
        b.i32(0);
        b.get(1);
        b.op(Op::I32Sub);
        b.get(1);
        b.get(1);
        b.i32(0);
        b.op(Op::I32LtS);
        b.emit(Instr::Select);
        b.set(cnt);
        for (base, len, positive) in [(nn, ln, true), (mm, lm, false)] {
            b.get(1);
            b.i32(0);
            b.op(Op::I32GeS);
            if !positive {
                b.op(Op::I32Eqz);
            }
            b.if_(|b| {
                b.while_(
                    |b| {
                        b.get(cnt);
                        b.i32(9);
                        b.op(Op::I32GeS);
                    },
                    |b, _, _| {
                        b.get(base);
                        b.get(len);
                        b.i32(1_000_000_000);
                        b.i32(0);
                        b.call(self.big_mul_add);
                        b.set(len);
                        b.get(cnt);
                        b.i32(9);
                        b.op(Op::I32Sub);
                        b.set(cnt);
                    },
                );
                b.i32(1);
                b.set(pw);
                b.while_(
                    |b| b.get(cnt),
                    |b, _, _| {
                        b.get(pw);
                        b.i32(10);
                        b.op(Op::I32Mul);
                        b.set(pw);
                        b.get(cnt);
                        b.i32(1);
                        b.op(Op::I32Sub);
                        b.set(cnt);
                    },
                );
                b.get(base);
                b.get(len);
                b.get(pw);
                b.i32(0);
                b.call(self.big_mul_add);
                b.set(len);
            });
        }
        // Scale so that N / M lies in (2^54, 2^56).
        b.get(nn);
        b.get(ln);
        b.call(self.big_bitlen);
        b.set(la);
        b.get(mm);
        b.get(lm);
        b.call(self.big_bitlen);
        b.set(lb);
        b.i32(55);
        b.get(la);
        b.get(lb);
        b.op(Op::I32Sub);
        b.op(Op::I32Sub);
        b.set(sh);
        b.get(sh);
        b.i32(0);
        b.op(Op::I32GeS);
        b.if_else(
            BlockType::Empty,
            |b| {
                b.get(nn);
                b.get(nn);
                b.get(ln);
                b.get(sh);
                b.call(self.big_shl);
                b.set(ln);
            },
            |b| {
                b.get(mm);
                b.get(mm);
                b.get(lm);
                b.i32(0);
                b.get(sh);
                b.op(Op::I32Sub);
                b.call(self.big_shl);
                b.set(lm);
            },
        );
        // q = floor(N / M), one bit at a time; what is left in N is the rest.
        b.i32(55);
        b.set(j);
        b.while_(
            |b| {
                b.get(j);
                b.i32(0);
                b.op(Op::I32GeS);
            },
            |b, _, _| {
                b.get(tt);
                b.get(mm);
                b.get(lm);
                b.get(j);
                b.call(self.big_shl);
                b.set(lt);
                b.get(nn);
                b.get(ln);
                b.get(tt);
                b.get(lt);
                b.call(self.big_cmp);
                b.i32(0);
                b.op(Op::I32GeS);
                b.if_(|b| {
                    b.get(nn);
                    b.get(ln);
                    b.get(tt);
                    b.get(lt);
                    b.call(self.big_sub);
                    b.set(ln);
                    b.get(q);
                    b.i64(1);
                    b.get(j);
                    b.op(Op::I64ExtendI32U);
                    b.op(Op::I64Shl);
                    b.op(Op::I64Or);
                    b.set(q);
                });
                b.get(j);
                b.i32(1);
                b.op(Op::I32Sub);
                b.set(j);
            },
        );
        b.get(ln);
        b.i32(0);
        b.op(Op::I32Ne);
        b.get(trunc);
        b.op(Op::I32Or);
        b.set(trunc);
        b.get(p);
        b.call(self.release);
        // The width of q, and the exponent of its leading bit.
        b.get(q);
        b.set(tmp);
        b.while_(
            |b| {
                b.get(tmp);
                b.op(Op::I64Eqz);
                b.op(Op::I32Eqz);
            },
            |b, _, _| {
                b.get(tmp);
                b.i64(1);
                b.op(Op::I64ShrU);
                b.set(tmp);
                b.get(nbits);
                b.i32(1);
                b.op(Op::I32Add);
                b.set(nbits);
            },
        );
        b.get(nbits);
        b.i32(1);
        b.op(Op::I32Sub);
        b.get(sh);
        b.op(Op::I32Sub);
        b.set(ex);
        // The precision: 53 bits, fewer for a subnormal.
        b.i32(53);
        b.set(prec);
        b.get(ex);
        b.i32(-1022);
        b.op(Op::I32LtS);
        b.if_(|b| {
            b.get(ex);
            b.i32(1075);
            b.op(Op::I32Add);
            b.set(prec);
        });
        // Too small even to round up to the least subnormal.
        b.get(prec);
        b.i32(0);
        b.op(Op::I32LtS);
        b.if_(|b| {
            b.f64(0.0);
            b.i32(1);
            b.emit(Instr::Return);
        });
        b.get(nbits);
        b.get(prec);
        b.op(Op::I32Sub);
        b.set(shift);
        b.get(q);
        b.get(shift);
        b.op(Op::I64ExtendI32U);
        b.op(Op::I64ShrU);
        b.set(mant);
        b.i64(1);
        b.get(shift);
        b.op(Op::I64ExtendI32U);
        b.op(Op::I64Shl);
        b.i64(1);
        b.op(Op::I64Sub);
        b.get(q);
        b.op(Op::I64And);
        b.set(rem);
        b.i64(1);
        b.get(shift);
        b.i32(1);
        b.op(Op::I32Sub);
        b.op(Op::I64ExtendI32U);
        b.op(Op::I64Shl);
        b.set(half);
        // Round to nearest, ties to even; anything left over breaks a tie up.
        b.get(rem);
        b.get(half);
        b.op(Op::I64GtU);
        b.get(rem);
        b.get(half);
        b.op(Op::I64Eq);
        b.get(trunc);
        b.get(mant);
        b.i64(1);
        b.op(Op::I64And);
        b.op(Op::I32WrapI64);
        b.op(Op::I32Or);
        b.op(Op::I32And);
        b.op(Op::I32Or);
        b.if_(|b| {
            b.get(mant);
            b.i64(1);
            b.op(Op::I64Add);
            b.set(mant);
        });
        b.get(mant);
        b.op(Op::I64Eqz);
        b.if_(|b| {
            b.f64(0.0);
            b.i32(1);
            b.emit(Instr::Return);
        });
        // value = mant * 2^k. The biased exponent field is k + 1075 for a
        // mantissa of 2^52 or more, and the carry into it does the rest.
        b.get(shift);
        b.get(sh);
        b.op(Op::I32Sub);
        b.set(k);
        b.get(k);
        b.i32(1075);
        b.op(Op::I32Add);
        b.op(Op::I64ExtendI32S);
        b.i64(52);
        b.op(Op::I64Shl);
        b.get(mant);
        b.i64(1 << 52);
        b.op(Op::I64Sub);
        b.op(Op::I64Add);
        b.set(bits);
        b.i32(1);
        b.set(ok);
        b.get(bits);
        b.i64(0x7ff0_0000_0000_0000);
        b.op(Op::I64GeU);
        b.if_(|b| {
            b.i32(0);
            b.set(ok);
            b.i64(0);
            b.set(bits);
        });
        b.get(bits);
        b.op(Op::F64ReinterpretI64);
        b.set(result);
        b.get(result);
        b.get(ok);
        b.finish("rt_float_exact", None)
    }

    /// `parse_float(s) -> (value, ok)`: `[-]digits[.digits][e[-]digits]`,
    /// rounded to the nearest double (D155). Up to 15 significant digits and
    /// a power of ten up to 22 take the fast exact path (one multiplication or
    /// division of two exact doubles); anything else goes through
    /// `float_exact`. A number too large for a double is not a number (`ok`
    /// is 0); one too small is zero.
    fn parse_float_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32], &[F64, I32]);
        let (i, n, d, neg, digits, exp, eneg, sig, fracd, ee, top, kept) = (
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
        );
        let (v, scale) = (b.local(F64), b.local(F64));
        let acc = b.local(I64);
        let fail = |b: &mut FuncBuilder| {
            b.f64(0.0);
            b.i32(0);
            b.emit(Instr::Return);
        };
        let byte = |b: &mut FuncBuilder| {
            Self::byte_at(b, 0, i);
            b.load(Mem::I32U8, STR_BYTES);
        };
        let at_end = |b: &mut FuncBuilder| {
            b.get(i);
            b.get(n);
            b.op(Op::I32GeU);
        };
        Self::str_len(&mut b, 0);
        b.set(n);
        at_end(&mut b);
        b.if_(fail);
        byte(&mut b);
        b.i32(0x2d);
        b.op(Op::I32Eq);
        b.if_(|b| {
            b.i32(1);
            b.set(neg);
            b.i32(1);
            b.set(i);
        });
        // Digits, then an optional fraction.
        for fraction in [false, true] {
            if fraction {
                at_end(&mut b);
                b.if_else(
                    BlockType::Empty,
                    |_| {},
                    |b| {
                        byte(b);
                        b.i32(0x2e);
                        b.op(Op::I32Eq);
                        b.if_(|b| {
                            b.get(i);
                            b.i32(1);
                            b.op(Op::I32Add);
                            b.set(i);
                        });
                    },
                );
            }
            b.block(BlockType::Empty, |b, done| {
                b.loop_(BlockType::Empty, |b, again| {
                    at_end(b);
                    b.br_if(done);
                    byte(b);
                    b.i32(0x30);
                    b.op(Op::I32Sub);
                    b.tee(d);
                    b.i32(9);
                    b.op(Op::I32GtU);
                    b.br_if(done);
                    // The first 19 significant digits as an integer.
                    b.get(sig);
                    b.get(d);
                    b.op(Op::I32Or);
                    b.if_(|b| {
                        b.get(sig);
                        b.i32(19);
                        b.op(Op::I32LtU);
                        b.if_(|b| {
                            b.get(acc);
                            b.i64(10);
                            b.op(Op::I64Mul);
                            b.get(d);
                            b.op(Op::I64ExtendI32U);
                            b.op(Op::I64Add);
                            b.set(acc);
                        });
                        b.get(sig);
                        b.i32(1);
                        b.op(Op::I32Add);
                        b.set(sig);
                    });
                    if fraction {
                        b.get(fracd);
                        b.i32(1);
                        b.op(Op::I32Add);
                        b.set(fracd);
                    }
                    b.get(digits);
                    b.i32(1);
                    b.op(Op::I32Add);
                    b.set(digits);
                    b.get(i);
                    b.i32(1);
                    b.op(Op::I32Add);
                    b.set(i);
                    b.br(again);
                });
            });
        }
        b.get(digits);
        b.op(Op::I32Eqz);
        b.if_(fail);
        // Exponent.
        at_end(&mut b);
        b.if_else(
            BlockType::Empty,
            |_| {},
            |b| {
                byte(b);
                b.i32(0x20);
                b.op(Op::I32Or);
                b.i32(0x65);
                b.op(Op::I32Ne);
                b.if_(fail);
                b.get(i);
                b.i32(1);
                b.op(Op::I32Add);
                b.set(i);
                at_end(b);
                b.if_(fail);
                byte(b);
                b.i32(0x2d);
                b.op(Op::I32Eq);
                b.if_(|b| {
                    b.i32(1);
                    b.set(eneg);
                    b.get(i);
                    b.i32(1);
                    b.op(Op::I32Add);
                    b.set(i);
                });
                at_end(b);
                b.if_(fail);
                b.block(BlockType::Empty, |b, done| {
                    b.loop_(BlockType::Empty, |b, again| {
                        at_end(b);
                        b.br_if(done);
                        byte(b);
                        b.i32(0x30);
                        b.op(Op::I32Sub);
                        b.tee(d);
                        b.i32(9);
                        b.op(Op::I32GtU);
                        b.if_(fail);
                        b.get(exp);
                        b.i32(10);
                        b.op(Op::I32Mul);
                        b.get(d);
                        b.op(Op::I32Add);
                        b.set(exp);
                        b.get(exp);
                        b.i32(100_000);
                        b.op(Op::I32GtU);
                        b.if_(|b| {
                            b.i32(100_000);
                            b.set(exp);
                        });
                        b.get(i);
                        b.i32(1);
                        b.op(Op::I32Add);
                        b.set(i);
                        b.br(again);
                    });
                });
            },
        );
        // Anything left over is not part of a number.
        at_end(&mut b);
        b.op(Op::I32Eqz);
        b.if_(fail);
        // value = digits * 10^ee, with `kept` of the `sig` significant digits
        // in the integer; the others are dropped from the exponent.
        b.get(sig);
        b.i32(BIG_DIGITS);
        b.get(sig);
        b.i32(BIG_DIGITS);
        b.op(Op::I32LtU);
        b.emit(Instr::Select);
        b.set(kept);
        b.i32(0);
        b.get(exp);
        b.op(Op::I32Sub);
        b.get(exp);
        b.get(eneg);
        b.emit(Instr::Select);
        b.get(fracd);
        b.op(Op::I32Sub);
        b.get(sig);
        b.get(kept);
        b.op(Op::I32Sub);
        b.op(Op::I32Add);
        b.set(ee);
        b.get(ee);
        b.get(kept);
        b.op(Op::I32Add);
        b.set(top);
        b.get(sig);
        b.op(Op::I32Eqz);
        b.if_else(
            BlockType::Empty,
            |_| {},
            |b| {
                // Too large for a double: not a number. Too small: zero.
                b.get(top);
                b.i32(310);
                b.op(Op::I32GtS);
                b.if_(fail);
                b.get(top);
                b.i32(-330);
                b.op(Op::I32GeS);
                b.if_else(
                    BlockType::Empty,
                    |b| {
                        b.get(sig);
                        b.i32(15);
                        b.op(Op::I32LeU);
                        b.get(ee);
                        b.i32(22);
                        b.op(Op::I32Add);
                        b.i32(44);
                        b.op(Op::I32LeU);
                        b.op(Op::I32And);
                        b.if_else(
                            BlockType::Empty,
                            |b| {
                                // Both are exact doubles: one rounding.
                                b.get(acc);
                                b.op(Op::F64ConvertI64S);
                                b.set(v);
                                b.f64(1.0);
                                b.set(scale);
                                b.i32(0);
                                b.get(ee);
                                b.op(Op::I32Sub);
                                b.get(ee);
                                b.get(ee);
                                b.i32(0);
                                b.op(Op::I32LtS);
                                b.emit(Instr::Select);
                                b.set(exp);
                                b.while_(
                                    |b| b.get(exp),
                                    |b, _, _| {
                                        b.get(scale);
                                        b.f64(10.0);
                                        b.op(Op::F64Mul);
                                        b.set(scale);
                                        b.get(exp);
                                        b.i32(1);
                                        b.op(Op::I32Sub);
                                        b.set(exp);
                                    },
                                );
                                b.get(v);
                                b.get(scale);
                                b.op(Op::F64Div);
                                b.get(v);
                                b.get(scale);
                                b.op(Op::F64Mul);
                                b.get(ee);
                                b.i32(0);
                                b.op(Op::I32LtS);
                                b.emit(Instr::Select);
                                b.set(v);
                            },
                            |b| {
                                b.get(0);
                                b.get(ee);
                                b.call(self.float_exact);
                                b.set(d);
                                b.set(v);
                                b.get(d);
                                b.op(Op::I32Eqz);
                                b.if_(fail);
                            },
                        );
                    },
                    |_| {},
                );
            },
        );
        b.get(neg);
        b.if_(|b| {
            b.get(v);
            b.op(Op::F64Neg);
            b.set(v);
        });
        b.get(v);
        b.i32(1);
        b.finish("rt_parse_float", None)
    }

    fn arr_alloc_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32, I32], &[I32]);
        let a = b.local(I32);
        b.get(0);
        b.i32(3);
        b.get(1);
        b.i32(-2);
        b.op(Op::I32Ne);
        b.op(Op::I32Mul);
        b.op(Op::I32Shl);
        b.i32(8);
        b.op(Op::I32Add);
        b.get(1);
        b.call(self.alloc);
        b.tee(a);
        b.get(0);
        b.store(Mem::I32, ARR_CAP);
        b.get(a);
        b.finish("rt_arr_alloc", None)
    }

    /// `arr_reserve(array, need, pointers) -> array`: an array with one
    /// owner and room for `need` elements: the same block if it already
    /// is one, else a copy (which owns its own references to the elements
    /// when `pointers`) or a bigger block.
    fn arr_reserve_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32, I32, I32], &[I32]);
        let (a, need, ptrs) = (0, 1, 2);
        let rc = b.local(I32);
        let len = b.local(I32);
        let cap = b.local(I32);
        let c = b.local(I32);
        let i = b.local(I32);
        let shift = b.local(I32);
        b.get(a);
        b.load(Mem::I32, RC);
        b.set(rc);
        b.get(a);
        b.load(Mem::I32, ARR_LEN);
        b.set(len);
        b.get(a);
        b.load(Mem::I32, ARR_CAP);
        b.set(cap);
        b.get(rc);
        b.i32(1);
        b.op(Op::I32LeU);
        b.get(cap);
        b.get(need);
        b.op(Op::I32GeU);
        b.op(Op::I32And);
        b.if_(|b| {
            b.get(a);
            b.emit(Instr::Return);
        });
        // New capacity: what is needed, at least twice the old one and 4.
        b.get(cap);
        b.get(need);
        b.op(Op::I32GeU);
        b.if_else(
            BlockType::Empty,
            |_| {},
            |b| {
                b.get(cap);
                b.i32(2);
                b.op(Op::I32Mul);
                b.set(cap);
                b.get(cap);
                b.get(need);
                b.op(Op::I32LtU);
                b.if_(|b| {
                    b.get(need);
                    b.set(cap);
                });
                b.get(cap);
                b.i32(4);
                b.op(Op::I32LtU);
                b.if_(|b| {
                    b.i32(4);
                    b.set(cap);
                });
            },
        );
        // Bytes per element, as a shift: 0 for the one-byte kind (drop -2).
        b.i32(3);
        b.get(a);
        b.load(Mem::I32, DROP);
        b.i32(-2);
        b.op(Op::I32Ne);
        b.op(Op::I32Mul);
        b.set(shift);
        b.get(cap);
        b.get(a);
        b.load(Mem::I32, DROP);
        b.call(self.arr_alloc);
        b.tee(c);
        b.get(len);
        b.store(Mem::I32, ARR_LEN);
        b.get(c);
        b.i32(ARR_ELEMS as i32);
        b.op(Op::I32Add);
        b.get(a);
        b.i32(ARR_ELEMS as i32);
        b.op(Op::I32Add);
        b.get(len);
        b.get(shift);
        b.op(Op::I32Shl);
        b.emit(Instr::MemoryCopy);
        b.get(rc);
        b.i32(1);
        b.op(Op::I32GtU);
        b.if_else(
            BlockType::Empty,
            |b| {
                // Shared: the copy needs its own references.
                b.get(ptrs);
                b.if_(|b| {
                    b.while_(
                        |b| {
                            b.get(i);
                            b.get(len);
                            b.op(Op::I32LtU);
                        },
                        |b, _, _| {
                            b.get(c);
                            b.get(i);
                            b.i32(8);
                            b.op(Op::I32Mul);
                            b.op(Op::I32Add);
                            b.load(Mem::I32, ARR_ELEMS);
                            b.call(self.retain);
                            b.get(i);
                            b.i32(1);
                            b.op(Op::I32Add);
                            b.set(i);
                        },
                    );
                });
                b.get(a);
                b.get(rc);
                b.i32(1);
                b.op(Op::I32Sub);
                b.store(Mem::I32, RC);
            },
            |b| {
                // Ours alone: the elements moved, free the old block.
                b.get(a);
                b.call(self.free);
            },
        );
        b.get(c);
        b.finish("rt_arr_reserve", None)
    }

    /// `bytes_pack(array) -> String`: copies the low byte of every element
    /// into a contiguous block. The array is borrowed; the result is owned.
    fn bytes_pack_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32], &[I32]);
        let a = 0;
        let n = b.local(I32);
        let out = b.local(I32);
        let i = b.local(I32);
        b.get(a);
        b.load(Mem::I32, ARR_LEN);
        b.tee(n);
        b.call(self.str_new);
        b.set(out);
        Self::range(&mut b, i, n, |b, _| {
            b.get(out);
            b.get(i);
            b.op(Op::I32Add);
            b.get(a);
            b.get(i);
            b.i32(8);
            b.op(Op::I32Mul);
            b.op(Op::I32Add);
            b.load(Mem::I64, ARR_ELEMS);
            b.op(Op::I32WrapI64);
            b.store(Mem::I32Store8, STR_BYTES);
        });
        b.get(out);
        b.finish("rt_bytes_pack", None)
    }

    /// `bytes_unpack(buf, n) -> [UInt8]`: copies the first `n` raw bytes
    /// of a borrowed string block into a new array.
    fn bytes_unpack_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32, I32], &[I32]);
        let buf = 0;
        let n = 1;
        let a = b.local(I32);
        let i = b.local(I32);
        b.get(n);
        b.i32(-1);
        b.call(self.arr_alloc);
        b.tee(a);
        b.get(n);
        b.store(Mem::I32, ARR_LEN);
        Self::range(&mut b, i, n, |b, _| {
            b.get(a);
            b.get(i);
            b.i32(8);
            b.op(Op::I32Mul);
            b.op(Op::I32Add);
            b.get(buf);
            b.get(i);
            b.op(Op::I32Add);
            b.load(Mem::I32U8, STR_BYTES);
            b.op(Op::I64ExtendI32U);
            b.store(Mem::I64, ARR_ELEMS);
        });
        b.get(a);
        b.finish("rt_bytes_unpack", None)
    }

    /// `utf8_valid(buf) -> i32`: 1 for valid UTF-8, 0 otherwise. It rejects
    /// overlong forms, surrogates and code points above U+10FFFF.
    fn utf8_valid_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32], &[I32]);
        let (i, len, b0, need, lo, hi, tmp) = (
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
        );
        b.get(0);
        b.load(Mem::I32, STR_LEN);
        b.set(len);
        b.i32(0);
        b.set(i);
        b.block(BlockType::Empty, |b, done| {
            b.loop_(BlockType::Empty, |b, again| {
                b.get(i);
                b.get(len);
                b.op(Op::I32GeU);
                b.br_if(done);
                b.get(0);
                b.get(i);
                b.op(Op::I32Add);
                b.load(Mem::I32U8, STR_BYTES);
                b.set(b0);
                // ASCII.
                b.get(b0);
                b.i32(0x80);
                b.op(Op::I32LtU);
                b.if_(|b| {
                    b.get(i);
                    b.i32(1);
                    b.op(Op::I32Add);
                    b.set(i);
                    b.br(again);
                });
                // Continuation bytes and overlong two-byte forms.
                b.get(b0);
                b.i32(0xC2);
                b.op(Op::I32LtU);
                b.if_(|b| {
                    b.i32(0);
                    b.emit(Instr::Return);
                });
                // Two-byte form.
                b.get(b0);
                b.i32(0xE0);
                b.op(Op::I32LtU);
                b.if_else(
                    BlockType::Empty,
                    |b| {
                        b.i32(1);
                        b.set(need);
                        b.i32(0x80);
                        b.set(lo);
                        b.i32(0xBF);
                        b.set(hi);
                    },
                    |b| {
                        // Three-byte form, with the E0/ED edges.
                        b.get(b0);
                        b.i32(0xF0);
                        b.op(Op::I32LtU);
                        b.if_else(
                            BlockType::Empty,
                            |b| {
                                b.i32(2);
                                b.set(need);
                                b.i32(0x80);
                                b.set(lo);
                                b.i32(0xBF);
                                b.set(hi);
                                b.get(b0);
                                b.i32(0xE0);
                                b.op(Op::I32Eq);
                                b.if_(|b| {
                                    b.i32(0xA0);
                                    b.set(lo);
                                });
                                b.get(b0);
                                b.i32(0xED);
                                b.op(Op::I32Eq);
                                b.if_(|b| {
                                    b.i32(0x9F);
                                    b.set(hi);
                                });
                            },
                            |b| {
                                // Four-byte form, with the F0/F4 edges.
                                b.get(b0);
                                b.i32(0xF5);
                                b.op(Op::I32LtU);
                                b.if_else(
                                    BlockType::Empty,
                                    |b| {
                                        b.i32(3);
                                        b.set(need);
                                        b.i32(0x80);
                                        b.set(lo);
                                        b.i32(0xBF);
                                        b.set(hi);
                                        b.get(b0);
                                        b.i32(0xF0);
                                        b.op(Op::I32Eq);
                                        b.if_(|b| {
                                            b.i32(0x90);
                                            b.set(lo);
                                        });
                                        b.get(b0);
                                        b.i32(0xF4);
                                        b.op(Op::I32Eq);
                                        b.if_(|b| {
                                            b.i32(0x8F);
                                            b.set(hi);
                                        });
                                    },
                                    |b| {
                                        b.i32(0);
                                        b.emit(Instr::Return);
                                    },
                                );
                            },
                        );
                    },
                );
                // Enough bytes left for the whole sequence?
                b.get(i);
                b.get(need);
                b.op(Op::I32Add);
                b.get(len);
                b.op(Op::I32GeU);
                b.if_(|b| {
                    b.i32(0);
                    b.emit(Instr::Return);
                });
                // First continuation byte has a tighter range.
                b.get(0);
                b.get(i);
                b.op(Op::I32Add);
                b.i32(1);
                b.op(Op::I32Add);
                b.load(Mem::I32U8, STR_BYTES);
                b.set(tmp);
                b.get(tmp);
                b.get(lo);
                b.op(Op::I32LtU);
                b.get(tmp);
                b.get(hi);
                b.op(Op::I32GtU);
                b.op(Op::I32Or);
                b.if_(|b| {
                    b.i32(0);
                    b.emit(Instr::Return);
                });
                // The remaining continuation bytes.
                b.get(need);
                b.i32(2);
                b.op(Op::I32GeU);
                b.if_(|b| {
                    b.get(0);
                    b.get(i);
                    b.op(Op::I32Add);
                    b.i32(2);
                    b.op(Op::I32Add);
                    b.load(Mem::I32U8, STR_BYTES);
                    b.set(tmp);
                    b.get(tmp);
                    b.i32(0x80);
                    b.op(Op::I32LtU);
                    b.get(tmp);
                    b.i32(0xBF);
                    b.op(Op::I32GtU);
                    b.op(Op::I32Or);
                    b.if_(|b| {
                        b.i32(0);
                        b.emit(Instr::Return);
                    });
                });
                b.get(need);
                b.i32(3);
                b.op(Op::I32Eq);
                b.if_(|b| {
                    b.get(0);
                    b.get(i);
                    b.op(Op::I32Add);
                    b.i32(3);
                    b.op(Op::I32Add);
                    b.load(Mem::I32U8, STR_BYTES);
                    b.set(tmp);
                    b.get(tmp);
                    b.i32(0x80);
                    b.op(Op::I32LtU);
                    b.get(tmp);
                    b.i32(0xBF);
                    b.op(Op::I32GtU);
                    b.op(Op::I32Or);
                    b.if_(|b| {
                        b.i32(0);
                        b.emit(Instr::Return);
                    });
                });
                b.get(i);
                b.get(need);
                b.op(Op::I32Add);
                b.i32(1);
                b.op(Op::I32Add);
                b.set(i);
                b.br(again);
            });
        });
        b.i32(1);
        b.finish("rt_utf8_valid", None)
    }

    fn arr_ptr_drop_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32], &[]);
        let i = b.local(I32);
        b.while_(
            |b| {
                b.get(i);
                b.get(0);
                b.load(Mem::I32, ARR_LEN);
                b.op(Op::I32LtU);
            },
            |b, _, _| {
                b.get(0);
                b.get(i);
                b.i32(8);
                b.op(Op::I32Mul);
                b.op(Op::I32Add);
                b.load(Mem::I32, ARR_ELEMS);
                b.call(self.release);
                b.get(i);
                b.i32(1);
                b.op(Op::I32Add);
                b.set(i);
            },
        );
        b.finish("rt_arr_ptr_drop", None)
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
        // A block of no payload still has room for the free list's link,
        // which `rt_free` writes just after the header.
        b.get(size);
        b.op(Op::I32Eqz);
        b.if_(|b| {
            b.i32(8);
            b.set(size);
        });
        // The list of this size.
        b.i32(self.freelists as i32);
        b.get(size);
        b.i32(1);
        b.op(Op::I32ShrU);
        b.op(Op::I32Add);
        b.set(cls);
        // A large block is as big as the next power of two (`need` is the
        // rounded size and `i` the class while it is found), so that it
        // fits any request of the same class when it is freed (D139).
        b.get(size);
        b.i32(SMALL);
        b.op(Op::I32GtU);
        b.if_(|b| {
            b.i32(1024);
            b.set(need);
            b.i32(10);
            b.set(i);
            b.while_(
                |b| {
                    b.get(need);
                    b.get(size);
                    b.op(Op::I32LtU);
                    b.get(i);
                    b.i32(31);
                    b.op(Op::I32LtU);
                    b.op(Op::I32And);
                },
                |b, _, _| {
                    b.get(need);
                    b.i32(1);
                    b.op(Op::I32Shl);
                    b.set(need);
                    b.get(i);
                    b.i32(1);
                    b.op(Op::I32Add);
                    b.set(i);
                },
            );
            // More than 2 GiB cannot be served.
            b.get(need);
            b.get(size);
            b.op(Op::I32LtU);
            b.if_(|b| b.trap());
            b.get(need);
            b.set(size);
            b.i32(self.freelists as i32 + BIG_LISTS);
            b.get(i);
            b.i32(2);
            b.op(Op::I32Shl);
            b.op(Op::I32Add);
            b.set(cls);
        });
        b.block(BlockType::Empty, |b, got| {
            // From the free list of this size, if there is one.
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
            // Otherwise from the top of the heap, growing memory if needed.
            // An address that wraps around is out of memory, not a write
            // past its end.
            b.global_get(self.heap_top);
            b.i32(HEADER as i32);
            b.op(Op::I32Add);
            b.get(size);
            b.op(Op::I32Add);
            b.global_get(self.heap_top);
            b.op(Op::I32LtU);
            b.if_(|b| b.trap());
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
        let r = b.local(I32);
        let c = b.local(I32);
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
        b.set(size);
        b.i32(self.freelists as i32);
        b.get(size);
        b.i32(1);
        b.op(Op::I32ShrU);
        b.op(Op::I32Add);
        b.set(cls);
        // A large block has a power of two as its size: find its class.
        b.get(size);
        b.i32(SMALL);
        b.op(Op::I32GtU);
        b.if_(|b| {
            b.i32(1024);
            b.set(r);
            b.i32(10);
            b.set(c);
            b.while_(
                |b| {
                    b.get(r);
                    b.get(size);
                    b.op(Op::I32LtU);
                    b.get(c);
                    b.i32(31);
                    b.op(Op::I32LtU);
                    b.op(Op::I32And);
                },
                |b, _, _| {
                    b.get(r);
                    b.i32(1);
                    b.op(Op::I32Shl);
                    b.set(r);
                    b.get(c);
                    b.i32(1);
                    b.op(Op::I32Add);
                    b.set(c);
                },
            );
            b.i32(self.freelists as i32 + BIG_LISTS);
            b.get(c);
            b.i32(2);
            b.op(Op::I32Shl);
            b.op(Op::I32Add);
            b.set(cls);
        });
        b.get(p);
        b.get(cls);
        b.load(Mem::I32, 0);
        b.store(Mem::I32, HEADER);
        b.get(cls);
        b.get(p);
        b.store(Mem::I32, 0);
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
                        b.i32(0);
                        b.op(Op::I32GeS);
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

    /// `a + c` that consumes both strings. When `a` has no other owner and
    /// room in its block (a large block is a power of two, so growing by
    /// appending is amortised constant time), `c` is copied behind it and
    /// `a` itself is the result.
    fn str_append_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32, I32], &[I32]);
        let (a, c) = (0, 1);
        let n = b.local(I32);
        let r = b.local(I32);
        b.get(a);
        b.load(Mem::I32, STR_LEN);
        b.get(c);
        b.load(Mem::I32, STR_LEN);
        b.op(Op::I32Add);
        b.set(n);
        b.get(a);
        b.load(Mem::I32, RC);
        b.i32(1);
        b.op(Op::I32Eq);
        b.get(n);
        b.i32(8);
        b.op(Op::I32Add);
        b.get(a);
        b.load(Mem::I32, SIZE);
        b.op(Op::I32LeU);
        b.op(Op::I32And);
        b.if_else(
            BlockType::Empty,
            |b| {
                b.get(a);
                b.i32(STR_BYTES as i32);
                b.op(Op::I32Add);
                b.get(a);
                b.load(Mem::I32, STR_LEN);
                b.op(Op::I32Add);
                b.get(c);
                b.i32(STR_BYTES as i32);
                b.op(Op::I32Add);
                b.get(c);
                b.load(Mem::I32, STR_LEN);
                b.emit(Instr::MemoryCopy);
                b.get(a);
                b.get(n);
                b.store(Mem::I32, STR_LEN);
                b.get(a);
                b.set(r);
            },
            |b| {
                b.get(a);
                b.get(c);
                b.call(self.str_concat);
                b.set(r);
                b.get(a);
                b.call(self.release);
            },
        );
        b.get(c);
        b.call(self.release);
        b.get(r);
        b.finish("rt_str_append", None)
    }

    // ----- dictionary index (D145) -----
    //
    // A dictionary is an array of (key, value) pairs in insertion order. For
    // an `Int` or `String` key it also gets a hash index, built on the first
    // lookup and kept in the array block's `WEAK` word (arrays are never weak
    // targets, so the word is free; `free` releases it with the array). The
    // index block holds `count` (the pairs it covers), `mask` and `mask + 1`
    // slots of `position + 1`, 0 for empty, with linear probing.

    /// Hash of an i64 key.
    fn hash_int_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I64], &[I32]);
        b.get(0);
        b.i64(0x9E37_79B9_7F4A_7C15_u64 as i64);
        b.op(Op::I64Mul);
        b.i64(32);
        b.op(Op::I64ShrU);
        b.op(Op::I32WrapI64);
        b.finish("rt_hash_int", None)
    }

    /// FNV-1a over the bytes of a string.
    fn hash_str_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32], &[I32]);
        let h = b.local(I32);
        let i = b.local(I32);
        let n = b.local(I32);
        b.get(0);
        b.load(Mem::I32, STR_LEN);
        b.set(n);
        b.i32(0x811C_9DC5_u32 as i32);
        b.set(h);
        b.while_(
            |b| {
                b.get(i);
                b.get(n);
                b.op(Op::I32LtU);
            },
            |b, _, _| {
                b.get(h);
                b.get(0);
                b.get(i);
                b.op(Op::I32Add);
                b.load(Mem::I32U8, STR_BYTES);
                b.op(Op::I32Xor);
                b.i32(0x0100_0193);
                b.op(Op::I32Mul);
                b.set(h);
                b.get(i);
                b.i32(1);
                b.op(Op::I32Add);
                b.set(i);
            },
        );
        b.get(h);
        b.get(h);
        b.i32(15);
        b.op(Op::I32ShrU);
        b.op(Op::I32Xor);
        b.finish("rt_hash_str", None)
    }

    /// The hash of the key of pair `pair` (a local); `kind` is a local: 0 for
    /// an integer key, 1 for a string, and `2 + t` for another key, whose
    /// hash function is table entry `t` (D160).
    fn pair_hash(&self, b: &mut FuncBuilder, pair: u32, kind: u32) {
        b.get(kind);
        b.i32(1);
        b.op(Op::I32Eq);
        b.if_else(
            BlockType::Value(I32),
            |b| {
                b.get(pair);
                b.load(Mem::I32, HEADER);
                b.call(self.hash_str);
            },
            |b| {
                b.get(kind);
                b.if_else(
                    BlockType::Value(I32),
                    |b| {
                        b.get(pair);
                        b.load(Mem::I32, HEADER);
                        b.get(kind);
                        b.i32(2);
                        b.op(Op::I32Sub);
                        b.emit(Instr::CallIndirect {
                            params: vec![I32],
                            results: vec![I32],
                        });
                    },
                    |b| {
                        b.get(pair);
                        b.load(Mem::I64, HEADER);
                        b.call(self.hash_int);
                    },
                );
            },
        );
    }

    /// Stores `position + 1` (local `value`) in the first free slot, probing
    /// from `hash` (a local), into index block `idx` (a local).
    fn index_insert(&self, b: &mut FuncBuilder, idx: u32, hash: u32, value: u32, slot: u32) {
        b.get(hash);
        b.get(idx);
        b.load(Mem::I32, HEADER + 4);
        b.op(Op::I32And);
        b.set(slot);
        b.while_(
            |b| {
                b.get(idx);
                b.get(slot);
                b.i32(4);
                b.op(Op::I32Mul);
                b.op(Op::I32Add);
                b.load(Mem::I32, HEADER + 8);
            },
            |b, _, _| {
                b.get(slot);
                b.i32(1);
                b.op(Op::I32Add);
                b.get(idx);
                b.load(Mem::I32, HEADER + 4);
                b.op(Op::I32And);
                b.set(slot);
            },
        );
        b.get(idx);
        b.get(slot);
        b.i32(4);
        b.op(Op::I32Mul);
        b.op(Op::I32Add);
        b.get(value);
        b.store(Mem::I32, HEADER + 8);
    }

    /// `dict_index(dict, kind) -> index block`: the dictionary's index,
    /// built if it has none or if it does not cover exactly its pairs.
    fn dict_index_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32, I32], &[I32]);
        let (d, kind) = (0, 1);
        let idx = b.local(I32);
        let len = b.local(I32);
        let slots = b.local(I32);
        let i = b.local(I32);
        let pair = b.local(I32);
        let hash = b.local(I32);
        let slot = b.local(I32);
        let value = b.local(I32);
        b.get(d);
        b.load(Mem::I32, ARR_LEN);
        b.set(len);
        b.get(d);
        b.load(Mem::I32, WEAK);
        b.tee(idx);
        b.if_(|b| {
            b.get(idx);
            b.load(Mem::I32, HEADER);
            b.get(len);
            b.op(Op::I32Eq);
            b.if_(|b| {
                b.get(idx);
                b.emit(crate::ir::Instr::Return);
            });
            b.get(idx);
            b.call(self.release);
            b.get(d);
            b.i32(0);
            b.store(Mem::I32, WEAK);
        });
        // At least four slots per pair, a power of two.
        b.i32(8);
        b.set(slots);
        b.while_(
            |b| {
                b.get(slots);
                b.get(len);
                b.i32(4);
                b.op(Op::I32Mul);
                b.op(Op::I32LtU);
            },
            |b, _, _| {
                b.get(slots);
                b.i32(1);
                b.op(Op::I32Shl);
                b.set(slots);
            },
        );
        b.get(slots);
        b.i32(4);
        b.op(Op::I32Mul);
        b.i32(8);
        b.op(Op::I32Add);
        b.i32(-1);
        b.call(self.alloc);
        b.set(idx);
        b.get(idx);
        b.get(len);
        b.store(Mem::I32, HEADER);
        b.get(idx);
        b.get(slots);
        b.i32(1);
        b.op(Op::I32Sub);
        b.store(Mem::I32, HEADER + 4);
        b.while_(
            |b| {
                b.get(i);
                b.get(len);
                b.op(Op::I32LtU);
            },
            |b, _, _| {
                b.get(d);
                b.get(i);
                b.i32(8);
                b.op(Op::I32Mul);
                b.op(Op::I32Add);
                b.load(Mem::I32, ARR_ELEMS);
                b.set(pair);
                self.pair_hash(b, pair, kind);
                b.set(hash);
                b.get(i);
                b.i32(1);
                b.op(Op::I32Add);
                b.set(value);
                self.index_insert(b, idx, hash, value, slot);
                b.get(i);
                b.i32(1);
                b.op(Op::I32Add);
                b.set(i);
            },
        );
        b.get(d);
        b.get(idx);
        b.store(Mem::I32, WEAK);
        b.get(idx);
        b.finish("rt_dict_index", None)
    }

    /// `dict_find_int(dict, key) -> position or -1` and `dict_find_str`.
    fn dict_find_fn(&self, string: bool) -> Func {
        let mut b = FuncBuilder::new(&[I32, if string { I32 } else { I64 }], &[I32]);
        let (d, k) = (0, 1);
        let idx = b.local(I32);
        let slot = b.local(I32);
        let e = b.local(I32);
        let r = b.local(I32);
        b.i32(-1);
        b.set(r);
        b.get(d);
        b.i32(i32::from(string));
        b.call(self.dict_index);
        b.set(idx);
        b.get(k);
        if string {
            b.call(self.hash_str);
        } else {
            b.call(self.hash_int);
        }
        b.get(idx);
        b.load(Mem::I32, HEADER + 4);
        b.op(Op::I32And);
        b.set(slot);
        b.block(BlockType::Empty, |b, done| {
            b.loop_(BlockType::Empty, |b, again| {
                b.get(idx);
                b.get(slot);
                b.i32(4);
                b.op(Op::I32Mul);
                b.op(Op::I32Add);
                b.load(Mem::I32, HEADER + 8);
                b.tee(e);
                b.op(Op::I32Eqz);
                b.br_if(done);
                // The pair at position `e - 1`.
                b.get(d);
                b.get(e);
                b.i32(1);
                b.op(Op::I32Sub);
                b.i32(8);
                b.op(Op::I32Mul);
                b.op(Op::I32Add);
                b.load(Mem::I32, ARR_ELEMS);
                if string {
                    b.load(Mem::I32, HEADER);
                    b.get(k);
                    b.call(self.str_eq);
                } else {
                    b.load(Mem::I64, HEADER);
                    b.get(k);
                    b.op(Op::I64Eq);
                }
                b.if_(|b| {
                    b.get(e);
                    b.i32(1);
                    b.op(Op::I32Sub);
                    b.set(r);
                    b.br(done);
                });
                b.get(slot);
                b.i32(1);
                b.op(Op::I32Add);
                b.get(idx);
                b.load(Mem::I32, HEADER + 4);
                b.op(Op::I32And);
                b.set(slot);
                b.br(again);
            });
        });
        b.get(r);
        b.finish(
            if string {
                "rt_dict_find_str"
            } else {
                "rt_dict_find_int"
            },
            None,
        )
    }

    /// `dict_added(dict, kind)`: the last pair was just appended. An index
    /// that covered the others takes it too (or goes, when it gets full).
    fn dict_added_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32, I32], &[]);
        let (d, kind) = (0, 1);
        let idx = b.local(I32);
        let len = b.local(I32);
        let pair = b.local(I32);
        let hash = b.local(I32);
        let slot = b.local(I32);
        let value = b.local(I32);
        b.get(d);
        b.load(Mem::I32, WEAK);
        b.tee(idx);
        b.if_(|b| {
            b.get(d);
            b.load(Mem::I32, ARR_LEN);
            b.set(len);
            // Covers the other pairs, and stays at most half full?
            b.get(idx);
            b.load(Mem::I32, HEADER);
            b.i32(1);
            b.op(Op::I32Add);
            b.get(len);
            b.op(Op::I32Eq);
            b.get(len);
            b.i32(2);
            b.op(Op::I32Mul);
            b.get(idx);
            b.load(Mem::I32, HEADER + 4);
            b.i32(1);
            b.op(Op::I32Add);
            b.op(Op::I32LeU);
            b.op(Op::I32And);
            b.if_else(
                BlockType::Empty,
                |b| {
                    b.get(d);
                    b.get(len);
                    b.i32(1);
                    b.op(Op::I32Sub);
                    b.i32(8);
                    b.op(Op::I32Mul);
                    b.op(Op::I32Add);
                    b.load(Mem::I32, ARR_ELEMS);
                    b.set(pair);
                    self.pair_hash(b, pair, kind);
                    b.set(hash);
                    b.get(len);
                    b.set(value);
                    self.index_insert(b, idx, hash, value, slot);
                    b.get(idx);
                    b.get(len);
                    b.store(Mem::I32, HEADER);
                },
                |b| {
                    b.get(d);
                    b.call(self.dict_forget);
                },
            );
        });
        b.finish("rt_dict_added", None)
    }

    /// `dict_forget(dict)`: drops the index (the pairs moved or went).
    fn dict_forget_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32], &[]);
        b.get(0);
        b.load(Mem::I32, WEAK);
        b.if_(|b| {
            b.get(0);
            b.load(Mem::I32, WEAK);
            b.call(self.release);
            b.get(0);
            b.i32(0);
            b.store(Mem::I32, WEAK);
        });
        b.finish("rt_dict_forget", None)
    }

    /// `dict_find_gen(dict, key, hash, eq) -> position or -1` for a key that
    /// is neither an integer nor a string (D160): `hash` and `eq` are table
    /// entries, `hash(key) -> i32` and `eq(a, b) -> bool`. Keys of such
    /// types are one 32-bit value (a pointer, a `Bool` or a `Char`).
    fn dict_find_gen_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32, I32, I32, I32], &[I32]);
        let (d, k, hf, ef) = (0, 1, 2, 3);
        let idx = b.local(I32);
        let slot = b.local(I32);
        let e = b.local(I32);
        let r = b.local(I32);
        b.i32(-1);
        b.set(r);
        b.get(d);
        b.get(hf);
        b.i32(2);
        b.op(Op::I32Add);
        b.call(self.dict_index);
        b.set(idx);
        b.get(k);
        b.get(hf);
        b.emit(Instr::CallIndirect {
            params: vec![I32],
            results: vec![I32],
        });
        b.get(idx);
        b.load(Mem::I32, HEADER + 4);
        b.op(Op::I32And);
        b.set(slot);
        b.block(BlockType::Empty, |b, done| {
            b.loop_(BlockType::Empty, |b, again| {
                b.get(idx);
                b.get(slot);
                b.i32(4);
                b.op(Op::I32Mul);
                b.op(Op::I32Add);
                b.load(Mem::I32, HEADER + 8);
                b.tee(e);
                b.op(Op::I32Eqz);
                b.br_if(done);
                // The pair at position `e - 1`.
                b.get(d);
                b.get(e);
                b.i32(1);
                b.op(Op::I32Sub);
                b.i32(8);
                b.op(Op::I32Mul);
                b.op(Op::I32Add);
                b.load(Mem::I32, ARR_ELEMS);
                b.load(Mem::I32, HEADER);
                b.get(k);
                b.get(ef);
                b.emit(Instr::CallIndirect {
                    params: vec![I32, I32],
                    results: vec![I32],
                });
                b.if_(|b| {
                    b.get(e);
                    b.i32(1);
                    b.op(Op::I32Sub);
                    b.set(r);
                    b.br(done);
                });
                b.get(slot);
                b.i32(1);
                b.op(Op::I32Add);
                b.get(idx);
                b.load(Mem::I32, HEADER + 4);
                b.op(Op::I32And);
                b.set(slot);
                b.br(again);
            });
        });
        b.get(r);
        b.finish("rt_dict_find_gen", None)
    }

    /// `sort(array, stride, cmp)`: a stable merge sort of the array's
    /// elements in place (D160). `stride` is the size of one element (8, or
    /// 1 for a compact `Bool` array) and `cmp(a, b) -> -1 | 0 | 1` is a table
    /// entry that takes the *addresses* of two elements. Elements only move,
    /// so no reference count changes.
    fn sort_fn(&self) -> Func {
        let mut b = FuncBuilder::new(&[I32, I32, I32], &[]);
        let (arr, stride, cmp) = (0, 1, 2);
        let (n, tmp, src, dst, w) = (
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
        );
        let (lo, mid, hi, i, j, k, left, from) = (
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
        );
        b.get(arr);
        b.load(Mem::I32, ARR_LEN);
        b.set(n);
        b.get(n);
        b.i32(2);
        b.op(Op::I32LtU);
        b.if_(|b| {
            b.emit(Instr::Return);
        });
        b.get(n);
        b.get(stride);
        b.op(Op::I32Mul);
        b.i32(-1);
        b.call(self.alloc);
        b.set(tmp);
        b.get(arr);
        b.i32(ARR_ELEMS as i32);
        b.op(Op::I32Add);
        b.set(src);
        b.get(tmp);
        b.i32(HEADER as i32);
        b.op(Op::I32Add);
        b.set(dst);
        b.i32(1);
        b.set(w);
        b.while_(
            |b| {
                b.get(w);
                b.get(n);
                b.op(Op::I32LtU);
            },
            |b, _, _| {
                b.i32(0);
                b.set(lo);
                b.while_(
                    |b| {
                        b.get(lo);
                        b.get(n);
                        b.op(Op::I32LtU);
                    },
                    |b, _, _| {
                        // mid = min(lo + w, n), hi = min(lo + 2w, n)
                        b.get(n);
                        b.get(lo);
                        b.get(w);
                        b.op(Op::I32Add);
                        b.get(n);
                        b.get(lo);
                        b.get(w);
                        b.op(Op::I32Add);
                        b.op(Op::I32LtU);
                        b.emit(Instr::Select);
                        b.set(mid);
                        b.get(n);
                        b.get(mid);
                        b.get(w);
                        b.op(Op::I32Add);
                        b.get(n);
                        b.get(mid);
                        b.get(w);
                        b.op(Op::I32Add);
                        b.op(Op::I32LtU);
                        b.emit(Instr::Select);
                        b.set(hi);
                        b.get(lo);
                        b.set(i);
                        b.get(mid);
                        b.set(j);
                        b.get(lo);
                        b.set(k);
                        b.while_(
                            |b| {
                                b.get(k);
                                b.get(hi);
                                b.op(Op::I32LtU);
                            },
                            |b, _, _| {
                                // Take from the left run while it has
                                // elements and the right one has none or
                                // does not come first (stable).
                                b.get(i);
                                b.get(mid);
                                b.op(Op::I32LtU);
                                b.if_else(
                                    BlockType::Value(I32),
                                    |b| {
                                        b.get(j);
                                        b.get(hi);
                                        b.op(Op::I32GeU);
                                        b.if_else(
                                            BlockType::Value(I32),
                                            |b| b.i32(1),
                                            |b| {
                                                b.get(src);
                                                b.get(i);
                                                b.get(stride);
                                                b.op(Op::I32Mul);
                                                b.op(Op::I32Add);
                                                b.get(src);
                                                b.get(j);
                                                b.get(stride);
                                                b.op(Op::I32Mul);
                                                b.op(Op::I32Add);
                                                b.get(cmp);
                                                b.emit(Instr::CallIndirect {
                                                    params: vec![I32, I32],
                                                    results: vec![I32],
                                                });
                                                b.i32(0);
                                                b.op(Op::I32LeS);
                                            },
                                        );
                                    },
                                    |b| b.i32(0),
                                );
                                b.set(left);
                                b.get(src);
                                b.get(left);
                                b.if_else(BlockType::Value(I32), |b| b.get(i), |b| b.get(j));
                                b.get(stride);
                                b.op(Op::I32Mul);
                                b.op(Op::I32Add);
                                b.set(from);
                                b.get(i);
                                b.get(left);
                                b.op(Op::I32Add);
                                b.set(i);
                                b.get(j);
                                b.get(left);
                                b.op(Op::I32Eqz);
                                b.op(Op::I32Add);
                                b.set(j);
                                b.get(dst);
                                b.get(k);
                                b.get(stride);
                                b.op(Op::I32Mul);
                                b.op(Op::I32Add);
                                b.get(from);
                                b.get(stride);
                                b.emit(Instr::MemoryCopy);
                                b.get(k);
                                b.i32(1);
                                b.op(Op::I32Add);
                                b.set(k);
                            },
                        );
                        b.get(lo);
                        b.get(w);
                        b.i32(1);
                        b.op(Op::I32Shl);
                        b.op(Op::I32Add);
                        b.set(lo);
                    },
                );
                // The merged runs are in `dst`: swap the roles.
                b.get(src);
                b.set(from);
                b.get(dst);
                b.set(src);
                b.get(from);
                b.set(dst);
                b.get(w);
                b.i32(1);
                b.op(Op::I32Shl);
                b.set(w);
            },
        );
        // The result may be in the scratch block: copy it back.
        b.get(src);
        b.get(arr);
        b.i32(ARR_ELEMS as i32);
        b.op(Op::I32Add);
        b.op(Op::I32Ne);
        b.if_(|b| {
            b.get(arr);
            b.i32(ARR_ELEMS as i32);
            b.op(Op::I32Add);
            b.get(src);
            b.get(n);
            b.get(stride);
            b.op(Op::I32Mul);
            b.emit(Instr::MemoryCopy);
        });
        b.get(tmp);
        b.call(self.release);
        b.finish("rt_sort", None)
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
    /// decimal, exponent form outside 1e-5..1e16. With `short` (a `Float32`,
    /// D157) the fewest digits, at most 9, that read back as the same
    /// `Float32`. `-0.0` keeps its sign.
    fn float_to_str_fn(&self, m: &mut Module, short: bool) -> Func {
        let nan = static_str(m, "nan");
        let inf = static_str(m, "inf");
        let minus_inf = static_str(m, "-inf");
        let zero = static_str(m, "0.0");
        let minus_zero = static_str(m, "-0.0");
        let mut b = FuncBuilder::new(&[F64], &[I32]);
        let x = 0;
        let a = b.local(F64);
        let e = b.local(I32);
        let d = b.local(I64);
        let n = b.local(I32);
        let (pw, c, ec, ee, k, up, t) = (
            b.local(F64),
            b.local(F64),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
            b.local(I32),
        );
        let (d0, alt) = (b.local(I64), b.local(I64));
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
                    if s == zero {
                        // +0.0 and -0.0 differ in the sign bit.
                        b.i32(zero as i32);
                        b.i32(minus_zero as i32);
                        b.get(x);
                        b.op(Op::I64ReinterpretF64);
                        b.op(Op::I64Eqz);
                        b.emit(Instr::Select);
                    } else {
                        b.i32(s as i32);
                    }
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
            // `pw = 10^count`, by repeated multiplication (exact up to 1e22).
            let pow10 = |b: &mut FuncBuilder, count: u32| {
                b.f64(1.0);
                b.set(pw);
                b.i32(0);
                b.set(k);
                b.while_(
                    |b| {
                        b.get(k);
                        b.get(count);
                        b.op(Op::I32LtS);
                    },
                    |b, _, _| {
                        b.get(pw);
                        b.f64(10.0);
                        b.op(Op::F64Mul);
                        b.set(pw);
                        b.get(k);
                        b.i32(1);
                        b.op(Op::I32Add);
                        b.set(k);
                    },
                );
            };
            if short {
                // The fewest digits, 1 to 9, that read back as the same
                // `Float32`: tried for n = 1, 2, ...
                b.i32(1);
                b.set(n);
                b.block(BlockType::Empty, |b, found| {
                    b.loop_(BlockType::Empty, |b, again| {
                        // v = |x| * 10^(n - 1 - e), scaled straight from `x`: the
                        // product is exact for the usual sizes, so ties are too.
                        b.get(n);
                        b.i32(1);
                        b.op(Op::I32Sub);
                        b.get(e);
                        b.op(Op::I32Sub);
                        b.set(ee);
                        b.get(ee);
                        b.i32(0);
                        b.op(Op::I32GeS);
                        b.if_else(
                            BlockType::Empty,
                            |b| {
                                pow10(b, ee);
                                b.get(x);
                                b.op(Op::F64Abs);
                                b.get(pw);
                                b.op(Op::F64Mul);
                                b.set(c);
                            },
                            |b| {
                                b.i32(0);
                                b.get(ee);
                                b.op(Op::I32Sub);
                                b.set(ee);
                                pow10(b, ee);
                                b.get(x);
                                b.op(Op::F64Abs);
                                b.get(pw);
                                b.op(Op::F64Div);
                                b.set(c);
                            },
                        );
                        // Round half up: the whole part, one more if the rest is half or more.
                        b.get(c);
                        b.op(Op::I64TruncF64S);
                        b.set(d);
                        b.get(c);
                        b.get(d);
                        b.op(Op::F64ConvertI64S);
                        b.op(Op::F64Sub);
                        b.f64(0.5);
                        b.op(Op::F64Ge);
                        b.set(up);
                        // d0: the nearer of the two whole numbers around v (half up),
                        // alt: the other one; the shorter text may be the farther
                        // one when the interval below `x` is the narrower.
                        b.get(d);
                        b.get(up);
                        b.op(Op::I64ExtendI32U);
                        b.op(Op::I64Add);
                        b.set(d0);
                        b.get(d0);
                        b.i64(1);
                        b.op(Op::I64Add);
                        b.get(up);
                        b.op(Op::I64ExtendI32U);
                        b.i64(1);
                        b.op(Op::I64Shl);
                        b.op(Op::I64Sub);
                        b.set(alt);
                        b.i32(0);
                        b.set(t);
                        b.loop_(BlockType::Empty, |b, next| {
                            b.get(d0);
                            b.get(alt);
                            b.get(t);
                            b.op(Op::I32Eqz);
                            b.emit(Instr::Select);
                            b.set(d);
                            b.get(n);
                            b.i32(1);
                            b.op(Op::I32Sub);
                            b.set(ee);
                            pow10(b, ee);
                            b.get(e);
                            b.set(ec);
                            // Rounding up to the next power of ten.
                            b.get(d);
                            b.get(pw);
                            b.f64(10.0);
                            b.op(Op::F64Mul);
                            b.op(Op::I64TruncF64S);
                            b.op(Op::I64GeS);
                            b.if_(|b| {
                                b.get(d);
                                b.i64(10);
                                b.op(Op::I64DivS);
                                b.set(d);
                                b.get(e);
                                b.i32(1);
                                b.op(Op::I32Add);
                                b.set(ec);
                            });
                            // The value of those digits: d * 10^(ec - n + 1).
                            b.get(ec);
                            b.get(n);
                            b.op(Op::I32Sub);
                            b.i32(1);
                            b.op(Op::I32Add);
                            b.set(ee);
                            b.get(ee);
                            b.i32(0);
                            b.op(Op::I32GeS);
                            b.if_else(
                                BlockType::Empty,
                                |b| {
                                    pow10(b, ee);
                                    b.get(d);
                                    b.op(Op::F64ConvertI64S);
                                    b.get(pw);
                                    b.op(Op::F64Mul);
                                    b.set(c);
                                },
                                |b| {
                                    b.i32(0);
                                    b.get(ee);
                                    b.op(Op::I32Sub);
                                    b.set(ee);
                                    pow10(b, ee);
                                    b.get(d);
                                    b.op(Op::F64ConvertI64S);
                                    b.get(pw);
                                    b.op(Op::F64Div);
                                    b.set(c);
                                },
                            );
                            b.get(c);
                            b.op(Op::F32DemoteF64);
                            b.op(Op::F64PromoteF32);
                            b.get(x);
                            b.op(Op::F64Abs);
                            b.op(Op::F64Eq);
                            b.get(n);
                            b.i32(9);
                            b.op(Op::I32GeU);
                            b.op(Op::I32Or);
                            b.if_(|b| {
                                b.get(ec);
                                b.set(e);
                                b.br(found);
                            });
                            b.get(t);
                            b.i32(1);
                            b.op(Op::I32Add);
                            b.tee(t);
                            b.i32(2);
                            b.op(Op::I32LtU);
                            b.br_if(next);
                        });
                        b.get(n);
                        b.i32(1);
                        b.op(Op::I32Add);
                        b.set(n);
                        b.br(again);
                    });
                });
            } else {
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
            }
            // Drop trailing zeros: d keeps n significant digits.
            if !short {
                b.i32(15);
                b.set(n);
            }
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
        b.finish(
            if short {
                "rt_float32_to_str"
            } else {
                "rt_float_to_str"
            },
            None,
        )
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
