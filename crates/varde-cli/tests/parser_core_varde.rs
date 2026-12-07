// SPDX-License-Identifier: LicenseRef-VTL-1.0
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

// ---------------------------------------------------------------------------
// The diagnostic catalogue (plan §6): every code Varde shares with Rust's
// `varde_syntax::messages`, the 33 phrases of E0100, and finished messages
// with their arguments, in both languages.

/// Rust's source of the catalogue: the phrase table of E0100 is private,
/// so it is read from the file and then checked against `lookup`.
const MESSAGES_RS: &str = include_str!("../../varde-syntax/src/messages.rs");

/// The codes Varde shares with Rust: the lexer's and the parser's.
fn shared_code(code: &str) -> bool {
    let n: u32 = code[1..].parse().unwrap();
    (1..=14).contains(&n) || (100..=128).contains(&n)
}

fn rust_entries() -> Vec<(&'static str, &'static str, &'static str)> {
    varde_syntax::messages::catalogue()
        .filter(|(c, _, _)| shared_code(c))
        .collect()
}

/// The string literals of a Rust source fragment, unescaped (the table
/// only uses `\\` and `\"`).
fn rust_literals(fragment: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = fragment.chars();
    while let Some(c) = chars.next() {
        if c != '"' {
            continue;
        }
        let mut s = String::new();
        while let Some(c) = chars.next() {
            match c {
                '"' => break,
                '\\' => s.push(chars.next().unwrap()),
                c => s.push(c),
            }
        }
        out.push(s);
    }
    out
}

/// The E0100 phrases, read from `messages.rs` and proved with `lookup`.
fn rust_phrases() -> Vec<(String, String)> {
    let start = MESSAGES_RS.find("const PHRASES").unwrap();
    let end = start + MESSAGES_RS[start..].find("];").unwrap();
    let lits = rust_literals(&MESSAGES_RS[start..end]);
    assert_eq!(lits.len() % 2, 0);
    let phrases: Vec<(String, String)> = lits
        .chunks(2)
        .map(|p| (p[0].clone(), p[1].clone()))
        .collect();
    for (en, no) in &phrases {
        let e = varde_syntax::messages::lookup(&format!("expected {en}"));
        assert!(e.complete, "{en}");
        assert_eq!(e.norwegian, format!("forventet {no}"), "{en}");
    }
    phrases
}

/// `template` with each `{}` replaced by the next argument (empty when
/// missing), as the parser's `format!` calls produce them.
fn rust_fill(template: &str, args: &[&str]) -> String {
    let mut out = String::new();
    for (i, part) in template.split("{}").enumerate() {
        if i > 0 {
            out.push_str(args.get(i - 1).copied().unwrap_or(""));
        }
        out.push_str(part);
    }
    out
}

fn hex(text: &str) -> String {
    text.bytes().map(|b| format!("{b:02x}")).collect()
}

/// Finished messages: each code without and with arguments, every phrase,
/// quoted symbols, a phrase that does not translate, and non-ASCII text.
fn message_cases(phrases: &[(String, String)]) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for (code, english, _) in rust_entries() {
        let n = english.matches("{}").count();
        out.push((code.to_string(), vec![]));
        let args: Vec<String> = ["æøå", "😀 e\u{301}", "let"]
            .iter()
            .cycle()
            .take(n.max(1))
            .map(|s| s.to_string())
            .collect();
        out.push((code.to_string(), args));
    }
    for (en, _) in phrases {
        out.push(("E0100".to_string(), vec![en.clone()]));
    }
    for arg in [
        "')'",
        "',' or ')'",
        "',' or ']' or '}'",
        "'a'",
        "''",
        "')' or ']",
        "a banana",
        "a type or ')'",
        "",
        "' or '",
        "'' or ')'",
    ] {
        out.push(("E0100".to_string(), vec![arg.to_string()]));
    }
    out.push((
        "E0123".to_string(),
        vec!["funksjon".to_string(), "funksjonen".to_string()],
    ));
    out.push(("E0122".to_string(), vec!["hvis".to_string()]));
    // Only E0100 translates its part.
    out.push(("E0122".to_string(), vec!["a type".to_string()]));
    out.push(("E0001".to_string(), vec!["{}".to_string()]));
    out
}

#[test]
fn diagnostic_catalogue_matches_rust_catalogue() {
    let entries = rust_entries();
    let phrases = rust_phrases();
    let parser_codes: Vec<&str> = entries
        .iter()
        .map(|(c, _, _)| *c)
        .filter(|c| c.starts_with("E01"))
        .collect();
    assert_eq!(entries.len(), 43, "14 lexer codes and 29 parser codes");
    assert_eq!(parser_codes.len(), 29);
    for n in 100..=128 {
        assert!(parser_codes.contains(&format!("E0{n}").as_str()), "E0{n}");
    }
    assert_eq!(phrases.len(), 33);

    let cases = message_cases(&phrases);
    let mut main = String::from(
        "// SPDX-License-Identifier: LicenseRef-VTL-1.0\nfn main() {\n    for e in catalogue() {\n        print(\"C|\\(e.code)|\\(hex(e.english))|\\(hex(e.norwegian))\")\n    }\n    for p in expected_phrases() {\n        print(\"P|\\(hex(p.english))|\\(hex(p.norwegian))\")\n    }\n",
    );
    let mut expected = String::new();
    for (code, en, no) in &entries {
        expected.push_str(&format!("C|{code}|{}|{}\n", hex(en), hex(no)));
    }
    for (en, no) in &phrases {
        expected.push_str(&format!("P|{}|{}\n", hex(en), hex(no)));
    }
    let mut captured = 0;
    for (code, args) in &cases {
        let list: Vec<String> = args.iter().map(|a| lex_dump::source_literal(a)).collect();
        main.push_str(&format!(
            "    print(\"M|{code}|\\(hex(message_text(\"{code}\", \"en\", [{0}])))|\\(hex(message_text(\"{code}\", \"no\", [{0}])))\")\n",
            list.join(", ")
        ));
        let template = entries.iter().find(|(c, _, _)| c == code).unwrap().1;
        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let english = rust_fill(template, &arg_refs);
        let entry = varde_syntax::messages::lookup(&english);
        // A more specific entry may claim the message (E0100 with "a type"
        // reads as E0110); the Norwegian text is the same, and the parser
        // stores the code Rust's lookup gives.
        if entry.code != code.as_str() {
            assert_eq!(code, "E0100", "{english} is {}", entry.code);
            captured += 1;
        }
        expected.push_str(&format!(
            "M|{code}|{}|{}\n",
            hex(&english),
            hex(&entry.norwegian)
        ));
    }
    main.push_str("}\n");
    let actual = varde_driver::run("catalogue", &main, FUEL);
    if actual != expected {
        let a: Vec<&str> = actual.lines().collect();
        let e: Vec<&str> = expected.lines().collect();
        let i = (0..a.len().max(e.len()))
            .find(|&i| a.get(i) != e.get(i))
            .unwrap();
        panic!(
            "catalogue: first difference at line {}\n  Varde: {}\n  Rust:  {}",
            i + 1,
            a.get(i).unwrap_or(&"<missing>"),
            e.get(i).unwrap_or(&"<missing>")
        );
    }
    println!(
        "{} codes, {} phrases and {} messages equal ({captured} E0100 messages read as a more specific code)",
        entries.len(),
        phrases.len(),
        cases.len()
    );
}

// ---------------------------------------------------------------------------
// `edit_distance` (plan §6, §12): optimal string alignment over Unicode
// scalar values, against Rust's public `varde_syntax::edit_distance`.

const LEXER_RS: &str = include_str!("../../varde-syntax/src/lexer.rs");

/// The English keywords and the Norwegian aliases, read from `lexer.rs`
/// (both tables are private) and checked by lexing each word.
fn keyword_words() -> Vec<String> {
    let block = |name: &str| {
        let start = LEXER_RS.find(name).unwrap();
        let end = start + LEXER_RS[start..].find("];").unwrap();
        rust_literals(&LEXER_RS[start..end])
    };
    let english = block("const KEYWORDS");
    let norwegian: Vec<String> = block("const NORWEGIAN").into_iter().step_by(2).collect();
    for w in &english {
        let (lexed, _) = varde_syntax::lex_all(w);
        assert!(
            !matches!(lexed.tokens[0].kind, TokenKind::Ident(_)),
            "{w} is not a keyword"
        );
    }
    for w in &norwegian {
        let (lexed, _) = varde_syntax::lex_all(&format!("#språk norsk\n{w}"));
        assert!(
            !matches!(lexed.tokens[0].kind, TokenKind::Ident(_)),
            "{w} is not a Norwegian keyword"
        );
    }
    assert!(english.len() >= 40 && norwegian.len() >= 30);
    english.into_iter().chain(norwegian).collect()
}

/// Distinct names from the corpus, every `step`-th in sorted order.
fn corpus_names(step: usize) -> Vec<String> {
    let mut names = std::collections::BTreeSet::new();
    for source in corpus::full() {
        let (lexed, _) = varde_syntax::lex_all(&source.text);
        for t in lexed.tokens {
            if let TokenKind::Ident(name) = t.kind {
                names.insert(name);
            }
        }
    }
    names.into_iter().step_by(step).collect()
}

/// Words from a fixed LCG over letters, æøå, combining accents, emoji and
/// CJK, of length 0 to 9.
fn random_words(seed: u64, count: usize) -> Vec<String> {
    const ALPHABET: &[&str] = &[
        "a", "e", "i", "l", "n", "r", "s", "t", "æ", "ø", "å", "Å", "\u{301}", "\u{30A}", "😀",
        "🙂", "名", "_",
    ];
    let mut state = seed;
    let mut next = move || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) as usize
    };
    (0..count)
        .map(|_| {
            let len = next() % 10;
            (0..len)
                .map(|_| ALPHABET[next() % ALPHABET.len()])
                .collect()
        })
        .collect()
}

/// One one-edit variant of each keyword, the kind in turn: neighbours
/// swapped, a character dropped, `æ` put in, the first character replaced
/// by `ø`.
fn keyword_variants(words: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for (k, w) in words.iter().enumerate() {
        let c: Vec<char> = w.chars().collect();
        let i = k % c.len();
        let mut swapped = c.clone();
        if c.len() > 1 {
            swapped.swap(i.min(c.len() - 2), i.min(c.len() - 2) + 1);
        }
        let mut dropped = c.clone();
        dropped.remove(i);
        let mut inserted = c.clone();
        inserted.insert(i, 'æ');
        let mut replaced = c.clone();
        replaced[0] = 'ø';
        let variant = match k % 4 {
            0 => swapped,
            1 => dropped,
            2 => inserted,
            _ => replaced,
        };
        out.push(variant.into_iter().collect());
    }
    out
}

/// Plain Levenshtein distance, to show that the swap rule is exercised.
fn levenshtein(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut row = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            row[j] = (prev[j] + 1).min(row[j - 1] + 1).min(prev[j - 1] + cost);
        }
        prev = row;
    }
    prev[b.len()]
}

#[test]
fn edit_distance_matches_rust() {
    let keywords = keyword_words();
    let mut left = keywords.clone();
    left.extend(random_words(0xED17_0001, 30));
    let mut right = corpus_names(4);
    right.truncate(40);
    right.extend(keyword_variants(&keywords));
    right.extend(random_words(0xED17_0002, 30));
    right.push(String::new());
    let pairs = left.len() * right.len();
    assert!(pairs >= 10_000, "only {pairs} pairs");

    let list = |words: &[String]| {
        words
            .iter()
            .map(|w| lex_dump::source_literal(w))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let main = format!(
        "// SPDX-License-Identifier: LicenseRef-VTL-1.0\nfn main() {{\n    let left = [{}]\n    let right = [{}]\n    for a in left {{\n        var line = \"\"\n        for b in right {{\n            line += \" \\(edit_distance(a, b))\"\n        }}\n        print(line)\n    }}\n}}\n",
        list(&left),
        list(&right)
    );
    let mut expected = String::new();
    let mut swaps = 0;
    let mut non_ascii = 0;
    for a in &left {
        for b in &right {
            let d = varde_syntax::edit_distance(a, b);
            expected.push_str(&format!(" {d}"));
            swaps += usize::from(d < levenshtein(a, b));
            non_ascii += usize::from(!a.is_ascii() || !b.is_ascii());
        }
        expected.push('\n');
    }
    let actual = varde_driver::run("edit_distance", &main, FUEL);
    if actual != expected {
        let a: Vec<&str> = actual.lines().collect();
        let e: Vec<&str> = expected.lines().collect();
        let i = (0..a.len().max(e.len()))
            .find(|&i| a.get(i) != e.get(i))
            .unwrap();
        let (x, y) = (a.get(i).unwrap_or(&""), e.get(i).unwrap_or(&""));
        let j = x
            .split(' ')
            .zip(y.split(' '))
            .position(|(p, q)| p != q)
            .unwrap_or(0);
        panic!(
            "edit_distance: {:?} vs {:?}: Varde {:?}, Rust {:?}",
            left.get(i),
            right.get(j.saturating_sub(1)),
            x.split(' ').nth(j),
            y.split(' ').nth(j)
        );
    }
    assert!(swaps > 0 && non_ascii > 0);
    println!(
        "{pairs} pairs equal ({} x {}; {swaps} where a swap beats Levenshtein, {non_ascii} with non-ASCII text)",
        left.len(),
        right.len()
    );
}

// ---------------------------------------------------------------------------
// The parser core (plan §6, §12): `record` (P12, `gave_up`), merging lexer
// and parser errors (M1-M4), rollback and the commit point. These are unit
// tests; Rust equality of the whole error list is proved by the corpus
// differential from V10.3.4 on.

/// One error in a form both sides can build: code, span, arguments and an
/// optional suggestion.
#[derive(Clone, Debug, PartialEq)]
struct Err {
    code: String,
    start: usize,
    end: usize,
    args: Vec<String>,
    suggestion: Option<(usize, usize, String)>,
}

impl Err {
    fn line(&self) -> String {
        let args: Vec<String> = self.args.iter().map(|a| hex(a)).collect();
        let suggestion = self.suggestion.as_ref().map_or(String::new(), |(s, e, r)| {
            format!("|SUG:{s}:{e}:{}", hex(r))
        });
        format!(
            "E|{}|{}|{}|{}{suggestion}\n",
            self.code,
            self.start,
            self.end,
            args.join(",")
        )
    }

    fn suggestion_literal(&self) -> String {
        self.suggestion
            .as_ref()
            .map_or("nil".to_string(), |(s, e, r)| {
                format!(
                    "Suggestion(start: {s}, end: {e}, replacement: {})",
                    lex_dump::source_literal(r)
                )
            })
    }

    /// The Varde `LexError` (one argument, the detail).
    fn lex_literal(&self) -> String {
        format!(
            "LexError(code: \"{}\", start: {}, end: {}, detail: {}, suggestion: {})",
            self.code,
            self.start,
            self.end,
            lex_dump::source_literal(&self.args[0]),
            self.suggestion_literal()
        )
    }

    fn parse_literal(&self) -> String {
        let args: Vec<String> = self
            .args
            .iter()
            .map(|a| lex_dump::source_literal(a))
            .collect();
        format!(
            "ParseError(code: \"{}\", start: {}, end: {}, args: [{}], suggestion: {})",
            self.code,
            self.start,
            self.end,
            args.join(", "),
            self.suggestion_literal()
        )
    }
}

/// A transcription of the merge at the end of Rust's `parse_marked`
/// (`parser.rs`, after `p.file()`), on `Err` values: the same steps, Rust's
/// `line_col` and Rust's stable `sort_by_key`.
fn rust_merge(src: &str, lex: &[Err], parse: &[Err]) -> Vec<Err> {
    let lines: Vec<usize> = lex
        .iter()
        .map(|d| varde_syntax::line_col(src, d.start).0)
        .collect();
    let mut errors = lex.to_vec();
    errors.extend(
        parse
            .iter()
            .filter(|d| !lines.contains(&varde_syntax::line_col(src, d.start).0))
            .cloned(),
    );
    errors.sort_by_key(|d| d.start);
    if errors.len() > 50 {
        let at = errors[50].clone();
        errors.truncate(50);
        errors.push(Err {
            code: "E0126".to_string(),
            start: at.start,
            end: at.end,
            args: vec![],
            suggestion: None,
        });
    }
    errors
}

/// Random lexer and parser errors over a source: lexer errors sorted by
/// start (as the lexer makes them), parser errors in any order, with
/// repeated starts, starts past the end, and lines shared with lexer errors.
fn random_errors(src: &str, state: &mut u64) -> (Vec<Err>, Vec<Err>) {
    let mut next = |n: usize| {
        *state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (*state >> 33) as usize % n.max(1)
    };
    let len = src.len();
    let make = |next: &mut dyn FnMut(usize) -> usize, codes: &[&str], n_args: usize| {
        let start = if next(10) == 0 {
            len + next(3)
        } else {
            next(len + 1)
        };
        let args = (0..n_args)
            .map(|_| ["", "§", "æøå", "x\"y\\z"][next(4)].to_string())
            .collect();
        let suggestion = (next(4) == 0).then(|| (start, start + next(2), "\"".to_string()));
        Err {
            code: codes[next(codes.len())].to_string(),
            start,
            end: start + next(4),
            args,
            suggestion,
        }
    };
    let n_lex = [0, 1, 3, 20, 51][next(5)];
    let mut lex: Vec<Err> = (0..n_lex)
        .map(|_| make(&mut next, &["E0001", "E0005", "E0010"], 1))
        .collect();
    lex.sort_by_key(|e| e.start);
    let n_parse = [0, 2, 10, 40, 60][next(5)];
    let mut parse: Vec<Err> = (0..n_parse)
        .map(|_| {
            let n_args = next(3);
            make(&mut next, &["E0100", "E0108", "E0123"], n_args)
        })
        .collect();
    // Repeated starts, to show the sort is stable.
    for k in 1..parse.len() {
        if next(5) == 0 {
            parse[k].start = parse[k - 1].start;
        }
    }
    (lex, parse)
}

/// Compares the Varde merge with `rust_merge`, an in-test transcription of
/// the merge inside Rust's `parse_marked` (that merge is not a separate
/// function, so it cannot be called with made-up error lists). The real Rust
/// merge is compared end to end by the corpus, fuzz and truncation
/// differentials in `parse_source_varde.rs`.
#[test]
fn merge_errors_matches_rust_merge() {
    let sources: Vec<String> = corpus::full()
        .into_iter()
        .step_by(25)
        .map(|s| s.text)
        .chain(["", "ab", "a\nb", "æ\nø\n", "\n\n\n", "x😀\ny"].map(String::from))
        .collect();
    let mut state = 0x4E26_E000_u64;
    let mut main = String::from(
        "// SPDX-License-Identifier: LicenseRef-VTL-1.0\nfn vis(errors: [ParseError]) {\n    for e in errors {\n        var args = \"\"\n        var first = true\n        for a in e.args {\n            if !first {\n                args += \",\"\n            }\n            args += hex(a)\n            first = false\n        }\n        var line = \"E|\\(e.code)|\\(e.start)|\\(e.end)|\\(args)\"\n        if let s = e.suggestion {\n            line += \"|SUG:\\(s.start):\\(s.end):\\(hex(s.replacement))\"\n        }\n        print(line)\n    }\n    print(\"--\")\n}\n\nfn main() {\n",
    );
    let mut expected = String::new();
    let (mut cases, mut dropped, mut cut, mut ties) = (0, 0, 0, 0);
    for (i, src) in sources.iter().enumerate() {
        main.push_str(&format!(
            "    let kilde{i} = {}\n",
            lex_dump::source_literal(src)
        ));
        for _ in 0..6 {
            let (lex, parse) = random_errors(src, &mut state);
            let merged = rust_merge(src, &lex, &parse);
            let kept_parse = merged.iter().filter(|e| e.code.starts_with("E01")).count();
            dropped += usize::from(kept_parse < parse.len().min(50) && !lex.is_empty());
            cut += usize::from(merged.last().is_some_and(|e| e.code == "E0126"));
            ties += usize::from(parse.windows(2).any(|w| w[0].start == w[1].start));
            let lex_list: Vec<String> = lex.iter().map(Err::lex_literal).collect();
            let parse_list: Vec<String> = parse.iter().map(Err::parse_literal).collect();
            main.push_str(&format!(
                "    vis(merge_errors(kilde{i}, [{}], [{}]))\n",
                lex_list.join(", "),
                parse_list.join(", ")
            ));
            for e in &merged {
                expected.push_str(&e.line());
            }
            expected.push_str("--\n");
            cases += 1;
        }
    }
    main.push_str("}\n");
    let actual = varde_driver::run("merge_errors", &main, FUEL);
    if actual != expected {
        let a: Vec<&str> = actual.lines().collect();
        let e: Vec<&str> = expected.lines().collect();
        let i = (0..a.len().max(e.len()))
            .find(|&i| a.get(i) != e.get(i))
            .unwrap();
        let case = e[..i.min(e.len())].iter().filter(|l| **l == "--").count();
        panic!(
            "merge_errors: case {case}, line {}\n  Varde: {}\n  Rust:  {}",
            i + 1,
            a.get(i).unwrap_or(&"<missing>"),
            e.get(i).unwrap_or(&"<missing>")
        );
    }
    assert!(dropped > 0 && cut > 0 && ties > 0);
    println!(
        "{cases} merges equal over {} sources ({dropped} drop parser errors on a lexer error's line, {cut} cut at 50 with E0126, {ties} with equal starts)",
        sources.len()
    );
}

/// `line_index` counts lines like Rust's `line_col`, for every offset of
/// some sources (multibyte characters, line breaks, offsets past the end).
#[test]
fn line_index_matches_rust_line_col() {
    let sources = [
        "",
        "a",
        "\n",
        "a\nbc\n\nd",
        "æø\nå😀\r\nx",
        "#språk norsk\nla x = \"æ\"\n",
    ];
    let mut main = String::from(
        "// SPDX-License-Identifier: LicenseRef-VTL-1.0\nfn lines(s: String) {\n    let starts = line_starts_of(s)\n    var line = \"\"\n    var at = 0\n    while at <= s.bytes.antall + 2 {\n        line += \" \\(line_index(starts, s.bytes.antall, at))\"\n        at += 1\n    }\n    print(line)\n}\n\nfn main() {\n",
    );
    let mut expected = String::new();
    for src in sources {
        main.push_str(&format!("    lines({})\n", lex_dump::source_literal(src)));
        for at in 0..=src.len() + 2 {
            expected.push_str(&format!(" {}", varde_syntax::line_col(src, at).0 - 1));
        }
        expected.push('\n');
    }
    main.push_str("}\n");
    assert_eq!(varde_driver::run("line_index", &main, FUEL), expected);
}

/// `record` keeps errors in order, drops one with the same start as the
/// last one kept (P12) and gives up after more than 50 (the cursor jumps to
/// the last token, Eof); `rollback` drops a failed unit's nodes but never
/// committed ones.
#[test]
fn parser_core_record_and_rollback() {
    let main = r#"// SPDX-License-Identifier: LicenseRef-VTL-1.0
fn feil(start: Int) -> ParseError {
    ParseError(code: "E0108", start: start, end: start + 1, args: [], suggestion: nil)
}

fn starts(p: Parser) -> String {
    var out = ""
    for e in p.errors {
        out += " \(e.start)"
    }
    out
}

fn node(p: Parser) -> Int {
    p.add_node(Span(start: 0, end: 1), NodeKind.exprNode(ExprKind.nilLit))
}

fn main() {
    let source = "a b c"
    let p = Parser(source: source, tokens: lex(source).tokens, norwegian: false)
    p.record(feil(1))
    p.record(feil(1))
    p.record(feil(2))
    p.record(feil(1))
    print("P12:\(starts(p))")
    var k = 0
    while k < 60 {
        p.record(feil(10 + k))
        k += 1
    }
    print("count \(p.errors.antall) gave_up \(p.gave_up) pos \(p.pos) of \(p.tokens.antall)")
    p.record(feil(500))
    print("after giving up \(p.errors.antall)")

    let q = Parser(source: source, tokens: lex(source).tokens, norwegian: false)
    node(q)
    node(q)
    node(q)
    let m1 = q.mark()
    node(q)
    node(q)
    q.rollback(m1)
    print("rollback \(m1) -> \(q.nodes.antall)")
    let m2 = q.mark()
    node(q)
    q.commit()
    node(q)
    node(q)
    q.rollback(m2)
    print("committed \(m2) -> \(q.nodes.antall)")
    node(q)
    let m3 = q.mark()
    node(q)
    q.rollback(m3)
    print("after commit \(m3) -> \(q.nodes.antall)")
    print("ctx \(Ctx.block().ignore_nl) \(Ctx.paren().ignore_nl) \(Ctx.arm().no_dot)")
}
"#;
    let tokens = varde_syntax::lex_all("a b c").0.tokens.len();
    let expected = format!(
        "P12: 1 2 1\ncount 51 gave_up true pos {} of {tokens}\nafter giving up 51\nrollback 3 -> 3\ncommitted 3 -> 4\nafter commit 5 -> 5\nctx false true true\n",
        tokens - 1
    );
    assert_eq!(varde_driver::run("record", main, FUEL), expected);
}

// ---------------------------------------------------------------------------
// V10.3.4 groundwork: from an English message to its code, the cursor and
// the limits.

const PARSER_RS: &str = include_str!("../../varde-syntax/src/parser.rs");

/// `lookup_message` gives the code Rust's `messages::lookup` gives, and
/// parts that render to Rust's Norwegian text. Messages: every string
/// literal of the Rust parser, alone and after "expected " (how `expect`
/// and `ident` build theirs), every catalogue template filled, and some
/// that fit nothing.
#[test]
fn lookup_message_matches_rust_lookup() {
    let mut messages: Vec<String> = Vec::new();
    for literal in rust_literals(PARSER_RS) {
        messages.push(format!("expected {literal}"));
        messages.push(literal);
    }
    for (_, english, _) in rust_entries() {
        messages.push(rust_fill(english, &["æ", "b😀"]));
    }
    messages.extend(
        [
            "",
            "expected ",
            "unknown word 'a'; did you mean 'b'?x",
            "unexpected character ''''",
        ]
        .map(String::from),
    );
    messages.sort();
    messages.dedup();
    let mut main = String::from(
        "// SPDX-License-Identifier: LicenseRef-VTL-1.0\nfn vis(message: String) {\n    let (code, args) = lookup_message(message)\n    if code == \"E0000\" {\n        print(code)\n    } else {\n        print(\"\\(code)|\\(hex(message_text(code, \"en\", args)))|\\(hex(message_text(code, \"no\", args)))\")\n    }\n}\n\nfn main() {\n",
    );
    let mut expected = String::new();
    let mut codes = std::collections::BTreeSet::new();
    for m in &messages {
        main.push_str(&format!("    vis({})\n", lex_dump::source_literal(m)));
        let e = varde_syntax::messages::lookup(m);
        codes.insert(e.code);
        if e.code == varde_syntax::messages::UNKNOWN {
            expected.push_str("E0000\n");
        } else {
            expected.push_str(&format!("{}|{}|{}\n", e.code, hex(m), hex(&e.norwegian)));
        }
    }
    main.push_str("}\n");
    let actual = varde_driver::run("lookup_message", &main, FUEL);
    if actual != expected {
        let a: Vec<&str> = actual.lines().collect();
        let e: Vec<&str> = expected.lines().collect();
        let i = (0..a.len().max(e.len()))
            .find(|&i| a.get(i) != e.get(i))
            .unwrap();
        panic!(
            "lookup_message: {:?}\n  Varde: {}\n  Rust:  {}",
            messages.get(i),
            a.get(i).unwrap_or(&"<missing>"),
            e.get(i).unwrap_or(&"<missing>")
        );
    }
    // Every parser code the catalogue has is reached by some message.
    for n in 100..=128 {
        let code = format!("E0{n}");
        assert!(codes.contains(code.as_str()), "{code} not reached");
    }
    println!("{} messages equal ({} codes)", messages.len(), codes.len());
}

/// `word_at` looks at the first byte of a symbol's text: every keyword and
/// Norwegian alias must start with an ASCII letter.
#[test]
fn keywords_start_with_ascii_letters() {
    for w in keyword_words() {
        assert!(w.as_bytes()[0].is_ascii_alphabetic(), "{w}");
    }
}

/// The cursor helpers and the limits, step by step, with spans taken from
/// Rust's lexer for the same text.
#[test]
fn parser_core_cursor_and_limits() {
    // The text ends in blank lines, so the end token lies after the
    // place `here` reports at the end.
    let src = "f(a, b) if\n  .x\n\n";
    let (lexed, _) = varde_syntax::lex_all(src);
    let t = &lexed.tokens;
    let main = format!(
        r#"// SPDX-License-Identifier: LicenseRef-VTL-1.0
fn dyp(p: Parser, n: Int) throws -> Int {{
    return try p.nested {{
        if n == 0 {{ 0 }} else {{ 1 + (try dyp(p, n - 1)) }}
    }}
}}

fn main() {{
    let src = {src_lit}
    let p = Parser(source: src, tokens: lex_values(src).tokens, norwegian: false)
    print("at_ident \(p.at_ident()) word_at0 \(p.word_at(0)) start \(p.start())")
    let f = p.bump()
    print("bump \(f.start) at( \(p.at("(")) eat[ \(p.eat("[")) eat( \(p.eat("("))")
    do {{
        let s = try p.expect(")", "')'")
        print("uventet \(s.start)")
    }} catch .failed(e) {{
        print("expect \(e.code) \(e.start) \(e.end) \(hex(message_text(e.code, "no", e.args)))")
    }} catch {{
        print("uventet")
    }}
    let a = try! p.ident("a name")
    print("ident \(a.name) \(a.span.start) \(a.span.end) last_start \(p.last_start()) span_from \(p.span_from(0).end)")
    p.eat(",")
    p.bump()
    p.bump()
    print("word_at0 \(p.word_at(0)) word_at1 \(p.word_at(1)) word_at2 \(p.word_at(2)) nl \(p.nl())")
    p.bump()
    print("nl \(p.nl()) at_word x \(p.at_word("x"))")
    p.bump()
    print("at_eof \(p.at_eof())")
    p.bump()
    p.bump()
    let h = p.here()
    print("here \(h.start) \(h.end) peek_at9 \(p.peek_at(9).start) pos \(p.pos)")
    do {{
        let _ = try p.ident("a name")
    }} catch .failed(e) {{
        print("ident at end \(e.code) \(e.start) \(hex(message_text(e.code, "en", e.args)))")
    }} catch {{
        print("uventet")
    }}

    print("depth 100: \(try! dyp(p, 99)) depth \(p.depth)")
    do {{
        let _ = try dyp(p, 100)
    }} catch .failed(e) {{
        print("depth 101: \(e.code) depth \(p.depth)")
    }} catch {{
        print("uventet")
    }}
    do {{
        let _ = try p.with(Ctx.paren()) {{
            print("inside nl \(p.ctx.ignore_nl)")
            try p.expect("?", "'?'")
        }}
    }} catch .failed(e) {{
        print("with \(e.code) restored \(p.ctx.ignore_nl)")
    }} catch {{
        print("uventet")
    }}
    p.height = 7
    let (v, built) = try! p.measured {{
        try p.grow(3)
        p.keep(2)
        42
    }}
    print("measured \(v) \(built) outer \(p.height)")
    do {{
        let _ = try p.measured {{
            try p.grow(1000)
            try p.grow(1)
            0
        }}
    }} catch .failed(e) {{
        print("grow \(e.code) outer \(p.height)")
    }} catch {{
        print("uventet")
    }}
    p.keep(3)
    p.keep(9)
    print("keep \(p.height)")
}}
"#,
        src_lit = lex_dump::source_literal(src)
    );
    let no = |m: &str| hex(&varde_syntax::messages::lookup(m).norwegian);
    let end = t[t.len() - 2].span.end;
    let expected = format!(
        "at_ident true word_at0 true start 0\nbump 0 at( true eat[ false eat( true\nexpect E0100 {} {} {}\nident a {} {} last_start {} span_from {}\nword_at0 true word_at1 false word_at2 true nl false\nnl true at_word x false\nat_eof false\nhere {end} {end} peek_at9 {} pos {}\nident at end E0100 {end} {}\ndepth 100: 99 depth 0\ndepth 101: E0101 depth 0\ninside nl true\nwith E0100 restored false\nmeasured 42 3 outer 7\ngrow E0102 outer 7\nkeep 9\n",
        t[2].span.start,
        t[2].span.end,
        no("expected ')'"),
        t[2].span.start,
        t[2].span.end,
        t[2].span.start,
        t[2].span.end,
        t[t.len() - 1].span.start,
        t.len() - 1,
        hex("expected a name"),
    );
    assert_eq!(varde_driver::run("cursor", &main, FUEL), expected);
}

/// Rust's first error of a parse, in the dump form, or "ok".
fn rust_first_error(src: &str) -> String {
    let (_, errors) = varde_syntax::parse_all(src);
    match errors.first() {
        None => "ok\n".to_string(),
        Some(e) => {
            let suggestion = e.suggestion.as_ref().map_or(String::new(), |s| {
                format!(
                    "|SUG:{}:{}:{}",
                    s.span.start,
                    s.span.end,
                    hex(&s.replacement)
                )
            });
            format!(
                "{}|{}|{}|{}{suggestion}\n",
                e.code(),
                e.span.start,
                e.span.end,
                hex(&e.message)
            )
        }
    }
}

/// Varde code printing a caught `ParseFailure` like `rust_first_error`.
const ERROR_LINE_DRIVER: &str = r#"// SPDX-License-Identifier: LicenseRef-VTL-1.0
fn feil_linje(e: ParseError) {
    var line = "\(e.code)|\(e.start)|\(e.end)|\(hex(message_text(e.code, "en", e.args)))"
    if let s = e.suggestion {
        line += "|SUG:\(s.start):\(s.end):\(hex(s.replacement))"
    }
    print(line)
}

fn parser_at(src: String, pos: Int) -> Parser {
    let lexed = lex_values(src)
    let p = Parser(source: src, tokens: lexed.tokens, norwegian: lexed.norwegian)
    p.pos = pos
    p
}
"#;

/// The index of the token that starts at byte `at`.
fn token_at(src: &str, at: usize) -> usize {
    let (lexed, _) = varde_syntax::lex_all(src);
    lexed
        .tokens
        .iter()
        .position(|t| t.span.start == at)
        .unwrap_or_else(|| panic!("no token at {at} in {src:?}"))
}

/// The keyword tables of the Varde lexer are Rust's, in Rust's order (the
/// parser's `keyword_hint` takes the first closest keyword).
#[test]
fn keyword_tables_match_rust() {
    let block = |name: &str| {
        let start = LEXER_RS.find(name).unwrap();
        let end = start + LEXER_RS[start..].find("];").unwrap();
        rust_literals(&LEXER_RS[start..end])
    };
    let mut expected = String::new();
    for w in block("const KEYWORDS") {
        expected.push_str(&format!("K|{w}\n"));
    }
    for pair in block("const NORWEGIAN").chunks(2) {
        expected.push_str(&format!("N|{}|{}\n", pair[0], pair[1]));
    }
    let main = "// SPDX-License-Identifier: LicenseRef-VTL-1.0\nfn main() {\n    for k in english_keywords() {\n        print(\"K|\\(k)\")\n    }\n    for pair in norwegian_aliases() {\n        print(\"N|\\(pair[0])|\\(pair[1])\")\n    }\n}\n";
    assert_eq!(varde_driver::run("keyword_tables", main, FUEL), expected);
}

/// `sep` and `keyword_hint` give Rust's first error for a statement
/// `PREV NEXT` on one line of a function body: keywords, one-edit
/// variants, Norwegian aliases, contextual words, random and corpus names
/// before a name, and fixed pairs whose first part ends an expression in
/// other ways.
#[test]
fn sep_and_keyword_hint_match_rust() {
    let keywords = keyword_words();
    let mut words: Vec<String> = keywords.clone();
    words.extend(keyword_variants(&keywords));
    words.extend(random_words(0x5E9_0001, 40));
    words.extend(
        [
            "app",
            "vis",
            "view",
            "component",
            "komponent",
            "service",
            "tjeneste",
            "message",
            "melding",
            "uses",
            "restart",
            "case",
            "ab",
            "abc",
            "whiel",
            "retrun",
            "funksjn",
        ]
        .map(String::from),
    );
    words.extend(corpus_names(40).into_iter().take(30));
    let mut cases: Vec<(String, String, bool)> = Vec::new();
    for (k, w) in words.iter().enumerate() {
        cases.push((w.clone(), "x".to_string(), false));
        // Norwegian mode for every fourth word: the hint depends on it.
        if k % 4 == 0 {
            cases.push((w.clone(), "x".to_string(), true));
        }
    }
    for (prev, next) in [
        ("1", "x"),
        ("1.5", "let"),
        ("\"s\"", "return"),
        ("true", "if"),
        ("nil", "while"),
        ("self", "try"),
        ("(a)", "b"),
        ("[a]", "await"),
        ("a", ")"),
        ("a", "]"),
        ("a", "1"),
        ("a", "\"t\""),
        ("a", "self"),
        ("retrun", "1"),
        ("hvis", "x"),
        ("a", "match"),
        ("a", "do"),
        ("a", "guard"),
        ("a", "defer"),
        ("a", "throw"),
        ("a", "for"),
        ("a", "var"),
        ("a", "break"),
        ("a", "continue"),
    ] {
        cases.push((prev.to_string(), next.to_string(), false));
    }
    let mut main = String::from(ERROR_LINE_DRIVER);
    main.push_str("\nfn sjekk(src: String, pos: Int) {\n    let p = parser_at(src, pos)\n    do {\n        try p.sep(true)\n        print(\"ok\")\n    } catch .failed(e) {\n        feil_linje(e)\n    } catch {\n        print(\"uventet\")\n    }\n}\n\nfn main() {\n");
    let mut expected = String::new();
    let (mut hints, mut semis, mut used) = (0, 0, 0);
    for (prev, next, norwegian) in &cases {
        let head = if *norwegian {
            "#språk norsk\nfunksjon f() {\n    "
        } else {
            "fn f() {\n    "
        };
        let src = format!("{head}{prev} {next}\n}}\n");
        // Only statements whose first part is one expression the lexer
        // reads without errors, and whose first error is at that line.
        let (lexed, lex_errors) = varde_syntax::lex_all(&src);
        let at = head.len() + prev.len() + 1;
        if !lex_errors.is_empty() || !lexed.tokens.iter().any(|t| t.span.start == at) {
            continue;
        }
        // Rust reaches `sep` only if the first part is an expression: its
        // first error is then at the next token, or a hint for the name.
        let first = rust_first_error(&src);
        let hint = first.starts_with("E0122") || first.starts_with("E0123");
        if !hint && !first.starts_with(&format!("E0106|{at}|")) {
            continue;
        }
        used += 1;
        hints += usize::from(hint);
        semis += usize::from(first.contains(&format!("|SUG:{}:{}:3b", at - 1, at - 1)));
        main.push_str(&format!(
            "    sjekk({}, {})\n",
            lex_dump::source_literal(&src),
            token_at(&src, at)
        ));
        expected.push_str(&first);
    }
    main.push_str("}\n");
    let actual = varde_driver::run("sep", &main, FUEL);
    if actual != expected {
        let a: Vec<&str> = actual.lines().collect();
        let e: Vec<&str> = expected.lines().collect();
        let i = (0..a.len().max(e.len()))
            .find(|&i| a.get(i) != e.get(i))
            .unwrap();
        panic!(
            "sep: line {}\n  Varde: {}\n  Rust:  {}\n  driver: {}",
            i + 1,
            a.get(i).unwrap_or(&"<missing>"),
            e.get(i).unwrap_or(&"<missing>"),
            main.lines()
                .filter(|l| l.starts_with("    sjekk("))
                .nth(i)
                .unwrap_or("?")
        );
    }
    assert!(hints > 0 && semis > 0);
    println!("{used} statements equal ({hints} keyword hints, {semis} with ';' suggested)");
}

/// `list` gives Rust's result for the generic parameters of a function,
/// `fn f<LIST>() {}`, where every item is a plain name: success, or the
/// first error with its suggestion.
#[test]
fn list_matches_rust() {
    let lists = [
        "A", "A, B", "A,", "A B", "A B C", "A =", "A = B", "A )", "A ]", "A }", "A 1", "A 1.5",
        "A \"s\"", "A ;", "A -", "A !", "A .", "A (", "A [", "A self", "A true", "A nil", "A if",
        "A,,", "A, ,", "A\nB", "A,\nB", "A\n,B", "A, B\n", "1", "A, 2", "æ, ø", "A 😀",
    ];
    let mut sources: Vec<String> = lists
        .iter()
        .map(|l| format!("fn f<{l}>() {{}}\n"))
        .collect();
    sources.extend(["fn f<A", "fn f<A B", "fn f<A,", "fn f<A\n"].map(String::from));
    let mut main = String::from(ERROR_LINE_DRIVER);
    main.push_str("\nfn sjekk(src: String, pos: Int) {\n    let p = parser_at(src, pos)\n    do {\n        let items = try p.list(\">\") {\n            try p.ident(\"a type parameter name\")\n        }\n        if items.antall < 0 {\n            print(\"umulig\")\n        }\n        print(\"ok\")\n    } catch .failed(e) {\n        feil_linje(e)\n    } catch {\n        print(\"uventet\")\n    }\n}\n\nfn main() {\n");
    let mut expected = String::new();
    let (mut suggested, mut used) = (0, 0);
    for src in &sources {
        let (_, lex_errors) = varde_syntax::lex_all(src);
        if !lex_errors.is_empty() {
            continue;
        }
        let first = rust_first_error(src);
        used += 1;
        suggested += usize::from(first.contains("|SUG:"));
        main.push_str(&format!(
            "    sjekk({}, {})\n",
            lex_dump::source_literal(src),
            token_at(src, "fn f<".len())
        ));
        expected.push_str(&first);
    }
    main.push_str("}\n");
    let actual = varde_driver::run("list", &main, FUEL);
    if actual != expected {
        let a: Vec<&str> = actual.lines().collect();
        let e: Vec<&str> = expected.lines().collect();
        let i = (0..a.len().max(e.len()))
            .find(|&i| a.get(i) != e.get(i))
            .unwrap();
        panic!(
            "list: line {}\n  Varde: {}\n  Rust:  {}\n  driver: {}",
            i + 1,
            a.get(i).unwrap_or(&"<missing>"),
            e.get(i).unwrap_or(&"<missing>"),
            main.lines()
                .filter(|l| l.starts_with("    sjekk("))
                .nth(i)
                .unwrap_or("?")
        );
    }
    assert!(suggested > 5);
    println!("{used} lists equal ({suggested} with a suggestion)");
}

/// The words one edit away from `word` (OSA edits: insert, delete,
/// substitute, swap two neighbours), with inserted and substituted
/// characters from `alphabet`.
fn one_edit(word: &str, alphabet: &[char]) -> std::collections::BTreeSet<String> {
    let c: Vec<char> = word.chars().collect();
    let text = |v: Vec<char>| v.into_iter().collect::<String>();
    let mut out = std::collections::BTreeSet::new();
    for i in 0..=c.len() {
        for &a in alphabet {
            let mut v = c.clone();
            v.insert(i, a);
            out.insert(text(v));
        }
    }
    for i in 0..c.len() {
        let mut v = c.clone();
        v.remove(i);
        out.insert(text(v));
        for &a in alphabet {
            let mut v = c.clone();
            v[i] = a;
            out.insert(text(v));
        }
        if i + 1 < c.len() {
            let mut v = c.clone();
            v.swap(i, i + 1);
            out.insert(text(v));
        }
    }
    out.remove(word);
    out
}

/// Plan v10.3 §12, V10.3.6: every keyword, English and Norwegian, with
/// every variant at edit distance 1 (all four kinds, every position; the
/// alphabet is every letter of the keyword tables plus `q`, `æ` and `å`)
/// and distance 2 (two edits, inserting or substituting `x` or `æ`), in
/// both modes, after the keywords themselves (distance 0). Words that are
/// not one name token in their mode are left out: `keyword_hint` is only
/// asked about names. Returns `(norwegian, word)` in a fixed order and the
/// number of distance-0 words at its start.
fn hint_variants() -> (Vec<(bool, String)>, usize) {
    let words = keyword_words();
    let mut alphabet: Vec<char> = words
        .iter()
        .flat_map(|w| w.chars())
        .collect::<std::collections::BTreeSet<char>>()
        .into_iter()
        .collect();
    alphabet.extend(['q', 'æ', 'å']);
    let small = ['x', 'æ'];
    let mut variants = std::collections::BTreeSet::new();
    // Distance 0 first, so every sample has them: in English mode a
    // Norwegian keyword is a name and gets E0122.
    let mut out: Vec<(bool, String)> = words.iter().map(|w| (false, w.clone())).collect();
    for w in &words {
        variants.extend(one_edit(w, &alphabet));
        let near = one_edit(w, &small);
        for v in &near {
            for v2 in one_edit(v, &small) {
                if varde_syntax::edit_distance(&v2, w) == 2 {
                    variants.insert(v2);
                }
            }
        }
    }
    out.retain(|(norwegian, w)| hint_name(*norwegian, w));
    let zero = out.len();
    for norwegian in [false, true] {
        for v in &variants {
            if hint_name(norwegian, v) {
                out.push((norwegian, v.clone()));
            }
        }
    }
    (out, zero)
}

/// True if `word` is one name token in a statement of that mode.
fn hint_name(norwegian: bool, word: &str) -> bool {
    let src = hint_source(norwegian, word);
    let (lexed, errors) = varde_syntax::lex_all(&src);
    let start = hint_head(norwegian).len();
    errors.is_empty()
        && lexed.tokens.iter().any(|t| {
            t.span.start == start
                && t.span.end == start + word.len()
                && matches!(t.kind, TokenKind::Ident(_))
        })
}

fn hint_head(norwegian: bool) -> &'static str {
    if norwegian {
        "#språk norsk\nfunksjon f() {\n    "
    } else {
        "fn f() {\n    "
    }
}

/// A statement `WORD x`: Rust's `sep` asks `keyword_hint` about `WORD`.
fn hint_source(norwegian: bool, word: &str) -> String {
    format!("{}{word} x\n}}\n", hint_head(norwegian))
}

/// Number of parts of the keyword variants: each part is one driver run.
const HINT_PARTS: usize = 8;

/// Runs `keyword_hint` in Varde on the variants with index `k` modulo
/// `step`, part `part` of `parts`, against Rust's first error for the
/// same statement: the hint, or for no hint the separator error at `x`.
fn hint_part(tag: &str, step: usize, parts: usize, part: usize) {
    let (all, zero) = hint_variants();
    // A sample (`step` > 1) keeps every distance-0 word.
    let chosen: Vec<&(bool, String)> = all
        .iter()
        .enumerate()
        .filter(|(i, _)| (i % step == 0 || (step > 1 && *i < zero)) && (i / step) % parts == part)
        .map(|(_, v)| v)
        .collect();
    let mut data = String::new();
    let mut expected = String::new();
    let (mut hints, mut norwegian_hints) = (0, 0);
    for (norwegian, word) in &chosen {
        let src = hint_source(*norwegian, word);
        let first = rust_first_error(&src);
        let x = hint_head(*norwegian).len() + word.len() + 1;
        if first.starts_with("E0122") || first.starts_with("E0123") {
            hints += 1;
            norwegian_hints += usize::from(first.starts_with("E0122"));
            expected.push_str(&first);
        } else {
            assert!(
                first.starts_with(&format!("E0106|{x}|")),
                "{word:?}: Rust's first error is neither a hint nor at 'x': {first}"
            );
            expected.push_str("none\n");
        }
        data.push_str(if *norwegian { "n " } else { "e " });
        data.push_str(word);
        data.push('\n');
    }
    let main = format!(
        "{ERROR_LINE_DRIVER}
fn main() {{
    let en = parser_at(\"x\", 0)
    let no = parser_at(\"#språk norsk\\nx\", 0)
    let data = {}
    for line in data.split(\"\\n\") {{
        if line == \"\" {{
            continue
        }}
        let fields = line.split(\" \")
        let norwegian = fields[0] == \"n\"
        let word = fields[1]
        let start = if norwegian {{ {} }} else {{ {} }}
        let span = Span(start: start, end: start + word.bytes.antall)
        let p = if norwegian {{ no }} else {{ en }}
        if let e = p.keyword_hint(word, span) {{
            feil_linje(e)
        }} else {{
            print(\"none\")
        }}
    }}
}}
",
        lex_dump::source_literal(&data),
        hint_head(true).len(),
        hint_head(false).len(),
    );
    let actual = varde_driver::run(tag, &main, FUEL);
    if actual != expected {
        let a: Vec<&str> = actual.lines().collect();
        let e: Vec<&str> = expected.lines().collect();
        let i = (0..a.len().max(e.len()))
            .find(|&i| a.get(i) != e.get(i))
            .unwrap();
        panic!(
            "{tag}: word {:?}\n  Varde: {}\n  Rust:  {}",
            chosen.get(i),
            a.get(i).unwrap_or(&"<missing>"),
            e.get(i).unwrap_or(&"<missing>"),
        );
    }
    assert!(hints > 0 && norwegian_hints > 0 && hints < chosen.len());
    println!(
        "{tag}: {} of {} variants, {hints} hints ({norwegian_hints} Norwegian keywords), equal",
        chosen.len(),
        all.len()
    );
}

/// A fixed sample of the keyword variants for `just check` (D98): every
/// 64th. The whole set runs in `just parser-slow`.
#[test]
fn keyword_hint_matches_rust_on_edit_variants_sample() {
    hint_part("hint_sample", 64, 1, 0);
}

#[test]
#[ignore = "large: run by `just parser-slow`"]
fn keyword_hint_matches_rust_on_edit_variants_0() {
    hint_part("hint0", 1, HINT_PARTS, 0);
}

#[test]
#[ignore = "large: run by `just parser-slow`"]
fn keyword_hint_matches_rust_on_edit_variants_1() {
    hint_part("hint1", 1, HINT_PARTS, 1);
}

#[test]
#[ignore = "large: run by `just parser-slow`"]
fn keyword_hint_matches_rust_on_edit_variants_2() {
    hint_part("hint2", 1, HINT_PARTS, 2);
}

#[test]
#[ignore = "large: run by `just parser-slow`"]
fn keyword_hint_matches_rust_on_edit_variants_3() {
    hint_part("hint3", 1, HINT_PARTS, 3);
}

#[test]
#[ignore = "large: run by `just parser-slow`"]
fn keyword_hint_matches_rust_on_edit_variants_4() {
    hint_part("hint4", 1, HINT_PARTS, 4);
}

#[test]
#[ignore = "large: run by `just parser-slow`"]
fn keyword_hint_matches_rust_on_edit_variants_5() {
    hint_part("hint5", 1, HINT_PARTS, 5);
}

#[test]
#[ignore = "large: run by `just parser-slow`"]
fn keyword_hint_matches_rust_on_edit_variants_6() {
    hint_part("hint6", 1, HINT_PARTS, 6);
}

#[test]
#[ignore = "large: run by `just parser-slow`"]
fn keyword_hint_matches_rust_on_edit_variants_7() {
    hint_part("hint7", 1, HINT_PARTS, 7);
}
