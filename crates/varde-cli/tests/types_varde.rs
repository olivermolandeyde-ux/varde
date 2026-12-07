// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V10.4.1: the Varde side of the type-checker contract (plan v10.4 §4 and
//! §7): the catalogue in `compiler/diagnostics.varde` against Rust's
//! `messages.rs`, and the error sections of `compiler/type_dump.varde`
//! against the Rust dumper on every checker error of the corpus. The Rust
//! side is in `types_v10_4.rs`.

#[allow(dead_code)] // the tests use a subset of the dumper.
#[path = "support/ast_dump.rs"]
mod ast_dump;
#[allow(dead_code)] // the tests use a subset of the corpus helpers.
#[path = "support/corpus.rs"]
mod corpus;
#[path = "support/lex_dump.rs"]
mod lex_dump;
#[path = "support/type_dump.rs"]
#[allow(dead_code)] // the tests use a subset of the type dumper.
mod type_dump;
#[path = "support/varde_driver.rs"]
mod varde_driver;

use lex_dump::source_literal;

/// Fuel for one driver run: a test budget, not a limit of the code tested.
const FUEL: u64 = 100_000_000_000;

/// Number of parallel parts for the error-line test.
const PARTS: usize = 4;

fn hex(text: &str) -> String {
    text.bytes().map(|b| format!("{b:02x}")).collect()
}

/// `template` with each `{}` replaced by the next argument (empty when
/// missing), as the checker's `format!` calls produce them.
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

/// Where the parser's part of the catalogue ends: the entries after it are
/// new in V10.4.1.
fn later_entries() -> Vec<(&'static str, &'static str, &'static str)> {
    let all: Vec<_> = varde_syntax::messages::catalogue().collect();
    let from = all.iter().position(|(c, _, _)| *c == "E0501").unwrap();
    all[from..all.len() - 1].to_vec()
}

fn list(args: &[String]) -> String {
    let parts: Vec<String> = args.iter().map(|a| source_literal(a)).collect();
    format!("[{}]", parts.join(", "))
}

/// The whole catalogue, in order, is Rust's; every later entry fills its
/// templates in both languages as Rust does; and `lookup_full` reads every
/// finished English message back to the code and parts of Rust's `lookup`
/// and of the test dumper's `message_args`.
#[test]
fn type_catalogue_matches_rust_catalogue() {
    let all: Vec<_> = varde_syntax::messages::catalogue().collect();
    let later = later_entries();
    assert_eq!(
        all.len(),
        197,
        "43 lexer and parser entries and 154 later ones"
    );
    assert_eq!(later.len(), 154);
    let type_codes: Vec<&str> = later
        .iter()
        .map(|(c, _, _)| *c)
        .filter(|c| c.starts_with("E1"))
        .collect();
    assert_eq!(type_codes.len(), 132);
    for n in 1000..=1131 {
        assert!(type_codes.contains(&format!("E{n}").as_str()), "E{n}");
    }

    let mut main = String::from(
        "// SPDX-License-Identifier: LicenseRef-VTL-1.0\nfn main() {\n    for e in rust_catalogue() {\n        print(\"C|\\(e.code)|\\(hex(e.english))|\\(hex(e.norwegian))\")\n    }\n",
    );
    let mut expected = String::new();
    for (code, en, no) in &all {
        expected.push_str(&format!("C|{code}|{}|{}\n", hex(en), hex(no)));
    }

    // Finished messages: each later entry without and with arguments (also
    // arguments that contain the template's own separators), and a text
    // that fits no entry.
    let mut cases: Vec<(String, Vec<String>)> = Vec::new();
    for (code, english, _) in &later {
        let n = english.matches("{}").count();
        cases.push((code.to_string(), vec![]));
        for samples in [
            ["æøå", "😀 e\u{301}", "let", "[Int: String?]"],
            ["Int", "', found '", "' and '", "{}"],
        ] {
            let args: Vec<String> = samples
                .iter()
                .cycle()
                .take(n.max(1))
                .map(|s| s.to_string())
                .collect();
            cases.push((code.to_string(), args));
        }
    }
    let mut captured = 0;
    for (k, (code, args)) in cases.iter().enumerate() {
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let (_, en, no) = all.iter().find(|(c, _, _)| c == code).unwrap();
        let english = rust_fill(en, &refs);
        let norwegian = rust_fill(no, &refs);
        main.push_str(&format!(
            "    print(\"M|{code}|\\(hex(message_text(\"{code}\", \"en\", {0})))|\\(hex(message_text(\"{code}\", \"no\", {0})))\")\n",
            list(args)
        ));
        expected.push_str(&format!("M|{code}|{}|{}\n", hex(&english), hex(&norwegian)));
        let entry = varde_syntax::messages::lookup(&english);
        if entry.code != code.as_str() {
            captured += 1;
        }
        main.push_str(&format!(
            "    let (c{0}, p{0}) = lookup_full({1})\n    print(\"L|\\(c{0})|\\(hex(p{0}.sammen(skille: \"\\u{{1}}\")))\")\n",
            k,
            source_literal(&english)
        ));
        let parts = if entry.code == varde_syntax::messages::UNKNOWN {
            vec![english.clone()]
        } else {
            ast_dump::message_args(&english)
        };
        expected.push_str(&format!("L|{}|{}\n", entry.code, hex(&parts.join("\u{1}"))));
    }
    let unknown = "this text fits no template";
    main.push_str(&format!(
        "    let (cu, pu) = lookup_full({})\n    print(\"L|\\(cu)|\\(hex(pu.sammen(skille: \"\\u{{1}}\")))\")\n",
        source_literal(unknown)
    ));
    expected.push_str(&format!("L|E0000|{}\n", hex(unknown)));
    main.push_str("}\n");

    let actual = varde_driver::run("type_catalogue", &main, FUEL);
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
        "{} entries and {} messages equal ({captured} messages read as an earlier entry's code)",
        all.len(),
        cases.len()
    );
}

/// One corpus file with checker errors: its source and the Rust dump's
/// error section.
struct ErrorCase {
    name: String,
    source: String,
    /// Varde `TypeError` literals.
    errors: Vec<String>,
    expected: String,
}

fn error_cases() -> Vec<ErrorCase> {
    corpus::big_stack(|| {
        let mut sources = corpus::check_cases();
        sources.extend(corpus::base());
        sources.extend(corpus::extra());
        let mut out = Vec::new();
        for s in sources {
            let (file, errors) = varde_syntax::parse_all(&s.text);
            if !errors.is_empty() {
                continue;
            }
            let checked = varde_types::check_program(&file);
            if checked.errors.is_empty() {
                continue;
            }
            let dump = type_dump::dump_checked(&s.text, &checked, false);
            let expected: String = dump
                .lines()
                .take_while(|l| !l.starts_with("STD_ERRORS "))
                .map(|l| format!("{l}\n"))
                .collect();
            out.push(ErrorCase {
                name: s.name,
                source: s.text,
                errors: checked.errors.iter().map(type_error).collect(),
                expected,
            });
        }
        out.push(captured_case());
        out
    })
}

/// Messages of later entries that an earlier template claims (with the
/// sample arguments of the catalogue test): the checker stores its own
/// code, and the dump must still show the code, parts and Norwegian text
/// of Rust's `lookup`. No corpus file has such an error yet.
fn captured_case() -> ErrorCase {
    let source = "fn main() {\n}\n".to_string();
    let mut errors = Vec::new();
    let mut diagnostics = Vec::new();
    for (code, english, _) in later_entries() {
        let n = english.matches("{}").count();
        for samples in [
            ["æøå", "😀 e\u{301}", "let", "[Int: String?]"],
            ["Int", "', found '", "' and '", "{}"],
        ] {
            let args: Vec<&str> = samples.iter().cycle().take(n).copied().collect();
            let message = rust_fill(english, &args);
            if varde_syntax::messages::lookup(&message).code == code {
                continue;
            }
            let at = varde_syntax::Span { start: 3, end: 7 };
            diagnostics.push(varde_syntax::Diagnostic::new(at, message));
            let owned: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            errors.push(format!(
                "TypeError(code: \"{code}\", start: 3, end: 7, args: {}, suggestion: nil)",
                if owned.is_empty() {
                    "no_args()".to_string()
                } else {
                    list(&owned)
                }
            ));
        }
    }
    // Two at V10.4.1; the count may only grow.
    assert!(errors.len() >= 2, "only {} captured messages", errors.len());
    let mut d = ast_dump::Dumper::new();
    d.errors(&source, &diagnostics);
    ErrorCase {
        name: "synthetic/captured".to_string(),
        source,
        errors,
        expected: d.out,
    }
}

/// A Varde `TypeError` literal for a Rust diagnostic: the code Rust's
/// `lookup` gives and the parts the dumper writes.
fn type_error(e: &varde_syntax::Diagnostic) -> String {
    let args = ast_dump::message_args(&e.message);
    let sugg = match &e.suggestion {
        None => "nil".to_string(),
        Some(s) => format!(
            "Suggestion(start: {}, end: {}, replacement: {})",
            s.span.start,
            s.span.end,
            source_literal(&s.replacement)
        ),
    };
    format!(
        "TypeError(code: \"{}\", start: {}, end: {}, args: {}, suggestion: {sugg})",
        e.code(),
        e.span.start,
        e.span.end,
        if args.is_empty() {
            "no_args()".to_string()
        } else {
            list(&args)
        }
    )
}

/// The error section `compiler/type_dump.varde` writes for every checker
/// error of the corpus (code, position, arguments, suggestion, English and
/// Norwegian text) equals the Rust dumper's, and an empty library section
/// is `STD_ERRORS 0`.
#[test]
fn varde_type_error_lines_match_rust() {
    let cases = error_cases();
    let total: usize = cases.iter().map(|c| c.errors.len()).sum();
    assert!(cases.len() >= 206, "{} files with errors", cases.len());
    let chunk = cases.len().div_ceil(PARTS);
    let parts: Vec<Vec<ErrorCase>> = {
        let mut v = Vec::new();
        let mut it = cases.into_iter().peekable();
        while it.peek().is_some() {
            v.push(it.by_ref().take(chunk).collect());
        }
        v
    };
    let handles: Vec<_> = parts
        .into_iter()
        .enumerate()
        .map(|(p, part)| {
            std::thread::spawn(move || {
                let mut main = String::from(
                    "// SPDX-License-Identifier: LicenseRef-VTL-1.0\nfn no_args() -> [String] {\n    []\n}\n\nfn show(lines: [String]) {\n    for l in lines {\n        print(l)\n    }\n}\n\n",
                );
                let mut expected = String::new();
                let mut calls = String::new();
                for (i, c) in part.iter().enumerate() {
                    main.push_str(&format!("fn case{i}() {{\n    print(\"FILE {}\")\n    let source = {}\n    let errors = [\n", c.name, source_literal(&c.source)));
                    let items: Vec<String> = c.errors.iter().map(|e| format!("        {e}")).collect();
                    main.push_str(&items.join(",\n"));
                    main.push_str("\n    ]\n    show(dump_type_errors(\"ERRORS\", source, errors))\n}\n\n");
                    calls.push_str(&format!("    case{i}()\n"));
                    expected.push_str(&format!("FILE {}\n{}", c.name, c.expected));
                }
                main.push_str("fn main() {\n");
                main.push_str(&calls);
                main.push_str("    let none: [TypeError] = []\n    show(dump_type_errors(\"STD_ERRORS\", \"\", none))\n}\n");
                expected.push_str("STD_ERRORS 0\n");
                let actual = varde_driver::run(&format!("type_errors{p}"), &main, FUEL);
                (actual, expected)
            })
        })
        .collect();
    for h in handles {
        let (actual, expected) = h.join().unwrap();
        if actual != expected {
            let a: Vec<&str> = actual.lines().collect();
            let e: Vec<&str> = expected.lines().collect();
            let i = (0..a.len().max(e.len()))
                .find(|&i| a.get(i) != e.get(i))
                .unwrap();
            let file = e[..i]
                .iter()
                .rev()
                .find(|l| l.starts_with("FILE "))
                .unwrap_or(&"?");
            panic!(
                "{file}: first difference at line {}\n  Varde: {}\n  Rust:  {}",
                i + 1,
                a.get(i).unwrap_or(&"<missing>"),
                e.get(i).unwrap_or(&"<missing>")
            );
        }
    }
    println!("{total} checker errors written alike");
}
