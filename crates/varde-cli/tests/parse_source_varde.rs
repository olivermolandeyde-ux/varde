// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V10.3.4: whole files through the Varde parser's real entry,
//! `parse_source` (`compiler/parse.varde`), against Rust's `parse_all`
//! (plan v10.3 §12).
//!
//! For each file the Varde driver prints `dump_errors` and `dump_ast` of
//! `parse_source`, and every violation of the arena invariants
//! (`check_ast`). Rust's side is `dump_parse` from the reference dumper.
//! The dumps must be equal line for line: the whole error list (codes,
//! positions, arguments, suggestions, both languages) and the whole tree.
//!
//! The files hold only constants and imports: the other declarations come
//! in V10.3.5 (plan §12, "`const` is brought forward").

#[allow(dead_code)] // only `dump_parse` and `features` are used here.
#[path = "support/ast_dump.rs"]
mod ast_dump;
#[path = "support/body_cases.rs"]
mod body_cases;
#[allow(dead_code)] // only `big_stack` is used here.
#[path = "support/corpus.rs"]
mod corpus;
#[path = "support/lex_dump.rs"]
mod lex_dump;
#[path = "support/varde_driver.rs"]
mod varde_driver;

use body_cases::Case;
use std::collections::BTreeSet;

/// Fuel for one driver run: a test budget, not a limit of the code tested.
const FUEL: u64 = 200_000_000_000;

/// Constants per generated file.
const PER_FILE: usize = 24;

/// Number of parallel parts of the random corpus.
const PARTS: usize = 2;

const DRIVER: &str = r#"// SPDX-License-Identifier: LicenseRef-VTL-1.0
fn sjekk(src: String) {
    let parsed = parse_source(src)
    for line in dump_errors(src, parsed.errors) {
        print(line)
    }
    for line in dump_ast(parsed.ast) {
        print(line)
    }
    // Error tokens may have empty leaves (plan §5.8, I5 and I7).
    let lexed = lex_values(src)
    var error_spans: [Span] = []
    for t in lexed.tokens {
        match t.kind {
            .feil => error_spans.leggTil(Span(start: t.start, end: t.end))
            _ => {}
        }
    }
    for problem in check_ast(parsed.ast, src.bytes.antall, error_spans) {
        print("INVARIANT \(problem)")
    }
}
"#;

/// A named source file.
struct File {
    name: String,
    source: String,
}

/// Runs every file through Varde's `parse_source` in one driver and
/// compares with Rust's `dump_parse`.
fn check(tag: &str, files: &[File]) {
    let mut main = String::from(DRIVER);
    main.push_str("\nfn main() {\n");
    let mut expected = String::new();
    let mut errors = 0;
    let mut lines = 0;
    for (i, f) in files.iter().enumerate() {
        main.push_str(&format!(
            "    print(\"--- {i}\")\n    sjekk({})\n",
            lex_dump::source_literal(&f.source)
        ));
        expected.push_str(&format!("--- {i}\n"));
        let dump = ast_dump::dump_parse(&f.source);
        errors += dump.lines().filter(|l| l.starts_with("ERR ")).count();
        lines += f.source.lines().count();
        expected.push_str(&dump);
    }
    main.push_str("}\n");
    let actual = varde_driver::run(&format!("parse_{tag}"), &main, FUEL);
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
        let index: usize = name.trim_start_matches("--- ").parse().unwrap_or(0);
        panic!(
            "{tag}: first difference in file {} ({:?}), line {}\n  Varde: {}\n  Rust:  {}",
            files.get(index).map_or("?", |f| f.name.as_str()),
            files.get(index).map(|f| f.source.as_str()),
            i + 1,
            a.get(i).unwrap_or(&"<missing>"),
            e.get(i).unwrap_or(&"<missing>")
        );
    }
    println!(
        "{tag}: {} files equal ({lines} lines, {errors} errors)",
        files.len()
    );
}

/// The cases as files of `PER_FILE` constants each, English and Norwegian
/// apart (a file has one mode).
fn as_files(prefix: &str, cases: &[Case]) -> Vec<File> {
    let mut out = Vec::new();
    for norwegian in [false, true] {
        let group: Vec<&Case> = cases.iter().filter(|c| c.norwegian == norwegian).collect();
        for (k, chunk) in group.chunks(PER_FILE).enumerate() {
            let (head, kw) = if norwegian {
                ("#språk norsk\n", "konstant")
            } else {
                ("", "const")
            };
            let mut source = String::from(head);
            for (i, c) in chunk.iter().enumerate() {
                if c.expr {
                    source.push_str(&format!("{kw} C{i} = {}\n", c.text));
                } else {
                    source.push_str(&format!("{kw} C{i}: {} = 0\n", c.text));
                }
            }
            let mode = if norwegian { "no" } else { "en" };
            out.push(File {
                name: format!("{prefix}_{mode}_{k}"),
                source,
            });
        }
    }
    out
}

/// Whole files written by hand: imports, attributes, `pub`, recovery
/// between declarations (P1, P5, P6, P10), lexer errors merged with parser
/// errors (M1-M4), E0006 in the main stream and in an interpolation, and
/// the file's mode.
fn written_files() -> Vec<File> {
    let many_errors: String = (0..60).map(|i| format!("const E{i} = )\n")).collect();
    let many_lexer_errors: String = (0..60).map(|i| format!("const L{i} = 1 § 2\n")).collect();
    let texts: Vec<(&str, String)> = vec![
        ("empty", String::new()),
        ("comments_only", "// a\n/* b */\n".into()),
        ("one_const", "const A = 1\n".into()),
        ("typed_const", "const A: Int = 1\n".into()),
        ("pub_const", "pub const A = 1\n".into()),
        ("attr_const", "@inline\n@x(1, n: 2)\nconst A = 1\n".into()),
        ("attr_space", "@x (1)\nconst A = 1\n".into()),
        (
            "imports",
            "import a\nimport a.b.c\nimport a as b\nconst A = 1\n".into(),
        ),
        (
            "import_errors",
            "import\nimport a.\nimport a as\nimport 1\nconst A = 1\n".into(),
        ),
        ("import_sep", "import a b\nconst A = 1\n".into()),
        ("import_after_const", "const A = 1\nimport a\n".into()),
        ("p1_skip", "const A = )\nconst B = 2\n".into()),
        (
            "p1_skip_brackets",
            "const A = f(\n1,\n)\n)\nconst B = 2\n".into(),
        ),
        ("p1_open_brace", "const A = {\nconst B = 2\n".into()),
        ("p1_open_paren", "const A = (1,\nconst B = 2\n".into()),
        (
            "p1_brace_after_error",
            "const A = ) {\nconst B = 2\n}\nconst C = 3\n".into(),
        ),
        ("p1_pub", "const A = )\npub const B = 2\n".into()),
        ("p1_attr", "const A = )\n@x\nconst B = 2\n".into()),
        ("import_junk", "import 1 2\nimport b\nconst A = 1\n".into()),
        ("p5_sep", "const A = 1 const B = 2\n".into()),
        ("p5_hint", "const A = 1 retrun 2\nconst B = 3\n".into()),
        (
            "p5_norwegian_hint",
            "const A = 1 hvis 2\nconst B = 3\n".into(),
        ),
        ("p6_pub", "const A = {\nlet a = 1\npub const B = 2\n".into()),
        (
            "p6_attr",
            "const A = {\nlet a = 1\n@x\nconst B = 2\n".into(),
        ),
        ("p6_import", "const A = {\nlet a = 1\nimport b\n".into()),
        ("p7_eof", "const A = {\nlet a = 1\n".into()),
        (
            "mistyped_decl",
            "const A = )\ncnost B = 2\nconst C = 3\n".into(),
        ),
        ("mistyped_word", "cosnt A = 1\n".into()),
        ("not_a_declaration", "1 + 2\nconst A = 1\n".into()),
        (
            "const_errors",
            "const = 1\nconst A\nconst A: = 1\nconst A Int = 1\nconst A = \nconst B = 2\n".into(),
        ),
        ("lexer_same_line", "const A = 1 § 2\nconst B = )\n".into()),
        ("lexer_and_parser", "const A = § )\nconst B = )\n".into()),
        ("float_overflow", "const A = 1e999\nconst B = 2\n".into()),
        (
            "float_overflow_interp",
            "const A = \"\\(1e999)\"\nconst B = 2\n".into(),
        ),
        (
            "float_overflow_both",
            "const A = \"\\(1e999)\" + 1e999\n".into(),
        ),
        (
            "unterminated_string",
            "const A = \"abc\nconst B = 2\n".into(),
        ),
        (
            "bad_interp",
            "const A = \"\\(1 +)\"\nconst B = \"\\(a b)\"\n".into(),
        ),
        ("too_many_errors", many_errors),
        ("too_many_lexer_errors", many_lexer_errors),
        (
            "norwegian",
            "#språk norsk\nkonstant A = sann\nkonstant B = hvis a { 1 } ellers { 2 }\n".into(),
        ),
        (
            "norwegian_english_words",
            "#språk norsk\nconst A = true\n".into(),
        ),
        ("english_norwegian_word", "konstant A = 1\n".into()),
        ("bom", "\u{feff}const A = 1\n".into()),
        ("crlf", "const A = 1\r\nconst B = 2\r\n".into()),
        ("semicolons", "const A = 1; const B = 2;\n".into()),
        ("no_newline_at_end", "const A = 1".into()),
        ("unicode_columns", "const Æøå = \"名前\" + )\n".into()),
        ("deep_block_eof", "const A = { { { {\n".into()),
        ("closing_brace", "}\nconst A = 1\n".into()),
        ("stray_tokens", ") ] }\nconst A = 1\n".into()),
    ];
    texts
        .into_iter()
        .map(|(name, source)| File {
            name: name.to_string(),
            source,
        })
        .collect()
}

/// The body corpus of plan §12: every hand-written type, expression and
/// block case as constants in whole files, with and without errors.
fn body_corpus() -> Vec<File> {
    let mut cases = body_cases::written_types();
    cases.extend(body_cases::written_exprs());
    cases.extend(body_cases::written_blocks());
    // Lexer errors inside a body become error expressions (P9); the case
    // lists above leave them out, since one constant per driver call
    // cannot merge lexer and parser errors.
    for text in ["1 § 2", "1e999", "f(§)", "[1, 0x]", "{ let a = § }"] {
        cases.push(Case::expr(false, text));
        cases.push(Case::expr(true, text));
    }
    as_files("body", &cases)
}

/// Whole files written by hand: the file loop, imports and the merging of
/// lexer and parser errors.
#[test]
fn parse_source_files_match_rust() {
    corpus::big_stack(|| check("files", &written_files()));
}

/// A fixed sample of the body corpus (every fourth file of each mode) for
/// `just check`; the whole corpus runs in `just parser-slow` (D98).
#[test]
fn parse_body_corpus_sample_matches_rust() {
    corpus::big_stack(|| {
        let files: Vec<File> = body_corpus()
            .into_iter()
            .filter(|f| {
                let k: usize = f.name.rsplit('_').next().unwrap().parse().unwrap();
                k.is_multiple_of(4)
            })
            .collect();
        assert!(files.iter().any(|f| f.source.starts_with("#språk norsk")));
        check("body_sample", &files);
    });
}

/// Plan §12, V10.3.4: a synthetic corpus of files with only constants
/// (at least 600 lines) gives the same tree and error list as Rust.
#[test]
#[ignore = "large volume: run by `just parser-slow` (in `just ci`)"]
fn parse_body_corpus_matches_rust() {
    corpus::big_stack(|| {
        let files = body_corpus();
        let lines: usize = files.iter().map(|f| f.source.lines().count()).sum();
        assert!(lines >= 600, "the body corpus has only {lines} lines");
        check("body", &files);
    });
}

fn random_part(k: usize) {
    let mut cases = body_cases::random_types(0x7e57_0011, 300);
    cases.extend(body_cases::random_exprs(0x7e57_0012, 300));
    cases.extend(body_cases::random_blocks(0x7e57_0013, 200));
    let files: Vec<File> = as_files("random", &cases)
        .into_iter()
        .enumerate()
        .filter(|(i, _)| i % PARTS == k)
        .map(|(_, f)| f)
        .collect();
    check(&format!("random{k}"), &files);
}

/// Random constants as whole files (one part).
#[test]
#[ignore = "large volume: run by `just parser-slow` (in `just ci`)"]
fn parse_random_files_match_rust_0() {
    corpus::big_stack(|| random_part(0));
}

/// Random constants as whole files (the other part).
#[test]
#[ignore = "large volume: run by `just parser-slow` (in `just ci`)"]
fn parse_random_files_match_rust_1() {
    corpus::big_stack(|| random_part(1));
}

/// Plan §12, V10.3.4: an overflowing float in an interpolation is a parse
/// error that drops the constant (P11); in the main stream it is a lexer
/// error, and the constant is kept with an error expression (P9). Both
/// are compared with Rust in `parse_source_files_match_rust`; this test
/// pins the difference itself in the Rust dumps it is compared with.
#[test]
fn float_overflow_in_interpolation_is_a_parse_error() {
    let inside = ast_dump::dump_parse("const A = \"\\(1e999)\"\n");
    let outside = ast_dump::dump_parse("const A = 1e999\n");
    assert!(inside.contains("ERR E0006"), "{inside}");
    assert!(
        !inside.contains("item[0]"),
        "the constant is dropped: {inside}"
    );
    assert!(outside.contains("ERR E0006"), "{outside}");
    assert!(
        outside.contains("Expr.Error"),
        "the constant is kept: {outside}"
    );
    let files: Vec<File> = ["const A = \"\\(1e999)\"\n", "const A = 1e999\n"]
        .iter()
        .map(|s| File {
            name: s.to_string(),
            source: s.to_string(),
        })
        .collect();
    corpus::big_stack(move || check("float_overflow", &files));
}

/// Plan §12, V10.3.4 (`ast_variants_covered_by_corpus` extended): the body
/// corpus alone exercises every variant of the body grammar: `ExprKind`,
/// `PatternKind`, `TypeExpr`, `Stmt`, `UnOp`, `BinOp`, `AssignOp` and
/// `Cond`, as Rust's reference dumper records them.
#[test]
fn body_corpus_covers_body_variants() {
    corpus::big_stack(|| {
        let mut seen = BTreeSet::new();
        for f in body_corpus() {
            let (file, _) = varde_syntax::parse_all(&f.source);
            seen.extend(ast_dump::features(&file));
        }
        let wanted: Vec<String> =
            ast_dump::ast_universe(include_str!("../../varde-syntax/src/ast.rs"))
                .into_iter()
                .filter(|f| {
                    [
                        "ExprKind::",
                        "PatternKind::",
                        "TypeExpr::",
                        "Stmt::",
                        "UnOp::",
                        "BinOp::",
                        "AssignOp::",
                        "Cond::",
                    ]
                    .iter()
                    .any(|p| f.starts_with(p))
                })
                .collect();
        let missing: Vec<&String> = wanted.iter().filter(|f| !seen.contains(*f)).collect();
        println!(
            "body corpus covers {} of {} body features",
            wanted.len() - missing.len(),
            wanted.len()
        );
        assert!(
            missing.is_empty(),
            "body features without a case: {missing:?}"
        );
    });
}
