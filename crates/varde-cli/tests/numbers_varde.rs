// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V10.3.2: `compiler/numbers.varde` against the oracles (plan v10.3 §7.6).
//!
//! A generated Varde driver gets only the literal spellings (as string
//! literals) and prints, for each, its index and the result computed by
//! `int_value` or `float_value`: decimal for integers, `0x` and sixteen
//! uppercase hex digits or `E0006` for floats. Rust compares the text with
//! the expected results: the Rust lexer itself (O1, `lex_all`), the
//! construction vectors (O2) and the defined values (O3). The Varde result
//! is never compared with another Varde result, and neither side uses
//! stage0's `Float`.

#[allow(dead_code)] // the tests use a subset of the corpus helpers.
#[path = "support/corpus.rs"]
mod corpus;
#[allow(dead_code)] // the tests use a subset of the oracle helpers.
#[path = "support/decimal.rs"]
mod decimal;
#[path = "support/lex_dump.rs"]
mod lex_dump;
#[path = "support/varde_driver.rs"]
mod varde_driver;

use std::collections::BTreeMap;

use decimal::Expect;
use varde_syntax::TokenKind;

/// Fuel for one driver run: a test budget, not a limit of the code tested.
const FUEL: u64 = 200_000_000_000;

/// Number of parallel parts for the long lists.
const PARTS: usize = 6;

/// Number of random literals for `numbers_float_bits_match_rust`.
const RANDOM_LITERALS: usize = 5000;

fn varde_string(text: &str) -> String {
    format!("\"{text}\"")
}

/// The Rust lexer's result for a float literal (O1): the token's bits, or
/// E0006. The literal must lex to exactly one float token (or one error
/// token with E0006) and nothing else.
fn rust_float(literal: &str) -> Expect {
    let (lexed, errors) = varde_syntax::lex_all(literal);
    let kinds: Vec<&TokenKind> = lexed
        .tokens
        .iter()
        .map(|t| &t.kind)
        .filter(|k| !matches!(k, TokenKind::Eof))
        .collect();
    match (kinds.as_slice(), errors.as_slice()) {
        ([TokenKind::Float(f)], []) => Expect::Bits(f.to_bits()),
        ([TokenKind::Error], [e]) if e.message == "number is too large for a Float" => {
            Expect::Overflow
        }
        _ => panic!("{literal:?} is not one float literal: {kinds:?} {errors:?}"),
    }
}

/// The Rust lexer's value for an integer literal.
fn rust_int(literal: &str) -> u64 {
    let (lexed, errors) = varde_syntax::lex_all(literal);
    assert!(errors.is_empty(), "{literal}: {errors:?}");
    match &lexed.tokens[0].kind {
        TokenKind::Int(v) => *v,
        other => panic!("{literal:?} is not an integer literal: {other:?}"),
    }
}

/// Runs `float_value` on every literal and returns one result line each.
fn varde_floats(tag: &str, literals: &[String]) -> Vec<String> {
    let mut main = String::from(
        "// SPDX-License-Identifier: LicenseRef-VTL-1.0
fn vis(i: Int, s: String) {
    match float_value(s) {
        .bits(b) => print(\"\\(i) \\(dump_bits(b))\")
        .overflow => print(\"\\(i) E0006\")
    }
}

fn main() {
",
    );
    for (i, literal) in literals.iter().enumerate() {
        main.push_str(&format!("    vis({i}, {})\n", varde_string(literal)));
    }
    main.push_str("}\n");
    varde_driver::run(tag, &main, FUEL)
        .lines()
        .map(str::to_string)
        .collect()
}

/// Checks the Varde results for `cases` (literal, expected) and returns the
/// number checked.
fn check_floats(tag: &str, cases: &[(String, Expect)]) -> usize {
    let literals: Vec<String> = cases.iter().map(|(l, _)| l.clone()).collect();
    let actual = varde_floats(tag, &literals);
    let expected: Vec<String> = cases
        .iter()
        .enumerate()
        .map(|(i, (_, e))| format!("{i} {}", e.text()))
        .collect();
    let wrong: Vec<String> = expected
        .iter()
        .zip(&actual)
        .zip(cases)
        .filter(|((e, a), _)| e != a)
        .take(10)
        .map(|((e, a), (l, _))| format!("{l}\n  Varde: {a}\n  expected: {e}"))
        .collect();
    assert!(
        wrong.is_empty() && actual.len() == expected.len(),
        "{tag}: {} results for {} literals; first differences:\n{}",
        actual.len(),
        expected.len(),
        wrong.join("\n")
    );
    cases.len()
}

fn part<T: Clone>(all: &[T], k: usize) -> Vec<T> {
    all.iter()
        .enumerate()
        .filter(|(i, _)| i % PARTS == k)
        .map(|(_, x)| x.clone())
        .collect()
}

// ---- the inputs

/// O2: every construction vector, each also cross-checked against O1.
fn construction_cases() -> Vec<(String, Expect)> {
    let mut patterns = decimal::boundary_patterns();
    let mut state = 0x0B5E_55ED_u64;
    for _ in 0..600 {
        patterns.push(decimal::random_finite(&mut state));
    }
    patterns
        .into_iter()
        .flat_map(decimal::vectors)
        .map(|v| {
            assert_eq!(rust_float(&v.literal), v.expect, "O1 = O2 on {}", v.literal);
            (v.literal, v.expect)
        })
        .collect()
}

fn next(state: &mut u64) -> u64 {
    *state = state
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    *state >> 11
}

fn digits(state: &mut u64, n: usize) -> String {
    (0..n)
        .map(|_| char::from(b'0' + (next(state) % 10) as u8))
        .collect()
}

/// O1: literals of many shapes, with the Rust lexer as the oracle.
fn rust_cases() -> Vec<(String, Expect)> {
    let mut state = 0x00D1_5EA5_E000_u64;
    let mut literals: Vec<String> = Vec::new();
    // Shortest round-trip spellings of random finite values.
    for _ in 0..RANDOM_LITERALS / 2 {
        let b = decimal::random_finite(&mut state);
        literals.push(format!("{:e}", f64::from_bits(b)));
    }
    // Random digit strings with a fraction and an exponent.
    for _ in 0..RANDOM_LITERALS / 2 {
        let int_len = 1 + (next(&mut state) % 25) as usize;
        let frac_len = (next(&mut state) % 25) as usize;
        let mut lit = digits(&mut state, int_len);
        if frac_len > 0 {
            lit.push('.');
            lit.push_str(&digits(&mut state, frac_len));
        }
        let e = (next(&mut state) % 760) as i64 - 380;
        if frac_len == 0 || !next(&mut state).is_multiple_of(4) {
            lit.push_str(&format!("e{e}"));
        }
        literals.push(lit);
    }
    // Long digit lists (1 000+ digits), with and without an exponent.
    for k in 0..40 {
        let len = 1000 + 37 * k;
        let point = (next(&mut state) as usize) % len;
        let all = digits(&mut state, len);
        let mut lit = format!("{}.{}", &all[..point.max(1)], &all[point.max(1)..]);
        if lit.ends_with('.') {
            lit.push('0');
        }
        if k % 2 == 1 {
            lit.push_str(&format!("e-{}", 300 + k * 17));
        }
        literals.push(lit);
    }
    // Exponents with a sign, large and small, and saturation.
    for lit in [
        "1e+5",
        "1E5",
        "1.5E-5",
        "123456789e-317",
        "0.000000000000000000000000001e-300",
        "1e308",
        "1e309",
        "10e308",
        "0.1e310",
        "0.01e310",
        "1e-324",
        "1e-325",
        "9e-325",
        "3e-324",
        "1e400",
        "1e-400",
        "0e999999999999",
        "0.0000e-99999999999999999999",
        "1e99999999999999999999",
        "1e-99999999999999999999",
        "17976931348623157e292",
        "179769313486231580793728971405303415079934132710037826936173778980444968292764750946649017977587207096330286416692887910946555547851940402630657488671505820681908902000708383676273854845817711531764475730270069855571366959622842914819860834936475292719074168444365510704342711559699508093042880177904174497791.0",
        "179769313486231580793728971405303415079934132710037826936173778980444968292764750946649017977587207096330286416692887910946555547851940402630657488671505820681908902000708383676273854845817711531764475730270069855571366959622842914819860834936475292719074168444365510704342711559699508093042880177904174497792.0",
        "9007199254740991.0",
        "9007199254740992.0",
        "9007199254740993.0",
        "9007199254740994.0",
        "9007199254740995.0",
        "4.9406564584124654e-324",
        "2.2250738585072011e-308",
        "2.2250738585072012e-308",
    ] {
        literals.push(lit.to_string());
    }
    // Powers of two and ten.
    for k in 0..=1100 {
        if k % 11 == 0 {
            literals.push(format!("1e{}", k as i64 - 400));
        }
    }
    literals
        .into_iter()
        .map(|l| {
            let e = rust_float(&l);
            (l, e)
        })
        .collect()
}

/// O3, plus the required boundary cases of plan §7.6 that are exact
/// decimals of a pattern or a midpoint (built by O2, checked by O1).
fn golden_cases() -> Vec<(String, Expect)> {
    let mut out: Vec<(String, Expect)> = decimal::GOLDEN
        .iter()
        .map(|(l, e)| (l.to_string(), *e))
        .collect();
    let mid = |b: u64| decimal::vectors(b)[1].clone();
    // The exact decimal of 2^-1075 gives 0; of 3·2^-1075 gives 0x2.
    out.push((mid(0).literal, Expect::Bits(0)));
    out.push((mid(1).literal, Expect::Bits(2)));
    // The exact decimal of 2^1024 − 2^970 overflows; one less in the last
    // digit gives MAX.
    let top = mid(0x7FEF_FFFF_FFFF_FFFF).literal;
    out.push((top.clone(), Expect::Overflow));
    let (digits, exponent) = top.split_once('.').map_or_else(
        || {
            top.split_once('e')
                .map(|(d, e)| (d.to_string(), format!("e{e}")))
                .unwrap()
        },
        |(d, rest)| (d.to_string(), format!(".{rest}")),
    );
    let last = digits.len() - 1;
    let mut lowered = digits.clone().into_bytes();
    lowered[last] -= 1;
    out.push((
        format!("{}{exponent}", String::from_utf8(lowered).unwrap()),
        Expect::Bits(0x7FEF_FFFF_FFFF_FFFF),
    ));
    for (l, e) in &out {
        assert_eq!(rust_float(l), *e, "O1 on golden case {l}");
    }
    out
}

// ---- the tests

macro_rules! parts {
    ($cases:ident: $($name:ident = $k:expr;)*) => {
        $(
            #[test]
            fn $name() {
                let all = $cases();
                let n = check_floats(stringify!($name), &part(&all, $k));
                println!("{}: {n} of {} literals equal", stringify!($name), all.len());
            }
        )*
    };
}

parts! { construction_cases:
    numbers_float_bits_match_construction_vectors_0 = 0;
    numbers_float_bits_match_construction_vectors_1 = 1;
    numbers_float_bits_match_construction_vectors_2 = 2;
    numbers_float_bits_match_construction_vectors_3 = 3;
    numbers_float_bits_match_construction_vectors_4 = 4;
    numbers_float_bits_match_construction_vectors_5 = 5;
}

parts! { rust_cases:
    numbers_float_bits_match_rust_0 = 0;
    numbers_float_bits_match_rust_1 = 1;
    numbers_float_bits_match_rust_2 = 2;
    numbers_float_bits_match_rust_3 = 3;
    numbers_float_bits_match_rust_4 = 4;
    numbers_float_bits_match_rust_5 = 5;
}

/// Plan §12: at least 2 000 construction vectors and 5 000 Rust literals,
/// split over the parts above.
#[test]
fn numbers_float_lists_are_large_enough() {
    let construction = construction_cases().len();
    let rust = rust_cases().len();
    assert!(construction >= 2000, "{construction} construction vectors");
    assert!(rust >= 5000, "{rust} Rust literals");
    println!("{construction} construction vectors, {rust} Rust literals");
}

/// Plan §7.6 (O3) and the required boundary cases.
#[test]
fn numbers_golden_ieee_vectors() {
    let cases = golden_cases();
    let n = check_floats("golden", &cases);
    println!("{n} golden values equal");
}

/// The class of a result in the table of plan §7.2.
fn class(literal: &str, expect: Expect) -> &'static str {
    let zero_digits = literal
        .split(['e', 'E'])
        .next()
        .unwrap()
        .bytes()
        .all(|b| b == b'0' || b == b'.');
    match expect {
        Expect::Overflow => "overflow",
        Expect::Bits(0) if zero_digits => "zero",
        Expect::Bits(0) => "underflow",
        Expect::Bits(1) => "smallest subnormal",
        Expect::Bits(b) if b < 0x0010_0000_0000_0000 => "subnormal",
        Expect::Bits(0x0010_0000_0000_0000) => "transition",
        Expect::Bits(0x7FEF_FFFF_FFFF_FFFF) => "largest finite",
        Expect::Bits(_) => "normal",
    }
}

/// Plan §7.6: the literals the Varde tests run cover every class of §7.2,
/// and both sides of each boundary (from the construction vectors).
#[test]
fn numbers_cover_every_class() {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for (l, e) in construction_cases()
        .iter()
        .chain(&rust_cases())
        .chain(&golden_cases())
    {
        *counts.entry(class(l, *e)).or_default() += 1;
    }
    for wanted in [
        "zero",
        "underflow",
        "smallest subnormal",
        "subnormal",
        "transition",
        "normal",
        "largest finite",
        "overflow",
    ] {
        assert!(
            counts.get(wanted).copied().unwrap_or(0) > 0,
            "no literal in class {wanted}: {counts:?}"
        );
    }
    println!("cases per class: {counts:?}");
}

/// Plan §7.5: integer values, decimal and with every prefix, against the
/// Rust lexer.
#[test]
fn numbers_int_values_match_rust() {
    let mut literals: Vec<String> = [
        "0",
        "1",
        "9223372036854775807",
        "9223372036854775808",
        "9223372036854775809",
        "18446744073709551615",
        "0xFFFFFFFFFFFFFFFF",
        "0xffffffffffffffff",
        "0x0",
        "0b0",
        "0o0",
        "0o1777777777777777777777",
        "0x7fffffffffffffff",
        "0xDeadBeef",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    literals.push(format!("{}1", "0".repeat(100)));
    literals.push(format!("0b{}", "1".repeat(64)));
    let mut state = 0x1A7E_6E25_u64;
    for _ in 0..300 {
        let v = (next(&mut state) << 11) | (next(&mut state) % 2048);
        let shift = next(&mut state) % 64;
        let v = v >> shift;
        literals.push(v.to_string());
        literals.push(format!("0x{v:x}"));
        literals.push(format!("0b{v:b}"));
        literals.push(format!("0o{v:o}"));
    }
    let mut main = String::from("// SPDX-License-Identifier: LicenseRef-VTL-1.0\nfn main() {\n");
    for (i, l) in literals.iter().enumerate() {
        main.push_str(&format!(
            "    print(\"{i} \\(int_value({}))\")\n",
            varde_string(l)
        ));
    }
    main.push_str("}\n");
    let actual = varde_driver::run("ints", &main, FUEL);
    let expected: String = literals
        .iter()
        .enumerate()
        .map(|(i, l)| format!("{i} {}\n", rust_int(l)))
        .collect();
    assert_eq!(actual, expected);
    println!("{} integer literals equal", literals.len());
}

const LIMB: u64 = 1 << 24;

/// `b · q + r` in base 2^24 (least significant limb first, no leading
/// zero limbs), computed in Rust with `u128`.
fn mul_add(b: &[u64], q: u64, r: &[u64]) -> Vec<u64> {
    let mut out = Vec::new();
    let mut carry: u128 = 0;
    for i in 0..b.len().max(r.len()) {
        let v = u128::from(*b.get(i).unwrap_or(&0)) * u128::from(q)
            + u128::from(*r.get(i).unwrap_or(&0))
            + carry;
        out.push((v % u128::from(LIMB)) as u64);
        carry = v / u128::from(LIMB);
    }
    while carry > 0 {
        out.push((carry % u128::from(LIMB)) as u64);
        carry /= u128::from(LIMB);
    }
    while out.last() == Some(&0) {
        out.pop();
    }
    out
}

fn limbs(v: &[u64]) -> String {
    let parts: Vec<String> = v.iter().map(u64::to_string).collect();
    format!("[{}]", parts.join(", "))
}

/// The long division in `numbers.varde` (Knuth's algorithm D) gives the
/// exact quotient and whether the remainder is zero. The inputs are built
/// as a = b·q + r with r < b, so the answer is known without dividing. The
/// first case needs the rare add-back step: the divisor is 2^71 + 1 and
/// the dividend 2^72, so the estimated quotient limb 2 is one too large
/// after the top-limb test, and only the lowest limb shows it.
#[test]
fn numbers_nat_divide_is_exact() {
    let half = LIMB / 2;
    let mut cases: Vec<(Vec<u64>, Vec<u64>, u64, bool)> = vec![
        (vec![0, 0, 0, 1], vec![1, 0, half], 1, true),
        (vec![0, 0, 0, 0, 1], vec![0, 1, 0, half], 1, true),
        (vec![1, 0, 0, 1], vec![1, 0, half], 1, true),
    ];
    let mut state = 0x0D1F_1DE5_u64;
    let pick = |state: &mut u64| -> u64 {
        match next(state) % 8 {
            0 => 0,
            1 => 1,
            2 => half - 1,
            3 => half,
            4 => LIMB - 2,
            5 => LIMB - 1,
            _ => next(state) % LIMB,
        }
    };
    for _ in 0..400 {
        let n = 1 + (next(&mut state) % 6) as usize;
        let mut b: Vec<u64> = (0..n).map(|_| pick(&mut state)).collect();
        if b[n - 1] == 0 {
            b[n - 1] = 1 + next(&mut state) % (LIMB - 1);
        }
        let q = match next(&mut state) % 4 {
            0 => next(&mut state) % 4,
            1 => next(&mut state) % LIMB,
            _ => next(&mut state) >> 8,
        };
        let r: Vec<u64> = match next(&mut state) % 3 {
            0 => Vec::new(),
            1 => {
                let mut r: Vec<u64> = (0..n - 1).map(|_| pick(&mut state)).collect();
                while r.last() == Some(&0) {
                    r.pop();
                }
                r
            }
            _ => {
                // b − 1
                let mut r = b.clone();
                let mut i = 0;
                while r[i] == 0 {
                    r[i] = LIMB - 1;
                    i += 1;
                }
                r[i] -= 1;
                while r.last() == Some(&0) {
                    r.pop();
                }
                r
            }
        };
        let a = mul_add(&b, q, &r);
        cases.push((a, b, q, !r.is_empty()));
    }
    // The fixed cases fit in u128: check their expected answers directly.
    let wide = |v: &[u64]| {
        v.iter()
            .rev()
            .fold(0u128, |acc, l| acc * u128::from(LIMB) + u128::from(*l))
    };
    for (a, b, q, rest) in &cases[..3] {
        let (a, b) = (wide(a), wide(b));
        assert_eq!(a / b, u128::from(*q));
        assert_eq!(a % b != 0, *rest);
    }
    let mut main = String::from("// SPDX-License-Identifier: LicenseRef-VTL-1.0\nfn main() {\n");
    for (i, (a, b, _, _)) in cases.iter().enumerate() {
        main.push_str(&format!(
            "    let (q{i}, r{i}) = nat_divide({}, {})\n    print(\"{i} \\(q{i}) \\(r{i})\")\n",
            limbs(a),
            limbs(b)
        ));
    }
    main.push_str("}\n");
    let actual = varde_driver::run("divide", &main, FUEL);
    let expected: String = cases
        .iter()
        .enumerate()
        .map(|(i, (_, _, q, rest))| format!("{i} {q} {rest}\n"))
        .collect();
    assert_eq!(actual, expected);
    println!(
        "{} divisions exact, including the add-back case",
        cases.len()
    );
}

/// Plan §12 (D88): the number code does not use `Float`. Comments are
/// removed first; the word may not appear in the code.
#[test]
fn numbers_use_no_float() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../compiler");
    let mut checked = Vec::new();
    for name in [
        "numbers.varde",
        "parse.varde",
        "parser_core.varde",
        "parser_expr.varde",
        "parser_item.varde",
    ] {
        let Ok(text) = std::fs::read_to_string(dir.join(name)) else {
            continue;
        };
        for (n, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap();
            let uses = code
                .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .any(|word| word == "Float");
            assert!(!uses, "{name}:{} uses Float: {line}", n + 1);
        }
        checked.push(name);
    }
    assert_eq!(checked.len(), 5, "a parser file is missing: {checked:?}");
    println!("no Float in {checked:?}");
}

// ---- the lexer with values (plan §7.4, D96)

/// Corpus groups whose lexer check runs in `just check`; the rest of the
/// corpus runs in `just parser-slow` (plan §13, D98).
const FAST_GROUPS: &[&str] = &["tests/parse/err", "synthetic"];

/// Sources for the lexer test: the full corpus, number files built from
/// the oracle lists (every fifth literal), and the error-limit cases of
/// D96. Each source is `(name, text, fast)`: `fast` sources run in
/// `just check`, the others in `just parser-slow`.
fn lexer_sources() -> Vec<(String, String, bool)> {
    let mut out: Vec<(String, String, bool)> = corpus::full()
        .into_iter()
        .map(|s| {
            let fast = FAST_GROUPS.contains(&s.group);
            (s.name, s.text, fast)
        })
        .collect();
    let mut literals: Vec<String> = golden_cases().into_iter().map(|(l, _)| l).collect();
    literals.extend(construction_cases().into_iter().step_by(5).map(|(l, _)| l));
    literals.extend(rust_cases().into_iter().step_by(5).map(|(l, _)| l));
    for (k, chunk) in literals.chunks(60).enumerate() {
        // Every fifth number file (from the first, which holds the golden
        // values) runs in `just check`; the others in `just parser-slow`.
        out.push((format!("numbers/{k}"), chunk.join("\n"), k % 5 == 0));
    }
    let unknown = |n: usize| "§ ".repeat(n);
    for (name, text) in [
        // 50 errors, then E0006 as the 51st: Rust stops right after it.
        ("limit/e0006_is_51st", format!("{}1e999 § x", unknown(50))),
        ("limit/e0006_is_50th", format!("{}1e999 § § x", unknown(49))),
        (
            "limit/e0006_twice",
            format!("{}1e999 1e999 § y", unknown(49)),
        ),
        ("limit/e0006_is_52nd", format!("{}1e999 § z", unknown(51))),
        (
            "limit/no_e0006_in_interpolation",
            "let a = \"\\(1e999)\" 1e999".to_string(),
        ),
        (
            "limit/letter_before_value",
            "1e999abc 1.5e400 2e-999".to_string(),
        ),
    ] {
        out.push((name.to_string(), text, true));
    }
    out
}

/// Part `k` of the fast or the slow sources.
fn check_lexer_part(k: usize, fast: bool) {
    let selected: Vec<(String, String)> = lexer_sources()
        .into_iter()
        .filter(|(_, _, f)| *f == fast)
        .map(|(n, t, _)| (n, t))
        .collect();
    let sources = part(&selected, k);
    let mut main = String::from(lex_dump::VALUE_DRIVER);
    main.push_str("fn main() {\n");
    for (name, text) in &sources {
        main.push_str(&format!(
            "    print(\"--- {}\")\n    verdi_dump(lex_values({}))\n",
            name.replace('"', ""),
            lex_dump::source_literal(text)
        ));
    }
    main.push_str("}\n");
    let actual = varde_driver::run(&format!("lexer{k}"), &main, FUEL);
    let mut expected = String::new();
    for (name, text) in &sources {
        expected.push_str(&format!("--- {}\n", name.replace('"', "")));
        expected.push_str(&lex_dump::rust_value_dump(text));
    }
    if actual != expected {
        let (a, e): (Vec<&str>, Vec<&str>) = (actual.lines().collect(), expected.lines().collect());
        let i = (0..a.len().max(e.len()))
            .find(|&i| a.get(i) != e.get(i))
            .unwrap();
        let name = e[..=i.min(e.len() - 1)]
            .iter()
            .rev()
            .find(|l| l.starts_with("--- "))
            .copied()
            .unwrap_or("?");
        panic!(
            "lexer part {k}: first difference in {name}, line {}\n  Varde: {}\n  Rust:  {}",
            i + 1,
            a.get(i).unwrap_or(&"<missing>"),
            e.get(i).unwrap_or(&"<missing>")
        );
    }
    println!("lexer part {k}: {} sources equal", sources.len());
}

macro_rules! lexer_parts {
    ($($name:ident = $k:expr;)*) => {
        $(
            /// `lexer_with_number_pass_matches_rust_lex_all`, one part of
            /// the fixed subset that runs in `just check` (D98).
            #[test]
            fn $name() {
                check_lexer_part($k, true);
            }
        )*
    };
}

macro_rules! slow_lexer_parts {
    ($($name:ident = $k:expr;)*) => {
        $(
            /// `lexer_with_number_pass_matches_rust_lex_all`, one part of
            /// the rest of the corpus (D98).
            #[test]
            #[ignore = "rest of the corpus: run by `just parser-slow` (in `just ci`)"]
            fn $name() {
                check_lexer_part($k, false);
            }
        )*
    };
}

lexer_parts! {
    lexer_with_number_pass_matches_rust_lex_all_0 = 0;
    lexer_with_number_pass_matches_rust_lex_all_1 = 1;
    lexer_with_number_pass_matches_rust_lex_all_2 = 2;
    lexer_with_number_pass_matches_rust_lex_all_3 = 3;
    lexer_with_number_pass_matches_rust_lex_all_4 = 4;
    lexer_with_number_pass_matches_rust_lex_all_5 = 5;
}

slow_lexer_parts! {
    lexer_with_number_pass_matches_rust_lex_all_rest_0 = 0;
    lexer_with_number_pass_matches_rust_lex_all_rest_1 = 1;
    lexer_with_number_pass_matches_rust_lex_all_rest_2 = 2;
    lexer_with_number_pass_matches_rust_lex_all_rest_3 = 3;
    lexer_with_number_pass_matches_rust_lex_all_rest_4 = 4;
    lexer_with_number_pass_matches_rust_lex_all_rest_5 = 5;
}

/// D98: the fast subset and the rest together are every lexer source,
/// and the fast subset holds every error file, synthetic source and
/// error-limit case, and every fifth number file.
#[test]
fn lexer_sources_are_split_without_loss() {
    let all = lexer_sources();
    let fast = all.iter().filter(|(_, _, f)| *f).count();
    let slow = all.len() - fast;
    let corpus = corpus::full();
    let err = corpus
        .iter()
        .filter(|s| s.group == "tests/parse/err")
        .count();
    let synthetic = corpus.iter().filter(|s| s.group == "synthetic").count();
    let numbers = all
        .iter()
        .filter(|(n, _, _)| n.starts_with("numbers/"))
        .count();
    let fast_numbers = all
        .iter()
        .filter(|(n, _, f)| n.starts_with("numbers/") && *f)
        .count();
    let limit = all
        .iter()
        .filter(|(n, _, f)| n.starts_with("limit/") && *f)
        .count();
    assert_eq!(fast, err + synthetic + fast_numbers + limit);
    assert_eq!(
        slow,
        corpus.len() - err - synthetic + numbers - fast_numbers
    );
    assert_eq!(fast_numbers, numbers.div_ceil(5));
    assert!(err >= 75 && synthetic >= 4 && numbers > 0 && limit == 6);
    println!(
        "{} lexer sources: {fast} in just check ({err} err, {synthetic} synthetic, {fast_numbers} of {numbers} number files, {limit} limit), {slow} in just parser-slow",
        all.len()
    );
}

/// D96: the error-limit cases differ from what a pass after the lexer would
/// give, so they really test that E0006 counts inside the lexer loop. The
/// Rust lexer stops after 51 errors in the first case; a lexer that did not
/// count E0006 would have found one more.
#[test]
fn lexer_error_limit_counts_e0006() {
    let src = format!("{}1e999 § x", "§ ".repeat(50));
    let (_, errors) = varde_syntax::lex_all(&src);
    assert_eq!(errors.len(), 51);
    assert_eq!(errors[50].code(), "E0006");
    let without = format!("{}1.0 § x", "§ ".repeat(50));
    let (_, errors) = varde_syntax::lex_all(&without);
    assert_eq!(errors.len(), 51, "the last § is the 51st error here");
    assert_ne!(errors[50].code(), "E0006");
    let (lexed, _) = varde_syntax::lex_all(&src);
    let last = &lexed.tokens[lexed.tokens.len() - 2];
    assert!(matches!(last.kind, TokenKind::Error));
    println!("Rust stops after the 51st error (E0006); without it, the next § is the 51st");
}

// ---- large volume (plan §13: `just parser-slow`, part of `just ci`)

/// Number of parts of the large volume, and literals in each.
const LARGE_PARTS: usize = 10;
const LARGE_PER_PART: usize = 10_000;

/// Part `k` of the large volume: shortest spellings of random finite values
/// and random digit strings (up to 40 digits, exponents ±400), with the Rust
/// lexer as the oracle.
fn large_cases(k: usize) -> Vec<(String, Expect)> {
    let mut state = 0x00B1_6B0B_u64 ^ (k as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mut out = Vec::with_capacity(LARGE_PER_PART);
    for i in 0..LARGE_PER_PART {
        let literal = if i % 2 == 0 {
            format!("{:e}", f64::from_bits(decimal::random_finite(&mut state)))
        } else {
            let int_len = 1 + (next(&mut state) % 20) as usize;
            let frac_len = (next(&mut state) % 20) as usize;
            let mut lit = digits(&mut state, int_len);
            if frac_len > 0 {
                lit.push('.');
                lit.push_str(&digits(&mut state, frac_len));
            }
            if frac_len == 0 || !next(&mut state).is_multiple_of(4) {
                lit.push_str(&format!("e{}", (next(&mut state) % 800) as i64 - 400));
            }
            lit
        };
        let expect = rust_float(&literal);
        out.push((literal, expect));
    }
    out
}

macro_rules! large_parts {
    ($($name:ident = $k:expr;)*) => {
        $(
            /// Plan §13: 100 000 random literals in all, against the Rust lexer.
            #[test]
            #[ignore = "large volume: run by `just parser-slow` (in `just ci`)"]
            fn $name() {
                let n = check_floats(stringify!($name), &large_cases($k));
                println!("{}: {n} literals equal", stringify!($name));
            }
        )*
    };
}

large_parts! {
    numbers_float_bits_large_volume_0 = 0;
    numbers_float_bits_large_volume_1 = 1;
    numbers_float_bits_large_volume_2 = 2;
    numbers_float_bits_large_volume_3 = 3;
    numbers_float_bits_large_volume_4 = 4;
    numbers_float_bits_large_volume_5 = 5;
    numbers_float_bits_large_volume_6 = 6;
    numbers_float_bits_large_volume_7 = 7;
    numbers_float_bits_large_volume_8 = 8;
    numbers_float_bits_large_volume_9 = 9;
}

// The large volume adds up to at least 100 000 literals (plan §13).
const _: () = assert!(LARGE_PARTS * LARGE_PER_PART >= 100_000);
