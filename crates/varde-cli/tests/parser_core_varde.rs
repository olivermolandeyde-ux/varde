// SPDX-License-Identifier: Apache-2.0
//! V10.3.3: the parser core in Varde against Rust (plan v10.3 §12).
//!
//! `lex_range` (D90) is compared with Rust's public `lex_range` on every
//! interpolation in the corpus (also nested ones), on token-boundary
//! ranges of corpus files and on synthetic cases: the first error alone,
//! or every token, comment and span.

#[allow(dead_code)] // the tests use a subset of the corpus helpers.
#[path = "support/corpus.rs"]
mod corpus;
#[path = "support/lex_dump.rs"]
mod lex_dump;
#[path = "support/varde_driver.rs"]
mod varde_driver;

use varde_syntax::{Span, StrPiece, TokenKind};

/// Fuel for one driver run: a test budget, not a limit of the code tested.
const FUEL: u64 = 100_000_000_000;

/// Number of parallel parts.
const PARTS: usize = 4;

/// One `lex_range` call: a source, a byte range and the file's mode.
#[derive(Clone)]
struct RangeCase {
    name: String,
    source: String,
    start: usize,
    end: usize,
    norwegian: bool,
}

/// The interpolation spans of the string tokens of `tokens`.
fn interpolations(tokens: &[varde_syntax::Token]) -> Vec<Span> {
    let mut out = Vec::new();
    for t in tokens {
        if let TokenKind::Str(parts) = &t.kind {
            for p in parts {
                if let StrPiece::Interp(span) = p {
                    out.push(*span);
                }
            }
        }
    }
    out
}

/// Every interpolation of `source`, nested ones included (Rust lexes them
/// with `lex_range`, and their own strings may hold interpolations).
fn all_interpolations(name: &str, source: &str, out: &mut Vec<RangeCase>) {
    let (lexed, _) = varde_syntax::lex_all(source);
    let norwegian = lexed.norwegian;
    let mut todo = interpolations(&lexed.tokens);
    while let Some(span) = todo.pop() {
        if let Ok(inner) = varde_syntax::lex_range(source, span, norwegian) {
            todo.extend(interpolations(&inner.tokens));
        }
        out.push(RangeCase {
            name: format!("{name}@{}..{}", span.start, span.end),
            source: source.to_string(),
            start: span.start,
            end: span.end,
            norwegian,
        });
    }
}

const SYNTHETIC: &[(&str, &str)] = &[
    ("float_overflow", "let a = \"x \\(1e999) y\""),
    ("float_ok", "let a = \"\\(1.5e3 + 0x1f + 2_000)\""),
    ("unknown_char", "let a = \"\\(§)\""),
    ("block_comment", "let a = \"\\(a /* c */ + b)\""),
    (
        "nested",
        "let a = \"\\(\"inner \\(deep + \"\\(x)\") z\" + y)\"",
    ),
    (
        "norwegian",
        "#språk norsk\nla a = \"\\(hvis x { 1 } ellers { 2 })\"",
    ),
    ("multibyte", "let a = \"\\(名 + \"æøå\" + 😀)\""),
    ("empty", "let a = \"\\()\""),
    ("letter_after_number", "let a = \"\\(12abc)\""),
];

fn cases() -> Vec<RangeCase> {
    let mut out = Vec::new();
    for source in corpus::full() {
        all_interpolations(&source.name, &source.text, &mut out);
    }
    for (name, text) in SYNTHETIC {
        all_interpolations(&format!("synthetic/{name}"), text, &mut out);
    }
    // Token-boundary ranges of corpus files: from a token start to a later
    // token end, in both modes, with the start of the file once per file.
    let mut state = 0x7A57_0FF5_u64;
    let mut next = || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) as usize
    };
    for source in corpus::full().into_iter().step_by(10) {
        let (lexed, _) = varde_syntax::lex_all(&source.text);
        let tokens: Vec<&varde_syntax::Token> = lexed
            .tokens
            .iter()
            .filter(|t| !matches!(t.kind, TokenKind::Eof))
            .collect();
        if tokens.is_empty() {
            continue;
        }
        for k in 0..4 {
            let i = next() % tokens.len();
            let j = i + next() % (tokens.len() - i).min(40);
            let start = if k == 0 { 0 } else { tokens[i].span.start };
            out.push(RangeCase {
                name: format!("{}#range{k}", source.name),
                source: source.text.clone(),
                start,
                end: tokens[j].span.end,
                norwegian: k % 2 == 1,
            });
        }
    }
    // A byte order mark is skipped only at the start of the file.
    let bom = "\u{feff}let a = 1";
    for (start, name) in [
        (0, "bom_at_start"),
        (3, "after_bom"),
        (7, "later_in_bom_file"),
    ] {
        out.push(RangeCase {
            name: format!("synthetic/{name}"),
            source: bom.to_string(),
            start,
            end: bom.len(),
            norwegian: false,
        });
    }
    // A line comment cannot sit inside a one-line interpolation, so a range
    // that ends in a line comment (and one that ends inside it) is direct.
    let comment = "let a = 1 // tail\nlet b = 2";
    for (end, name) in [(17, "line_comment_end"), (13, "inside_line_comment")] {
        out.push(RangeCase {
            name: format!("synthetic/{name}"),
            source: comment.to_string(),
            start: 4,
            end,
            norwegian: false,
        });
    }
    // A language directive needs its own line, so it is tested directly:
    // from the start of the file and from a later line.
    let directive = "x\n#språk norsk\nla a = hvis";
    for (start, name) in [(0, "directive_from_start"), (2, "directive_inside")] {
        out.push(RangeCase {
            name: format!("synthetic/{name}"),
            source: directive.to_string(),
            start,
            end: directive.len(),
            norwegian: false,
        });
    }
    // The outer scanner pairs the quotes of an interpolation, so a string
    // that ends early inside one makes the outer string end early too; the
    // error of `lex_range` itself is tested on a direct range.
    let open = "x \"abc \\(d)";
    out.push(RangeCase {
        name: "synthetic/unterminated_string".to_string(),
        source: open.to_string(),
        start: 2,
        end: open.len(),
        norwegian: false,
    });
    let inner_bom = "x\u{feff}y";
    out.push(RangeCase {
        name: "synthetic/bom_not_at_start".to_string(),
        source: inner_bom.to_string(),
        start: 1,
        end: inner_bom.len(),
        norwegian: false,
    });
    out
}

fn check_part(k: usize) {
    let all = cases();
    let part: Vec<&RangeCase> = all
        .iter()
        .enumerate()
        .filter(|(i, _)| i % PARTS == k)
        .map(|(_, c)| c)
        .collect();
    // Each distinct source is one Varde string constant.
    let mut sources: Vec<&str> = Vec::new();
    let mut main = String::from(lex_dump::VALUE_DRIVER);
    main.push_str("fn main() {\n");
    let mut expected = String::new();
    for case in &part {
        let index = match sources.iter().position(|s| *s == case.source) {
            Some(i) => i,
            None => {
                main.push_str(&format!(
                    "    let kilde{} = {}\n",
                    sources.len(),
                    lex_dump::source_literal(&case.source)
                ));
                sources.push(&case.source);
                sources.len() - 1
            }
        };
        let label = case.name.replace(['"', '\\'], "");
        main.push_str(&format!(
            "    print(\"--- {label}\")\n    range_dump(lex_range(kilde{index}, {}, {}, {}))\n",
            case.start, case.end, case.norwegian
        ));
        expected.push_str(&format!("--- {label}\n"));
        expected.push_str(&lex_dump::rust_range_dump(
            &case.source,
            case.start,
            case.end,
            case.norwegian,
        ));
    }
    main.push_str("}\n");
    let actual = varde_driver::run(&format!("lex_range{k}"), &main, FUEL);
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
            "lex_range part {k}: first difference in {name}, line {}\n  Varde: {}\n  Rust:  {}",
            i + 1,
            a.get(i).unwrap_or(&"<missing>"),
            e.get(i).unwrap_or(&"<missing>")
        );
    }
    println!(
        "lex_range part {k}: {} ranges equal ({} sources)",
        part.len(),
        sources.len()
    );
}

macro_rules! parts {
    ($($name:ident = $k:expr;)*) => {
        $(
            /// `lex_range_matches_rust`, one part.
            #[test]
            fn $name() {
                check_part($k);
            }
        )*
    };
}

parts! {
    lex_range_matches_rust_0 = 0;
    lex_range_matches_rust_1 = 1;
    lex_range_matches_rust_2 = 2;
    lex_range_matches_rust_3 = 3;
}

/// The cases cover what plan §12 asks for: interpolations from the corpus
/// (nested ones too), every synthetic case, errors and successes.
#[test]
fn lex_range_cases_cover_the_plan() {
    let all = cases();
    let nested = all
        .iter()
        .filter(|c| {
            let (lexed, _) = varde_syntax::lex_all(&c.source);
            !interpolations(&lexed.tokens)
                .iter()
                .any(|s| s.start == c.start && s.end == c.end)
                && c.name.contains('@')
        })
        .count();
    let errors = all
        .iter()
        .filter(|c| {
            varde_syntax::lex_range(
                &c.source,
                Span {
                    start: c.start,
                    end: c.end,
                },
                c.norwegian,
            )
            .is_err()
        })
        .count();
    for (name, _) in SYNTHETIC {
        assert!(
            all.iter()
                .any(|c| c.name.starts_with(&format!("synthetic/{name}@"))),
            "no range from synthetic/{name}"
        );
    }
    assert!(nested > 0, "no nested interpolation");
    assert!(errors > 0 && errors < all.len());
    println!(
        "{} ranges: {nested} nested interpolations, {errors} with an error",
        all.len()
    );
}
