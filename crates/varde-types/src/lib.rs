// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! Semantic checks for Varde: name resolution, types, capabilities,
//! blocking and exhaustiveness (docs/spec.md).

pub mod body;
mod check;
pub mod env;
mod exhaust;
mod expr;
pub mod ty;

pub use check::{Checked, USER, check_program, self_type, std_file};

/// How far `candidate` is from `word`, if it is close enough to suggest.
/// The length check comes first, so a very long misspelled name costs
/// nothing (the fuzzer found 40 000-character names).
pub(crate) fn near(word: &str, candidate: &str) -> Option<usize> {
    let (a, b) = (word.chars().count(), candidate.chars().count());
    let limit = (a / 3).max(1);
    if a < 3 || a.abs_diff(b) > limit {
        return None;
    }
    let d = varde_syntax::edit_distance(word, candidate);
    (d > 0 && d <= limit).then_some(d)
}
