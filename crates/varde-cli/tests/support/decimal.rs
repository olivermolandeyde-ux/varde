// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Oracles for float literals (plan v10.3 §7.6) that do not use
//! `str::parse::<f64>`.
//!
//! O2 builds test vectors from the IEEE 754 definition with integers only:
//! for a positive finite bit pattern `b` with value `m·2^q`, it writes the
//! exact decimal expansion of the value, of the midpoint between `b` and the
//! next representable value, and of the midpoint plus and minus one unit in
//! a digit five places after the midpoint's last digit. The expected bits
//! follow from round-to-nearest, ties-to-even. The bignum here is a plain
//! base-10⁹ number that only multiplies by small factors.
//!
//! O3 is a fixed list of values that are defined, not computed.

/// What a float literal must become: its bits, or E0006 (overflow).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expect {
    Bits(u64),
    Overflow,
}

impl Expect {
    /// The canonical text the Varde driver prints for a result.
    pub fn text(self) -> String {
        match self {
            Expect::Bits(b) => format!("0x{b:016X}"),
            Expect::Overflow => "E0006".to_string(),
        }
    }
}

/// Which side of `b` a vector is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Exact,
    Midpoint,
    Above,
    Below,
}

/// One constructed vector: the literal, what it must give, and how it was
/// built.
#[derive(Debug, Clone)]
pub struct Vector {
    pub literal: String,
    pub expect: Expect,
    pub kind: Kind,
    pub base: u64,
}

const INF: u64 = 0x7FF0_0000_0000_0000;
const LIMB: u64 = 1_000_000_000;

/// An unsigned integer in base 10⁹, least significant limb first.
#[derive(Clone)]
struct Big(Vec<u64>);

impl Big {
    fn from(n: u64) -> Big {
        let mut limbs = vec![n % LIMB];
        let mut rest = n / LIMB;
        while rest > 0 {
            limbs.push(rest % LIMB);
            rest /= LIMB;
        }
        Big(limbs)
    }

    fn mul_small(&mut self, f: u64) {
        let mut carry = 0;
        for limb in &mut self.0 {
            let v = *limb * f + carry;
            *limb = v % LIMB;
            carry = v / LIMB;
        }
        while carry > 0 {
            self.0.push(carry % LIMB);
            carry /= LIMB;
        }
    }

    fn digits(&self) -> String {
        let mut out = String::new();
        let mut iter = self.0.iter().rev();
        if let Some(top) = iter.next() {
            out.push_str(&top.to_string());
        }
        for limb in iter {
            out.push_str(&format!("{limb:09}"));
        }
        out
    }
}

/// `(m, q)` with value `m·2^q` for a positive finite pattern.
fn value(bits: u64) -> (u64, i64) {
    let field = (bits >> 52) as i64;
    let fraction = bits & ((1 << 52) - 1);
    if field == 0 {
        (fraction, -1074)
    } else {
        (fraction | (1 << 52), field - 1075)
    }
}

/// The exact decimal of `m·2^q` as `(digits, exponent)`, value
/// `digits·10^exponent`, with `digits` free of leading zeros (but `"0"`
/// for zero).
fn exact(m: u64, q: i64) -> (String, i64) {
    let mut n = Big::from(m);
    if q >= 0 {
        for _ in 0..q {
            n.mul_small(2);
        }
        (n.digits(), 0)
    } else {
        // m·2^q = m·5^(-q) / 10^(-q)
        for _ in 0..-q {
            n.mul_small(5);
        }
        (n.digits(), q)
    }
}

/// A Varde float literal for `digits·10^exponent`.
fn literal(digits: &str, exponent: i64) -> String {
    if exponent == 0 {
        format!("{digits}.0")
    } else {
        format!("{digits}e{exponent}")
    }
}

/// `digits − 1` for a positive decimal string.
fn decrement(digits: &str) -> String {
    let mut bytes = digits.as_bytes().to_vec();
    let mut i = bytes.len();
    loop {
        i -= 1;
        if bytes[i] == b'0' {
            bytes[i] = b'9';
        } else {
            bytes[i] -= 1;
            break;
        }
    }
    let text = String::from_utf8(bytes).expect("ASCII");
    let trimmed = text.trim_start_matches('0');
    if trimmed.is_empty() {
        "0".to_string()
    } else {
        trimmed.to_string()
    }
}

fn bits_or_overflow(bits: u64) -> Expect {
    if bits >= INF {
        Expect::Overflow
    } else {
        Expect::Bits(bits)
    }
}

/// The four vectors around a positive finite pattern `b` (plan §7.6, O2).
pub fn vectors(b: u64) -> Vec<Vector> {
    assert!(b < INF, "{b:#x} is not positive and finite");
    let (m, q) = value(b);
    let next = b + 1;
    let mut out = Vec::new();
    let (digits, exponent) = exact(m, q);
    out.push(Vector {
        literal: literal(&digits, exponent),
        expect: Expect::Bits(b),
        kind: Kind::Exact,
        base: b,
    });
    // The midpoint between m·2^q and the next value is (2m+1)·2^(q−1),
    // also across a binade (the spacing below the boundary is 2^q) and at
    // the largest finite value (the midpoint is 2^1024 − 2^970).
    let (mid, mid_exp) = exact(2 * m + 1, q - 1);
    let even = if b & 1 == 0 { b } else { next };
    out.push(Vector {
        literal: literal(&mid, mid_exp),
        expect: bits_or_overflow(even),
        kind: Kind::Midpoint,
        base: b,
    });
    out.push(Vector {
        literal: literal(&format!("{mid}00001"), mid_exp - 5),
        expect: bits_or_overflow(next),
        kind: Kind::Above,
        base: b,
    });
    out.push(Vector {
        literal: literal(&format!("{}99999", decrement(&mid)), mid_exp - 5),
        expect: Expect::Bits(b),
        kind: Kind::Below,
        base: b,
    });
    out
}

/// A positive finite pattern from a 64-bit LCG state.
pub fn random_finite(state: &mut u64) -> u64 {
    loop {
        *state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let b = *state & 0x7FFF_FFFF_FFFF_FFFF;
        if b < INF {
            return b;
        }
    }
}

/// The fixed patterns around every class boundary of plan §7.2, then
/// powers of two and the patterns closest to powers of ten.
pub fn boundary_patterns() -> Vec<u64> {
    let mut out = vec![
        0x0000_0000_0000_0000, // +0: its midpoint is 2^-1075
        0x0000_0000_0000_0001, // smallest subnormal
        0x0000_0000_0000_0002,
        0x0000_0000_0000_0003,
        0x0008_0000_0000_0000,
        0x000F_FFFF_FFFF_FFFE,
        0x000F_FFFF_FFFF_FFFF, // largest subnormal
        0x0010_0000_0000_0000, // MIN_POSITIVE
        0x0010_0000_0000_0001,
        0x001F_FFFF_FFFF_FFFF,
        0x3FEF_FFFF_FFFF_FFFF,
        0x3FF0_0000_0000_0000, // 1.0
        0x3FF0_0000_0000_0001,
        0x4340_0000_0000_0000, // 2^53
        0x4340_0000_0000_0001,
        0x433F_FFFF_FFFF_FFFF,
        0x7FEF_FFFF_FFFF_FFFE,
        0x7FEF_FFFF_FFFF_FFFF, // MAX: its midpoint overflows
    ];
    // Powers of two over the whole range (normal and subnormal).
    for field in (1..2047).step_by(97) {
        out.push((field as u64) << 52);
    }
    for shift in (0..52).step_by(7) {
        out.push(1 << shift);
    }
    out
}

/// O3: values fixed by the definition (plan §7.6).
pub const GOLDEN: &[(&str, Expect)] = &[
    ("1.0", Expect::Bits(0x3FF0_0000_0000_0000)),
    ("0.5", Expect::Bits(0x3FE0_0000_0000_0000)),
    ("2.0", Expect::Bits(0x4000_0000_0000_0000)),
    ("0.1", Expect::Bits(0x3FB9_9999_9999_999A)),
    ("9007199254740993.0", Expect::Bits(0x4340_0000_0000_0000)),
    (
        "1.7976931348623157e308",
        Expect::Bits(0x7FEF_FFFF_FFFF_FFFF),
    ),
    (
        "2.2250738585072014e-308",
        Expect::Bits(0x0010_0000_0000_0000),
    ),
    (
        "2.225073858507201e-308",
        Expect::Bits(0x000F_FFFF_FFFF_FFFF),
    ),
    ("5e-324", Expect::Bits(0x0000_0000_0000_0001)),
    ("0.0", Expect::Bits(0)),
    ("00.000", Expect::Bits(0)),
    ("0e999999999999", Expect::Bits(0)),
    ("2.4703282292062327e-324", Expect::Bits(0)),
    ("2.4703282292062328e-324", Expect::Bits(1)),
    (
        "1.7976931348623158e308",
        Expect::Bits(0x7FEF_FFFF_FFFF_FFFF),
    ),
    ("1.7976931348623159e308", Expect::Overflow),
    ("1e99999999999999999999", Expect::Overflow),
    ("1e-99999999999999999999", Expect::Bits(0)),
];

/// O1: the Rust standard library, the same call the Rust lexer uses.
pub fn rust_std(literal: &str) -> Expect {
    let v: f64 = literal.parse().expect("a float literal");
    if v.is_infinite() {
        Expect::Overflow
    } else {
        Expect::Bits(v.to_bits())
    }
}
