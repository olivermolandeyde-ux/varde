// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V10.3.2: number values (plan v10.3 §7 and §12, D88).
//!
//! This file holds the Rust-side checks: the oracles agree with each other
//! (O1 = O2 = O3, which validates them before the Varde side is compared
//! against them), and the Rust lexer reports its errors sorted by start
//! (S8, which the E0006 pass relies on).

#[allow(dead_code)] // the tests use a subset of the corpus helpers.
#[path = "support/corpus.rs"]
mod corpus;
#[allow(dead_code)] // `Expect::text` is for the Varde driver (next step).
#[path = "support/decimal.rs"]
mod decimal;

use std::collections::BTreeMap;

use decimal::{Expect, Kind};

/// Number of random patterns added to the fixed boundary patterns.
const RANDOM_PATTERNS: usize = 600;

fn constructed() -> Vec<decimal::Vector> {
    let mut patterns = decimal::boundary_patterns();
    let mut state = 0x05EE_D0FF_10A7_u64;
    for _ in 0..RANDOM_PATTERNS {
        patterns.push(decimal::random_finite(&mut state));
    }
    patterns.into_iter().flat_map(decimal::vectors).collect()
}

/// Plan §7.6: the construction oracle (O2) and the Rust standard library
/// (O1) give the same result on every constructed vector, including the
/// midpoints (ties to even) and the overflow at 2^1024 − 2^970 (S9).
#[test]
fn decimal_oracle_matches_rust_std() {
    let vectors = constructed();
    let mut per_kind: BTreeMap<String, usize> = BTreeMap::new();
    let mut overflow = 0;
    let mut longest = 0;
    for v in &vectors {
        let rust = decimal::rust_std(&v.literal);
        assert_eq!(
            rust, v.expect,
            "O1 and O2 disagree on {:?} of {:#018x}: {}",
            v.kind, v.base, v.literal
        );
        *per_kind.entry(format!("{:?}", v.kind)).or_default() += 1;
        overflow += usize::from(v.expect == Expect::Overflow);
        longest = longest.max(v.literal.len());
    }
    assert!(vectors.len() >= 2000, "only {} vectors", vectors.len());
    assert_eq!(overflow, 2, "the midpoint and above it at MAX overflow");
    // The midpoint between +0 and the smallest subnormal is 2^-1075: a tie
    // that rounds to +0.
    let zero_mid = vectors
        .iter()
        .find(|v| v.base == 0 && v.kind == Kind::Midpoint)
        .unwrap();
    assert_eq!(zero_mid.expect, Expect::Bits(0));
    println!(
        "{} vectors agree (O1 = O2): {per_kind:?}, {overflow} overflow, longest literal {longest} bytes",
        vectors.len()
    );
}

/// Plan §7.6: the defined values (O3) agree with the Rust standard library
/// (O1), and every O3 pattern that O2 can build gives the same literal
/// value through O2.
#[test]
fn golden_values_match_both_oracles() {
    for (literal, expect) in decimal::GOLDEN {
        assert_eq!(decimal::rust_std(literal), *expect, "O1 on {literal}");
        if let Expect::Bits(b) = expect {
            let exact = &decimal::vectors(*b)[0];
            assert_eq!(exact.expect, *expect);
            assert_eq!(
                decimal::rust_std(&exact.literal),
                *expect,
                "O1 on the O2 literal of {b:#018x}"
            );
        }
    }
    println!(
        "{} golden values agree (O1 = O3 = O2)",
        decimal::GOLDEN.len()
    );
}

/// S8 (plan §7.4): the Rust lexer's error list is sorted by start, on the
/// corpus and on every prefix of each source cut at 40 points. The E0006
/// pass inserts its errors by start and relies on this order.
#[test]
fn rust_lexer_errors_are_sorted_by_start() {
    let mut lists = 0;
    let mut errors = 0;
    for source in corpus::full() {
        let text = &source.text;
        let mut cuts: Vec<usize> = (0..=40).map(|k| text.len() * k / 40).collect();
        cuts.dedup();
        for cut in cuts {
            let Some(prefix) = text.get(..cut) else {
                continue;
            };
            let (_, found) = varde_syntax::lex_all(prefix);
            let starts: Vec<usize> = found.iter().map(|d| d.span.start).collect();
            assert!(
                starts.windows(2).all(|w| w[0] <= w[1]),
                "{} cut at {cut}: lexer errors not sorted by start: {starts:?}",
                source.name
            );
            lists += 1;
            errors += found.len();
        }
    }
    assert!(errors > 0, "the corpus has lexer errors to order");
    println!("{lists} lexer runs, {errors} errors, all sorted by start");
}
