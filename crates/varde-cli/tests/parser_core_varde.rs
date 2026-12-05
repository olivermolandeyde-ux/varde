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
        "// SPDX-License-Identifier: Apache-2.0\nfn main() {\n    for e in catalogue() {\n        print(\"C|\\(e.code)|\\(hex(e.english))|\\(hex(e.norwegian))\")\n    }\n    for p in expected_phrases() {\n        print(\"P|\\(hex(p.english))|\\(hex(p.norwegian))\")\n    }\n",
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
        "// SPDX-License-Identifier: Apache-2.0\nfn main() {{\n    let left = [{}]\n    let right = [{}]\n    for a in left {{\n        var line = \"\"\n        for b in right {{\n            line += \" \\(edit_distance(a, b))\"\n        }}\n        print(line)\n    }}\n}}\n",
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
