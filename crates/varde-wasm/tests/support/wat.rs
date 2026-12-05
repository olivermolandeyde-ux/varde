// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! A text-format (WAT) assembler for the specification tests: enough of the
//! MVP to build the modules in `WebAssembly/spec/test/core`. Anything outside
//! it returns an error, and the test runner counts that as skipped rather than
//! failing; the assembler therefore never guesses.
//!
//! No third-party code: the text is read by `wast`, encoded here by hand.

use std::collections::HashMap;

use super::wast::{S, atom, head, list, string};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ty {
    I32,
    I64,
    F32,
    F64,
}

impl Ty {
    fn parse(a: &str) -> Result<Ty, String> {
        Ok(match a {
            "i32" => Ty::I32,
            "i64" => Ty::I64,
            "f32" => Ty::F32,
            "f64" => Ty::F64,
            other => return Err(format!("value type `{other}` is outside the MVP")),
        })
    }

    fn byte(self) -> u8 {
        match self {
            Ty::I32 => 0x7F,
            Ty::I64 => 0x7E,
            Ty::F32 => 0x7D,
            Ty::F64 => 0x7C,
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
struct FuncTy {
    params: Vec<Ty>,
    results: Vec<Ty>,
}

struct Func {
    ty: FuncTy,
    /// `(type $t)` as written: type names may be defined after the function.
    ty_use: Option<String>,
    params: Vec<(Option<String>, Ty)>,
    locals: Vec<(Option<String>, Ty)>,
    body: Vec<S>,
}

#[derive(Default)]
struct Asm {
    types: Vec<FuncTy>,
    ty_names: HashMap<String, u32>,
    funcs: Vec<Func>,
    func_names: HashMap<String, u32>,
    globals: Vec<(Ty, bool, Vec<S>)>,
    global_names: HashMap<String, u32>,
    memory: Option<(u32, Option<u32>)>,
    exports: Vec<(String, u8, u32)>,
    data: Vec<(Vec<S>, Vec<u8>)>,
    start: Option<u32>,
}

/// A module's local groups and the bytes of its body, ready for the code
/// section.
type EncodedBody = (Vec<(u32, Ty)>, Vec<u8>);

/// A function or block body being encoded.
struct Body {
    out: Vec<u8>,
    locals: HashMap<String, u32>,
    labels: Vec<Option<String>>,
    funcs: HashMap<String, u32>,
    globals: HashMap<String, u32>,
}

impl Body {
    fn new(
        funcs: &HashMap<String, u32>,
        globals: &HashMap<String, u32>,
        params: &[(Option<String>, Ty)],
        locals: &[(Option<String>, Ty)],
    ) -> Self {
        let mut map = HashMap::new();
        for (i, (name, _)) in params.iter().chain(locals).enumerate() {
            if let Some(n) = name {
                map.insert(n.clone(), i as u32);
            }
        }
        Self {
            out: Vec::new(),
            locals: map,
            labels: Vec::new(),
            funcs: funcs.clone(),
            globals: globals.clone(),
        }
    }
}

/// What an instruction carries after its opcode.
enum Imm {
    None,
    Lit(String),
    Index(u32),
    Labels(Vec<u32>),
    Mem(u32, u32),
}

fn uleb(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let mut b = (v & 0x7f) as u8;
        v >>= 7;
        if v != 0 {
            b |= 0x80;
        }
        out.push(b);
        if v == 0 {
            break;
        }
    }
}

fn sleb(out: &mut Vec<u8>, mut v: i64) {
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        let sign = b & 0x40 != 0;
        if (v == 0 && !sign) || (v == -1 && sign) {
            out.push(b);
            break;
        }
        out.push(b | 0x80);
    }
}

fn section(out: &mut Vec<u8>, id: u8, body: &[u8]) {
    out.push(id);
    uleb(out, body.len() as u64);
    out.extend_from_slice(body);
}

fn opt_name(items: &[S], i: &mut usize) -> Option<String> {
    if let Some(a) = items.get(*i).and_then(atom)
        && a.starts_with('$')
    {
        *i += 1;
        return Some(a.to_string());
    }
    None
}

fn sign_split(s: &str) -> (bool, &str) {
    if let Some(r) = s.strip_prefix('-') {
        (true, r)
    } else if let Some(r) = s.strip_prefix('+') {
        (false, r)
    } else {
        (false, s)
    }
}

fn parse_int(s: &str) -> Result<u64, String> {
    let (neg, body) = sign_split(s);
    let body: String = body.chars().filter(|c| *c != '_').collect();
    let v = match body.strip_prefix("0x").or_else(|| body.strip_prefix("0X")) {
        Some(h) => u64::from_str_radix(h, 16),
        None => body.parse::<u64>(),
    }
    .map_err(|_| format!("bad integer literal `{s}`"))?;
    let v = if neg { v.wrapping_neg() } else { v };
    Ok(v)
}

pub fn parse_i32(s: &str) -> Result<i32, String> {
    Ok(parse_int(s)? as u32 as i32)
}

pub fn parse_i64(s: &str) -> Result<i64, String> {
    Ok(parse_int(s)? as i64)
}

pub fn const_f32(s: &str) -> Result<u32, String> {
    float_bits(s, 23, 8).map(|b| b as u32)
}

pub fn const_f64(s: &str) -> Result<u64, String> {
    float_bits(s, 52, 11)
}

/// The bits of a WAT float literal, rounded to nearest even exactly like the
/// text format prescribes (`nan`, `nan:0x…`, hexadecimal and decimal forms).
fn float_bits(s: &str, mant_bits: u32, exp_bits: u32) -> Result<u64, String> {
    let owned: String = s.chars().filter(|c| *c != '_').collect();
    let s = owned.as_str();
    let (neg, body) = sign_split(s);
    let total = mant_bits + exp_bits;
    let sign: u128 = if neg { 1u128 << total } else { 0 };
    let all_exp = ((1u128 << exp_bits) - 1) << mant_bits;
    if body == "inf" {
        return Ok((sign | all_exp) as u64);
    }
    if body == "nan" {
        return Ok((sign | all_exp | (1u128 << (mant_bits - 1))) as u64);
    }
    if let Some(payload) = body.strip_prefix("nan:0x") {
        let p = u128::from_str_radix(payload, 16).map_err(|_| "bad nan payload")?;
        if p == 0 || p >= 1u128 << mant_bits {
            return Err(format!("bad nan payload `{payload}`"));
        }
        return Ok((sign | all_exp | p) as u64);
    }
    let hex = body.starts_with("0x") || body.starts_with("0X");
    if !hex {
        return if mant_bits == 23 {
            let v: f32 = body.parse().map_err(|_| format!("bad float `{s}`"))?;
            Ok((sign | v.to_bits() as u128) as u64)
        } else {
            let v: f64 = body.parse().map_err(|_| format!("bad float `{s}`"))?;
            Ok((sign | v.to_bits() as u128) as u64)
        };
    }
    let digits = &body[2..];
    let (digits, exp) = match digits.find(['p', 'P']) {
        Some(i) => (
            &digits[..i],
            digits[i + 1..]
                .parse::<i64>()
                .map_err(|_| "bad binary exponent")?,
        ),
        None => (digits, 0),
    };
    let (int, frac) = match digits.find('.') {
        Some(i) => (&digits[..i], &digits[i + 1..]),
        None => (digits, ""),
    };
    let mut m: u128 = 0;
    let mut sticky = false;
    let mut dropped: i64 = 0;
    for c in int.chars().chain(frac.chars()) {
        let d = c.to_digit(16).ok_or("bad hexadecimal digit")? as u128;
        if m >> 120 == 0 {
            m = (m << 4) | d;
        } else {
            sticky |= d != 0;
            dropped += 4;
        }
    }
    if m == 0 {
        return Ok(sign as u64);
    }
    let exp2 = exp - 4 * frac.chars().count() as i64 + dropped;
    let p = mant_bits + 1;
    let n = 128 - m.leading_zeros() as i64;
    let mut e = exp2 + n - 1;
    let shift = n - p as i64;
    let sig: u128 = if shift > 0 {
        let sh = shift as u32;
        let round = sh >= 1 && (m >> (sh - 1)) & 1 == 1;
        let lower = sh >= 2 && m & ((1u128 << (sh - 1)) - 1) != 0;
        let mut keep = m >> sh;
        if round && (lower || sticky || keep & 1 == 1) {
            keep += 1;
        }
        if keep >> p != 0 {
            keep >>= 1;
            e += 1;
        }
        keep
    } else {
        let sh = (-shift) as u32;
        if sh > 120 {
            return Ok(sign as u64);
        }
        m << sh
    };
    let bias = (1i64 << (exp_bits - 1)) - 1;
    let emax = bias;
    let emin = 1 - bias;
    let result: u128 = if e > emax {
        sign | all_exp
    } else if e >= emin {
        let field = (e + bias) as u128;
        sign | (field << mant_bits) | (sig & ((1u128 << mant_bits) - 1))
    } else {
        // `sig` carries the implicit bit, so a subnormal is `sig` shifted
        // down to the grid of 2^(emin - mant_bits), rounded to nearest even.
        let shift = (emin - e) as u32;
        let mut val: u128 = 0;
        if shift < p {
            let keep = sig >> shift;
            let rem = sig & ((1u128 << shift) - 1);
            let half = 1u128 << (shift - 1);
            val = keep;
            if rem > half || (rem == half && keep & 1 == 1) {
                val += 1;
            }
        }
        if val >= 1u128 << mant_bits {
            sign | (1u128 << mant_bits)
        } else {
            sign | (val & ((1u128 << mant_bits) - 1))
        }
    };
    Ok(result as u64)
}

fn opcode(op: &str) -> Option<u8> {
    Some(match op {
        "unreachable" => 0x00,
        "nop" => 0x01,
        "else" => 0x05,
        "end" => 0x0B,
        "br" => 0x0C,
        "br_if" => 0x0D,
        "br_table" => 0x0E,
        "return" => 0x0F,
        "call" => 0x10,
        "call_indirect" => 0x11,
        "drop" => 0x1A,
        "select" => 0x1B,
        "local.get" => 0x20,
        "local.set" => 0x21,
        "local.tee" => 0x22,
        "global.get" => 0x23,
        "global.set" => 0x24,
        "i32.load" => 0x28,
        "i64.load" => 0x29,
        "f32.load" => 0x2A,
        "f64.load" => 0x2B,
        "i32.load8_s" => 0x2C,
        "i32.load8_u" => 0x2D,
        "i32.load16_s" => 0x2E,
        "i32.load16_u" => 0x2F,
        "i64.load8_s" => 0x30,
        "i64.load8_u" => 0x31,
        "i64.load16_s" => 0x32,
        "i64.load16_u" => 0x33,
        "i64.load32_s" => 0x34,
        "i64.load32_u" => 0x35,
        "i32.store" => 0x36,
        "i64.store" => 0x37,
        "f32.store" => 0x38,
        "f64.store" => 0x39,
        "i32.store8" => 0x3A,
        "i32.store16" => 0x3B,
        "i64.store8" => 0x3C,
        "i64.store16" => 0x3D,
        "i64.store32" => 0x3E,
        "memory.size" => 0x3F,
        "memory.grow" => 0x40,
        "i32.const" => 0x41,
        "i64.const" => 0x42,
        "f32.const" => 0x43,
        "f64.const" => 0x44,
        "i32.eqz" => 0x45,
        "i32.eq" => 0x46,
        "i32.ne" => 0x47,
        "i32.lt_s" => 0x48,
        "i32.lt_u" => 0x49,
        "i32.gt_s" => 0x4A,
        "i32.gt_u" => 0x4B,
        "i32.le_s" => 0x4C,
        "i32.le_u" => 0x4D,
        "i32.ge_s" => 0x4E,
        "i32.ge_u" => 0x4F,
        "i64.eqz" => 0x50,
        "i64.eq" => 0x51,
        "i64.ne" => 0x52,
        "i64.lt_s" => 0x53,
        "i64.lt_u" => 0x54,
        "i64.gt_s" => 0x55,
        "i64.gt_u" => 0x56,
        "i64.le_s" => 0x57,
        "i64.le_u" => 0x58,
        "i64.ge_s" => 0x59,
        "i64.ge_u" => 0x5A,
        "f32.eq" => 0x5B,
        "f32.ne" => 0x5C,
        "f32.lt" => 0x5D,
        "f32.gt" => 0x5E,
        "f32.le" => 0x5F,
        "f32.ge" => 0x60,
        "f64.eq" => 0x61,
        "f64.ne" => 0x62,
        "f64.lt" => 0x63,
        "f64.gt" => 0x64,
        "f64.le" => 0x65,
        "f64.ge" => 0x66,
        "i32.clz" => 0x67,
        "i32.ctz" => 0x68,
        "i32.popcnt" => 0x69,
        "i32.add" => 0x6A,
        "i32.sub" => 0x6B,
        "i32.mul" => 0x6C,
        "i32.div_s" => 0x6D,
        "i32.div_u" => 0x6E,
        "i32.rem_s" => 0x6F,
        "i32.rem_u" => 0x70,
        "i32.and" => 0x71,
        "i32.or" => 0x72,
        "i32.xor" => 0x73,
        "i32.shl" => 0x74,
        "i32.shr_s" => 0x75,
        "i32.shr_u" => 0x76,
        "i32.rotl" => 0x77,
        "i32.rotr" => 0x78,
        "i64.clz" => 0x79,
        "i64.ctz" => 0x7A,
        "i64.popcnt" => 0x7B,
        "i64.add" => 0x7C,
        "i64.sub" => 0x7D,
        "i64.mul" => 0x7E,
        "i64.div_s" => 0x7F,
        "i64.div_u" => 0x80,
        "i64.rem_s" => 0x81,
        "i64.rem_u" => 0x82,
        "i64.and" => 0x83,
        "i64.or" => 0x84,
        "i64.xor" => 0x85,
        "i64.shl" => 0x86,
        "i64.shr_s" => 0x87,
        "i64.shr_u" => 0x88,
        "i64.rotl" => 0x89,
        "i64.rotr" => 0x8A,
        "f32.abs" => 0x8B,
        "f32.neg" => 0x8C,
        "f32.ceil" => 0x8D,
        "f32.floor" => 0x8E,
        "f32.trunc" => 0x8F,
        "f32.nearest" => 0x90,
        "f32.sqrt" => 0x91,
        "f32.add" => 0x92,
        "f32.sub" => 0x93,
        "f32.mul" => 0x94,
        "f32.div" => 0x95,
        "f32.min" => 0x96,
        "f32.max" => 0x97,
        "f32.copysign" => 0x98,
        "f64.abs" => 0x99,
        "f64.neg" => 0x9A,
        "f64.ceil" => 0x9B,
        "f64.floor" => 0x9C,
        "f64.trunc" => 0x9D,
        "f64.nearest" => 0x9E,
        "f64.sqrt" => 0x9F,
        "f64.add" => 0xA0,
        "f64.sub" => 0xA1,
        "f64.mul" => 0xA2,
        "f64.div" => 0xA3,
        "f64.min" => 0xA4,
        "f64.max" => 0xA5,
        "f64.copysign" => 0xA6,
        "i32.wrap_i64" => 0xA7,
        "i32.trunc_f32_s" => 0xA8,
        "i32.trunc_f32_u" => 0xA9,
        "i32.trunc_f64_s" => 0xAA,
        "i32.trunc_f64_u" => 0xAB,
        "i64.extend_i32_s" => 0xAC,
        "i64.extend_i32_u" => 0xAD,
        "i64.trunc_f32_s" => 0xAE,
        "i64.trunc_f32_u" => 0xAF,
        "i64.trunc_f64_s" => 0xB0,
        "i64.trunc_f64_u" => 0xB1,
        "f32.convert_i32_s" => 0xB2,
        "f32.convert_i32_u" => 0xB3,
        "f32.convert_i64_s" => 0xB4,
        "f32.convert_i64_u" => 0xB5,
        "f32.demote_f64" => 0xB6,
        "f64.convert_i32_s" => 0xB7,
        "f64.convert_i32_u" => 0xB8,
        "f64.convert_i64_s" => 0xB9,
        "f64.convert_i64_u" => 0xBA,
        "f64.promote_f32" => 0xBB,
        "i32.reinterpret_f32" => 0xBC,
        "i64.reinterpret_f64" => 0xBD,
        "f32.reinterpret_i32" => 0xBE,
        "f64.reinterpret_i64" => 0xBF,
        "i32.extend8_s" => 0xC0,
        "i32.extend16_s" => 0xC1,
        "i64.extend8_s" => 0xC2,
        "i64.extend16_s" => 0xC3,
        "i64.extend32_s" => 0xC4,
        _ => return None,
    })
}

fn sat_op(op: &str) -> Option<u32> {
    Some(match op {
        "i32.trunc_sat_f32_s" => 0,
        "i32.trunc_sat_f32_u" => 1,
        "i32.trunc_sat_f64_s" => 2,
        "i32.trunc_sat_f64_u" => 3,
        "i64.trunc_sat_f32_s" => 4,
        "i64.trunc_sat_f32_u" => 5,
        "i64.trunc_sat_f64_s" => 6,
        "i64.trunc_sat_f64_u" => 7,
        _ => return None,
    })
}

fn natural_align(op: &str) -> u32 {
    match op {
        "i32.load" | "f32.load" | "i32.store" | "f32.store" => 2,
        "i64.load" | "f64.load" | "i64.store" | "f64.store" => 3,
        "i64.load32_s" | "i64.load32_u" | "i64.store32" => 2,
        "i32.load16_s" | "i32.load16_u" | "i32.store16" | "i64.load16_s" | "i64.load16_u"
        | "i64.store16" => 1,
        _ => 0,
    }
}

fn is_load_store(op: &str) -> bool {
    op.contains(".load") || op.contains(".store")
}

fn parse_label(a: &str) -> Option<u32> {
    if let Some(h) = a.strip_prefix("0x") {
        u32::from_str_radix(h, 16).ok()
    } else {
        a.parse::<u32>().ok()
    }
}

fn label_like(a: &str) -> bool {
    a.starts_with('$') || parse_label(a).is_some()
}

fn idx(a: &str, named: &HashMap<String, u32>, what: &str) -> Result<u32, String> {
    if a.starts_with('$') {
        named
            .get(a)
            .copied()
            .ok_or_else(|| format!("unknown {what} `{a}`"))
    } else {
        a.parse::<u32>()
            .map_err(|_| format!("bad {what} index `{a}`"))
    }
}

fn depth(a: &str, labels: &[Option<String>]) -> Result<u32, String> {
    if a.starts_with('$') {
        labels
            .iter()
            .rev()
            .position(|l| l.as_deref() == Some(a))
            .map(|p| p as u32)
            .ok_or_else(|| format!("unknown label `{a}`"))
    } else {
        parse_label(a).ok_or_else(|| format!("bad label `{a}`"))
    }
}

fn tys(items: &[S]) -> Result<Vec<Ty>, String> {
    let mut out = Vec::new();
    for s in items {
        let a = atom(s).ok_or("expected a value type")?;
        if a.starts_with('$') {
            continue;
        }
        out.push(Ty::parse(a)?);
    }
    Ok(out)
}

impl Asm {
    fn type_index(&mut self, ty: FuncTy) -> u32 {
        if let Some(i) = self.types.iter().position(|t| *t == ty) {
            return i as u32;
        }
        self.types.push(ty);
        (self.types.len() - 1) as u32
    }

    fn parse_type(&mut self, l: &[S]) -> Result<(), String> {
        let mut i = 1;
        let name = opt_name(l, &mut i);
        let f = l
            .get(i)
            .and_then(list)
            .ok_or("a type without a function definition")?;
        if head(f) != Some("func") {
            return Err("a type that is not a function type".into());
        }
        let mut params = Vec::new();
        let mut results = Vec::new();
        for item in &f[1..] {
            let Some(sub) = list(item) else { continue };
            match head(sub) {
                Some("param") => params.extend(tys(&sub[1..])?),
                Some("result") => results.extend(tys(&sub[1..])?),
                _ => return Err("unexpected item in a function type".into()),
            }
        }
        let idx = self.type_index(FuncTy { params, results });
        if let Some(n) = name {
            self.ty_names.insert(n, idx);
        }
        Ok(())
    }

    fn parse_func(&mut self, l: &[S]) -> Result<(), String> {
        let mut i = 1;
        let name = opt_name(l, &mut i);
        let mut ty_use = None;
        let mut params: Vec<(Option<String>, Ty)> = Vec::new();
        let mut results = Vec::new();
        let mut exports = Vec::new();
        while let Some(sub) = l.get(i).and_then(list) {
            match head(sub) {
                Some("export") => {
                    let name = sub
                        .get(1)
                        .ok_or_else(|| "export without a name".to_string())?;
                    exports.push(
                        String::from_utf8(string(name)?.to_vec())
                            .map_err(|_| "export name is not UTF-8")?,
                    );
                    i += 1;
                }
                Some("type") => {
                    let a = sub
                        .get(1)
                        .and_then(atom)
                        .ok_or_else(|| "type use without a name".to_string())?;
                    ty_use = Some(a.to_string());
                    i += 1;
                }
                Some("param") => {
                    let (mut named, mut plain) = (None, Vec::new());
                    for s in &sub[1..] {
                        let a = atom(s).ok_or("expected a parameter")?;
                        if a.starts_with('$') {
                            named = Some(a.to_string());
                        } else {
                            plain.push(Ty::parse(a)?);
                        }
                    }
                    match (named, plain.is_empty()) {
                        (Some(n), false) => params.push((Some(n), plain[0])),
                        (Some(n), true) => params.push((Some(n), Ty::I32)),
                        (None, _) => params.extend(plain.into_iter().map(|t| (None, t))),
                    }
                    i += 1;
                }
                Some("result") => {
                    results.extend(tys(&sub[1..])?);
                    i += 1;
                }
                _ => break,
            }
        }
        let mut locals = Vec::new();
        while let Some(sub) = l.get(i).and_then(list) {
            if head(sub) != Some("local") {
                break;
            }
            let mut named = None;
            let mut plain = Vec::new();
            for s in &sub[1..] {
                let a = atom(s).ok_or("expected a local")?;
                if a.starts_with('$') {
                    named = Some(a.to_string());
                } else {
                    plain.push(Ty::parse(a)?);
                }
            }
            match (named, plain.is_empty()) {
                (Some(n), false) => locals.push((Some(n), plain[0])),
                (Some(n), true) => locals.push((Some(n), Ty::I32)),
                (None, _) => locals.extend(plain.into_iter().map(|t| (None, t))),
            }
            i += 1;
        }
        let ty = FuncTy {
            params: params.iter().map(|(_, t)| *t).collect(),
            results: results.clone(),
        };
        let func = self.funcs.len() as u32;
        if let Some(n) = name {
            self.func_names.insert(n, func);
        }
        for e in exports {
            self.exports.push((e, 0, func));
        }
        self.funcs.push(Func {
            ty,
            ty_use,
            params,
            locals,
            body: l[i..].to_vec(),
        });
        Ok(())
    }

    fn parse_memory(&mut self, l: &[S]) -> Result<(), String> {
        let mut i = 1;
        let _ = opt_name(l, &mut i);
        while let Some(sub) = l.get(i).and_then(list) {
            match head(sub) {
                Some("export") => {
                    let name = sub
                        .get(1)
                        .ok_or_else(|| "export without a name".to_string())?;
                    let name = String::from_utf8(string(name)?.to_vec())
                        .map_err(|_| "export name is not UTF-8")?;
                    self.exports.push((name, 2, 0));
                    i += 1;
                }
                _ => return Err("a memory with a data shorthand is not supported".into()),
            }
        }
        let mut nums = Vec::new();
        for s in &l[i..] {
            let a = atom(s).ok_or("expected a memory size")?;
            let pages = parse_int(a)?;
            if pages > u32::MAX as u64 {
                return Err(format!("a memory size of {a} does not fit in a u32"));
            }
            nums.push(pages as u32);
        }
        match nums.as_slice() {
            [min] => self.memory = Some((*min, None)),
            [min, max] => self.memory = Some((*min, Some(*max))),
            _ => return Err("a memory needs a minimum and at most a maximum".into()),
        }
        Ok(())
    }

    fn parse_global(&mut self, l: &[S]) -> Result<(), String> {
        let mut i = 1;
        let name = opt_name(l, &mut i);
        while let Some(sub) = l.get(i).and_then(list) {
            if head(sub) != Some("export") {
                break;
            }
            let name = sub
                .get(1)
                .ok_or_else(|| "export without a name".to_string())?;
            let n = String::from_utf8(string(name)?.to_vec())
                .map_err(|_| "export name is not UTF-8")?;
            self.exports.push((n, 3, self.globals.len() as u32));
            i += 1;
        }
        let (ty, mutable) = match l.get(i).and_then(atom) {
            Some(a) => {
                i += 1;
                (Ty::parse(a)?, false)
            }
            None => {
                let sub = l.get(i).and_then(list).ok_or("a global without a type")?;
                if head(sub) != Some("mut") {
                    return Err("a global without a type".into());
                }
                i += 1;
                let inner = sub.get(1).ok_or_else(|| "mut type".to_string())?;
                let inner = atom(inner).ok_or_else(|| "mut type".to_string())?;
                (Ty::parse(inner)?, true)
            }
        };
        if let Some(n) = name {
            self.global_names.insert(n, self.globals.len() as u32);
        }
        self.globals.push((ty, mutable, l[i..].to_vec()));
        Ok(())
    }

    fn parse_export(&mut self, l: &[S]) -> Result<(), String> {
        let name = String::from_utf8(string(l.get(1).ok_or("export without a name")?)?.to_vec())
            .map_err(|_| "export name is not UTF-8")?;
        let desc = l
            .get(2)
            .and_then(list)
            .ok_or("export without a descriptor")?;
        let kind = match head(desc) {
            Some("func") => 0,
            Some("table") => 1,
            Some("memory") => 2,
            Some("global") => 3,
            other => return Err(format!("export kind {other:?} is not supported")),
        };
        let a = desc
            .get(1)
            .and_then(atom)
            .ok_or("export without an index")?;
        let index = match kind {
            0 => idx(a, &self.func_names, "function")?,
            2 => 0,
            _ => idx(a, &self.global_names, "global")?,
        };
        self.exports.push((name, kind, index));
        Ok(())
    }

    fn parse_start(&mut self, l: &[S]) -> Result<(), String> {
        let a = l.get(1).and_then(atom).ok_or("start without a function")?;
        self.start = Some(idx(a, &self.func_names, "function")?);
        Ok(())
    }

    fn parse_data(&mut self, l: &[S]) -> Result<(), String> {
        let mut i = 1;
        let _ = opt_name(l, &mut i);
        let mut offset = Vec::new();
        let mut bytes = Vec::new();
        for s in &l[i..] {
            match s {
                S::Str(b) => bytes.extend_from_slice(b),
                S::List(_) => {
                    if !offset.is_empty() {
                        return Err("a data segment with two offsets".into());
                    }
                    let sub = list(s).unwrap_or(&[]);
                    if head(sub) == Some("offset") {
                        offset = sub[1..].to_vec();
                    } else {
                        offset = sub.to_vec();
                    }
                }
                S::Atom(_) => return Err("unexpected atom in a data segment".into()),
            }
        }
        if offset.is_empty() {
            return Err("a passive data segment is not supported".into());
        }
        self.data.push((offset, bytes));
        Ok(())
    }

    fn imm(&self, op: &str, items: &[S], at: usize, b: &Body) -> Result<(Imm, usize), String> {
        let take = |what: &str| -> Result<&str, String> {
            items
                .get(at)
                .and_then(atom)
                .ok_or_else(|| format!("{op} needs {what}"))
        };
        match op {
            "i32.const" | "i64.const" | "f32.const" | "f64.const" => {
                Ok((Imm::Lit(take("a literal")?.to_string()), 1))
            }
            "local.get" | "local.set" | "local.tee" => {
                Ok((Imm::Index(idx(take("a local")?, &b.locals, "local")?), 1))
            }
            "global.get" | "global.set" => {
                Ok((Imm::Index(idx(take("a global")?, &b.globals, "global")?), 1))
            }
            "call" => Ok((
                Imm::Index(idx(take("a function")?, &b.funcs, "function")?),
                1,
            )),
            "br" | "br_if" => Ok((Imm::Index(depth(take("a label")?, &b.labels)?), 1)),
            "br_table" => {
                let mut labels = Vec::new();
                while let Some(a) = items.get(at + labels.len()).and_then(atom) {
                    if !label_like(a) {
                        break;
                    }
                    labels.push(depth(a, &b.labels)?);
                }
                if labels.is_empty() {
                    return Err("br_table needs at least one label".into());
                }
                let used = labels.len();
                Ok((Imm::Labels(labels), used))
            }
            op if is_load_store(op) => {
                let mut align = natural_align(op);
                let mut offset = 0;
                let mut used = 0;
                while let Some(a) = items.get(at + used).and_then(atom) {
                    if let Some(v) = a.strip_prefix("offset=") {
                        let raw = parse_int(v)?;
                        if raw > u32::MAX as u64 {
                            return Err(format!("offset={v} does not fit in a u32"));
                        }
                        offset = raw as u32;
                    } else if let Some(v) = a.strip_prefix("align=") {
                        let bytes = parse_i32(v)? as u32;
                        if !bytes.is_power_of_two() {
                            return Err(format!("align={bytes} is not a power of two"));
                        }
                        align = bytes.trailing_zeros();
                    } else {
                        break;
                    }
                    used += 1;
                }
                Ok((Imm::Mem(align, offset), used))
            }
            "call_indirect" => Err("call_indirect is not supported by the assembler".into()),
            _ => Ok((Imm::None, 0)),
        }
    }

    fn write(&self, op: &str, imm: Imm, b: &mut Body) -> Result<(), String> {
        if let Some(n) = sat_op(op) {
            b.out.push(0xFC);
            uleb(&mut b.out, n as u64);
            return Ok(());
        }
        match imm {
            Imm::None => {
                let opc =
                    opcode(op).ok_or_else(|| format!("instruction `{op}` is not supported"))?;
                b.out.push(opc);
                if op == "memory.size" || op == "memory.grow" {
                    b.out.push(0);
                }
            }
            Imm::Lit(s) => match op {
                "i32.const" => {
                    b.out.push(0x41);
                    sleb(&mut b.out, parse_i32(&s)? as i64);
                }
                "i64.const" => {
                    b.out.push(0x42);
                    sleb(&mut b.out, parse_i64(&s)?);
                }
                "f32.const" => {
                    b.out.push(0x43);
                    b.out.extend_from_slice(&const_f32(&s)?.to_le_bytes());
                }
                "f64.const" => {
                    b.out.push(0x44);
                    b.out.extend_from_slice(&const_f64(&s)?.to_le_bytes());
                }
                other => return Err(format!("`{other}` has no literal")),
            },
            Imm::Index(v) => {
                let opc =
                    opcode(op).ok_or_else(|| format!("instruction `{op}` is not supported"))?;
                b.out.push(opc);
                uleb(&mut b.out, v as u64);
            }
            Imm::Labels(v) => {
                b.out.push(0x0E);
                uleb(&mut b.out, v.len() as u64 - 1);
                for l in v {
                    uleb(&mut b.out, l as u64);
                }
            }
            Imm::Mem(align, offset) => {
                let opc =
                    opcode(op).ok_or_else(|| format!("instruction `{op}` is not supported"))?;
                b.out.push(opc);
                uleb(&mut b.out, align as u64);
                uleb(&mut b.out, offset as u64);
            }
        }
        Ok(())
    }

    fn block_type(&mut self, params: Vec<Ty>, results: Vec<Ty>) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        if params.is_empty() && results.len() <= 1 {
            match results.first() {
                None => out.push(0x40),
                Some(t) => out.push(t.byte()),
            }
        } else {
            let i = self.type_index(FuncTy { params, results });
            sleb(&mut out, i as i64);
        }
        Ok(out)
    }

    fn block_form(&mut self, items: &[S], i: &mut usize) -> Result<Vec<u8>, String> {
        let mut params = Vec::new();
        let mut results = Vec::new();
        while let Some(sub) = items.get(*i).and_then(list) {
            match head(sub) {
                Some("param") => params.extend(tys(&sub[1..])?),
                Some("result") => results.extend(tys(&sub[1..])?),
                Some("type") => {
                    let a = sub
                        .get(1)
                        .and_then(atom)
                        .ok_or_else(|| "a block type use without a name".to_string())?;
                    let t = idx(a, &self.ty_names, "type")?;
                    let ty = self
                        .types
                        .get(t as usize)
                        .cloned()
                        .ok_or_else(|| format!("type index {t} is not defined"))?;
                    params = ty.params;
                    results = ty.results;
                }
                _ => break,
            }
            *i += 1;
        }
        self.block_type(params, results)
    }

    fn seq(&mut self, forms: &[S], b: &mut Body) -> Result<(), String> {
        let mut i = 0;
        while i < forms.len() {
            match &forms[i] {
                S::List(l) => {
                    self.folded(l, b)?;
                    i += 1;
                }
                S::Atom(_) => i += self.plain(forms, i, b)?,
                S::Str(_) => return Err("a string in a function body".into()),
            }
        }
        Ok(())
    }

    fn plain(&mut self, forms: &[S], i: usize, b: &mut Body) -> Result<usize, String> {
        let op = atom(&forms[i])
            .ok_or("expected an instruction")?
            .to_string();
        let mut at = i + 1;
        match op.as_str() {
            "block" | "loop" => {
                let name = opt_name(forms, &mut at);
                let bt = self.block_form(forms, &mut at)?;
                b.out.push(if op == "block" { 0x02 } else { 0x03 });
                b.out.extend_from_slice(&bt);
                b.labels.push(name);
                Ok(at - i)
            }
            "if" => {
                let name = opt_name(forms, &mut at);
                let bt = self.block_form(forms, &mut at)?;
                b.out.push(0x04);
                b.out.extend_from_slice(&bt);
                b.labels.push(name);
                Ok(at - i)
            }
            "else" => {
                b.out.push(0x05);
                Ok(1)
            }
            "end" => {
                b.out.push(0x0B);
                b.labels.pop();
                Ok(1)
            }
            "unreachable" | "nop" | "return" | "drop" | "select" => {
                self.write(&op, Imm::None, b)?;
                Ok(1)
            }
            _ if opcode(&op).is_some() || sat_op(&op).is_some() => {
                let (imm, used) = self.imm(&op, forms, at, b)?;
                at += used;
                self.write(&op, imm, b)?;
                Ok(at - i)
            }
            other => Err(format!("instruction `{other}` is not supported")),
        }
    }

    fn folded(&mut self, l: &[S], b: &mut Body) -> Result<(), String> {
        let op = head(l).ok_or("an empty instruction")?.to_string();
        match op.as_str() {
            "block" | "loop" => {
                let mut i = 1;
                let name = opt_name(l, &mut i);
                let bt = self.block_form(l, &mut i)?;
                b.out.push(if op == "block" { 0x02 } else { 0x03 });
                b.out.extend_from_slice(&bt);
                b.labels.push(name);
                self.seq(&l[i..], b)?;
                b.out.push(0x0B);
                b.labels.pop();
                Ok(())
            }
            "if" => {
                let mut i = 1;
                let name = opt_name(l, &mut i);
                let bt = self.block_form(l, &mut i)?;
                let then_at = l[i..]
                    .iter()
                    .position(|s| s.as_list().and_then(head) == Some("then"))
                    .map(|p| p + i)
                    .ok_or("an if without then")?;
                self.seq(&l[i..then_at], b)?;
                b.out.push(0x04);
                b.out.extend_from_slice(&bt);
                b.labels.push(name);
                let then_body = l[then_at].as_list().unwrap_or(&[]);
                self.seq(&then_body[1..], b)?;
                if let Some(else_at) = l[then_at + 1..]
                    .iter()
                    .position(|s| s.as_list().and_then(head) == Some("else"))
                    .map(|p| p + then_at + 1)
                {
                    b.out.push(0x05);
                    let else_body = l[else_at].as_list().unwrap_or(&[]);
                    self.seq(&else_body[1..], b)?;
                }
                b.out.push(0x0B);
                b.labels.pop();
                Ok(())
            }
            "then" | "else" => Err("then/else outside an if".into()),
            _ if opcode(&op).is_some() || sat_op(&op).is_some() => {
                let mut i = 1;
                let (imm, used) = self.imm(&op, l, i, b)?;
                i += used;
                self.seq(&l[i..], b)?;
                self.write(&op, imm, b)
            }
            other => Err(format!("instruction `{other}` is not supported")),
        }
    }

    fn encode(&mut self) -> Result<Vec<u8>, String> {
        // Resolve `(type …)` uses now that every type field has been read.
        for fi in 0..self.funcs.len() {
            let Some(raw) = self.funcs[fi].ty_use.clone() else {
                continue;
            };
            let t = idx(&raw, &self.ty_names, "type")?;
            let ty = self
                .types
                .get(t as usize)
                .cloned()
                .ok_or_else(|| format!("type index {t} is not defined"))?;
            // A `(type $t)` that brings parameters without naming them still
            // makes them locals: the body's declared locals come after them.
            if self.funcs[fi].params.is_empty() && !ty.params.is_empty() {
                self.funcs[fi].params = ty.params.iter().map(|p| (None, *p)).collect();
            }
            self.funcs[fi].ty = ty;
        }
        let mut bodies: Vec<EncodedBody> = Vec::new();
        for fi in 0..self.funcs.len() {
            let params = self.funcs[fi].params.clone();
            let locals = self.funcs[fi].locals.clone();
            let body = self.funcs[fi].body.clone();
            let mut b = Body::new(&self.func_names, &self.global_names, &params, &locals);
            b.labels.push(None);
            self.seq(&body, &mut b)?;
            b.out.push(0x0B);
            let mut groups: Vec<(u32, Ty)> = Vec::new();
            for (_, t) in &locals {
                match groups.last_mut() {
                    Some((n, gt)) if *gt == *t => *n += 1,
                    _ => groups.push((1, *t)),
                }
            }
            bodies.push((groups, b.out));
        }
        let mut global_inits = Vec::new();
        for gi in 0..self.globals.len() {
            let init = self.globals[gi].2.clone();
            let mut b = Body::new(&self.func_names, &self.global_names, &[], &[]);
            b.labels.push(None);
            self.seq(&init, &mut b)?;
            b.out.push(0x0B);
            global_inits.push(b.out);
        }
        let mut data = Vec::new();
        let segments = self.data.clone();
        for (off, bytes) in segments {
            let bytes = bytes.clone();
            let mut b = Body::new(&self.func_names, &self.global_names, &[], &[]);
            b.labels.push(None);
            self.seq(&off, &mut b)?;
            b.out.push(0x0B);
            data.push((b.out, bytes));
        }
        let mut ty_idx: Vec<u32> = Vec::new();
        for fi in 0..self.funcs.len() {
            let t = self.funcs[fi].ty.clone();
            ty_idx.push(self.type_index(t));
        }

        let mut out = vec![0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00];
        if !self.types.is_empty() {
            let mut s = Vec::new();
            uleb(&mut s, self.types.len() as u64);
            for t in &self.types {
                s.push(0x60);
                uleb(&mut s, t.params.len() as u64);
                for p in &t.params {
                    s.push(p.byte());
                }
                uleb(&mut s, t.results.len() as u64);
                for r in &t.results {
                    s.push(r.byte());
                }
            }
            section(&mut out, 1, &s);
        }
        if !self.funcs.is_empty() {
            let mut s = Vec::new();
            uleb(&mut s, self.funcs.len() as u64);
            for i in &ty_idx {
                uleb(&mut s, *i as u64);
            }
            section(&mut out, 3, &s);
        }
        if let Some((min, max)) = self.memory {
            let mut s = Vec::new();
            uleb(&mut s, 1);
            match max {
                None => {
                    s.push(0);
                    uleb(&mut s, min as u64);
                }
                Some(max) => {
                    s.push(1);
                    uleb(&mut s, min as u64);
                    uleb(&mut s, max as u64);
                }
            }
            section(&mut out, 5, &s);
        }
        if !self.globals.is_empty() {
            let mut s = Vec::new();
            uleb(&mut s, self.globals.len() as u64);
            for (i, (ty, mutable, _)) in self.globals.iter().enumerate() {
                s.push(ty.byte());
                s.push(*mutable as u8);
                s.extend_from_slice(&global_inits[i]);
            }
            section(&mut out, 6, &s);
        }
        if !self.exports.is_empty() {
            let mut s = Vec::new();
            uleb(&mut s, self.exports.len() as u64);
            for (name, kind, index) in &self.exports {
                uleb(&mut s, name.len() as u64);
                s.extend_from_slice(name.as_bytes());
                s.push(*kind);
                uleb(&mut s, *index as u64);
            }
            section(&mut out, 7, &s);
        }
        if let Some(start) = self.start {
            let mut s = Vec::new();
            uleb(&mut s, start as u64);
            section(&mut out, 8, &s);
        }
        if !bodies.is_empty() {
            let mut s = Vec::new();
            uleb(&mut s, bodies.len() as u64);
            for (groups, body) in &bodies {
                let mut locals = Vec::new();
                uleb(&mut locals, groups.len() as u64);
                for (n, t) in groups {
                    uleb(&mut locals, *n as u64);
                    locals.push(t.byte());
                }
                uleb(&mut s, (locals.len() + body.len()) as u64);
                s.extend_from_slice(&locals);
                s.extend_from_slice(body);
            }
            section(&mut out, 10, &s);
        }
        if !data.is_empty() {
            let mut s = Vec::new();
            uleb(&mut s, data.len() as u64);
            for (off, bytes) in &data {
                uleb(&mut s, 0);
                s.extend_from_slice(off);
                uleb(&mut s, bytes.len() as u64);
                s.extend_from_slice(bytes);
            }
            section(&mut out, 11, &s);
        }
        Ok(out)
    }
}

trait AsList {
    fn as_list(&self) -> Option<&[S]>;
}

impl AsList for S {
    fn as_list(&self) -> Option<&[S]> {
        list(self)
    }
}

/// Assembles the fields of one module (without the leading `module`).
pub fn assemble(fields: &[S]) -> Result<Vec<u8>, String> {
    let mut a = Asm::default();
    for f in fields {
        let l = list(f).ok_or("an atom in a module")?;
        match head(l).ok_or("an empty module field")? {
            "type" => a.parse_type(l)?,
            "func" => a.parse_func(l)?,
            "memory" => a.parse_memory(l)?,
            "global" => a.parse_global(l)?,
            "export" => a.parse_export(l)?,
            "start" => a.parse_start(l)?,
            "data" => a.parse_data(l)?,
            other => {
                return Err(format!(
                    "module field `{other}` is outside the MVP the tests use"
                ));
            }
        }
    }
    a.encode()
}
