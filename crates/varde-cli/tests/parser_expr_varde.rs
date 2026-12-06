// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V10.3.4: the expression parser in Varde (`compiler/parser_expr.varde`)
//! against Rust's `varde_syntax::parser` (plan v10.3 §12).
//!
//! Each case is a constant declaration `const X: TYPE = 0` parsed by Rust's
//! `parse_all`. The Varde driver starts a `Parser` at the type token, runs
//! `ty` and then expects `=` as Rust's `const_decl` does. Either both
//! dumps of the type (Rust's reference dumper and Varde's `AstDumper`) are
//! equal, or both first errors are.

#[allow(dead_code)] // only the type dumper is used here.
#[path = "support/ast_dump.rs"]
mod ast_dump;
#[path = "support/lex_dump.rs"]
mod lex_dump;
#[path = "support/varde_driver.rs"]
mod varde_driver;

use varde_syntax::ItemKind;

/// Fuel for one driver run: a test budget, not a limit of the code tested.
const FUEL: u64 = 100_000_000_000;

/// Number of parallel parts.
const PARTS: usize = 2;

fn hex(text: &str) -> String {
    text.bytes().map(|b| format!("{b:02x}")).collect()
}

/// A type case: the file's mode and the text of the type.
#[derive(Clone)]
struct TypeCase {
    norwegian: bool,
    ty: String,
}

impl TypeCase {
    fn head(&self) -> &'static str {
        if self.norwegian {
            "#språk norsk\nkonstant X: "
        } else {
            "const X: "
        }
    }

    fn source(&self) -> String {
        format!("{}{} = 0\n", self.head(), self.ty)
    }
}

/// Types written by hand: every branch of `ty`, `type_atom` and
/// `member_name`, and every error they report.
fn written_types() -> Vec<TypeCase> {
    let english = [
        "Int",
        "String?",
        "Int??",
        "Int????????",
        "Int?????????",
        "Int???????\u{3f}?",
        "Int??????????",
        "Int ?",
        "Int? ?",
        "[Int]",
        "[Int]?",
        "[String: Int]",
        "[String: [Int: Bool?]]",
        "[Int",
        "[Int:]",
        "[Int: String",
        "[]",
        "[: Int]",
        "(Int, String)",
        "(Int)",
        "(Int)?",
        "((Int))",
        "()",
        "(Int,)",
        "(Int String)",
        "(Int = String)",
        "() -> Int",
        "(Int, Bool) -> [Int]",
        "async () -> Int",
        "blocking (Int) throws -> Int",
        "(Int) throws -> Int",
        "async (Int)",
        "blocking ()",
        "(Int) throws",
        "async blocking () -> Int",
        "blocking async () -> Int",
        "async Int",
        "async",
        "() -> ",
        "() -> Int?",
        "(() -> Int)?",
        "a.b.C<Int, [T]>",
        "a.is",
        "a.self",
        "a.1",
        "a.",
        "a.(Int)",
        "Map<K, V>?",
        "Map<K, V,>",
        "Map<>",
        "Foo<",
        "Foo<Int",
        "Foo<Int String>",
        "Foo<Int = String>",
        "Foo<Int>>",
        "Foo<Bar<Int>>",
        "Foo<Bar<Int> >",
        ".Int",
        "123",
        "",
        "self",
        "is",
        "Int.",
        "Æøå.Π<名>",
    ];
    let norwegian = [
        "Int",
        "klokke.vent",
        "a.er?",
        "asynk () -> Int",
        "blokkerende (Int) kaster -> Int",
        "asynk (Int)",
        "(Int) kaster",
        "a.selv",
        "selv",
    ];
    let mut out: Vec<TypeCase> = english
        .iter()
        .map(|t| TypeCase {
            norwegian: false,
            ty: t.to_string(),
        })
        .collect();
    out.extend(norwegian.iter().map(|t| TypeCase {
        norwegian: true,
        ty: t.to_string(),
    }));
    // The nesting limit (100) of `nested`: under, at and over it.
    for n in [98, 99, 100, 101] {
        out.push(TypeCase {
            norwegian: false,
            ty: format!("{}Int{}", "[".repeat(n), "]".repeat(n)),
        });
        out.push(TypeCase {
            norwegian: false,
            ty: format!("{}Int{}", "(".repeat(n), ")".repeat(n)),
        });
    }
    out
}

/// Random types from the type grammar, some of them corrupted by one
/// deleted or inserted piece.
fn random_types(seed: u64, count: usize) -> Vec<TypeCase> {
    let mut state = seed;
    let mut next = move |n: usize| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((state >> 33) as usize) % n
    };
    fn gen_type(next: &mut dyn FnMut(usize) -> usize, depth: usize, out: &mut String) {
        let pick = if depth > 3 { next(2) } else { next(7) };
        match pick {
            0 | 1 => {
                const NAMES: &[&str] = &["Int", "String", "T", "Map", "a", "klokke", "Æ"];
                const MEMBERS: &[&str] = &["B", "is", "self", "vent", "Int", "x"];
                out.push_str(NAMES[next(NAMES.len())]);
                for _ in 0..next(3).saturating_sub(1) {
                    out.push('.');
                    out.push_str(MEMBERS[next(MEMBERS.len())]);
                }
                if depth <= 3 && next(3) == 0 {
                    out.push('<');
                    let n = next(3) + 1;
                    for i in 0..n {
                        if i > 0 {
                            out.push_str(", ");
                        }
                        gen_type(next, depth + 1, out);
                    }
                    out.push('>');
                }
            }
            2 => {
                out.push('[');
                gen_type(next, depth + 1, out);
                out.push(']');
            }
            3 => {
                out.push('[');
                gen_type(next, depth + 1, out);
                out.push_str(": ");
                gen_type(next, depth + 1, out);
                out.push(']');
            }
            4 => {
                out.push('(');
                for i in 0..next(4) {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    gen_type(next, depth + 1, out);
                }
                out.push(')');
            }
            _ => {
                const PREFIX: &[&str] = &["", "", "async ", "blocking "];
                out.push_str(PREFIX[next(PREFIX.len())]);
                out.push('(');
                for i in 0..next(3) {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    gen_type(next, depth + 1, out);
                }
                out.push(')');
                if next(3) == 0 {
                    out.push_str(" throws");
                }
                if next(5) != 0 {
                    out.push_str(" -> ");
                    gen_type(next, depth + 1, out);
                }
            }
        }
        match next(8) {
            0 => out.push('?'),
            1 => out.push_str("??"),
            2 => out.push_str("???"),
            3 if depth == 0 => out.push_str(" ?"),
            _ => {}
        }
    }
    // No `=`: the type would end there and Rust would go on into the value,
    // which the driver does not parse yet.
    const PIECES: &[&str] = &[
        "?", ",", ":", "]", ")", ">", "<", "->", ".", "1", "x", " ", "[", "(", "async",
    ];
    let mut out = Vec::new();
    while out.len() < count {
        let mut ty = String::new();
        gen_type(&mut next, 0, &mut ty);
        match next(4) {
            0 if !ty.is_empty() => {
                // Delete one character.
                let chars: Vec<char> = ty.chars().collect();
                let at = next(chars.len());
                ty = chars
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| *i != at)
                    .map(|(_, c)| c)
                    .collect();
            }
            1 => {
                // Insert one piece at a character boundary.
                let bounds: Vec<usize> = ty
                    .char_indices()
                    .map(|(i, _)| i)
                    .chain([ty.len()])
                    .collect();
                let at = bounds[next(bounds.len())];
                ty.insert_str(at, PIECES[next(PIECES.len())]);
            }
            _ => {}
        }
        let case = TypeCase {
            norwegian: false,
            ty,
        };
        // Lexer errors come first in Rust's list; the cases are about the
        // parser.
        if varde_syntax::lex_all(&case.source()).1.is_empty() {
            out.push(case);
        }
    }
    out
}

/// The hand-written cases the lexer reads without errors (in `just check`).
fn written_cases() -> Vec<TypeCase> {
    let mut out = written_types();
    out.retain(|c| varde_syntax::lex_all(&c.source()).1.is_empty());
    out
}

/// The random cases (in `just parser-slow`, D98).
fn random_cases() -> Vec<TypeCase> {
    random_types(0x7e57_0001, 600)
}

/// Rust's answer: the dump of the constant's type, or the first error.
fn rust_type_result(case: &TypeCase) -> String {
    let src = case.source();
    let (file, errors) = varde_syntax::parse_all(&src);
    if let Some(e) = errors.first() {
        let suggestion = e.suggestion.as_ref().map_or(String::new(), |s| {
            format!(
                "|SUG:{}:{}:{}",
                s.span.start,
                s.span.end,
                hex(&s.replacement)
            )
        });
        return format!(
            "{}|{}|{}|{}{suggestion}\n",
            e.code(),
            e.span.start,
            e.span.end,
            hex(&e.message)
        );
    }
    let ItemKind::Const(c) = &file.items[0].kind else {
        panic!("not a constant: {src:?}")
    };
    let mut d = ast_dump::Dumper::new();
    d.ty(0, "type", c.ty.as_ref().expect("a type"));
    d.out
}

const TYPE_DRIVER: &str = r#"// SPDX-License-Identifier: LicenseRef-VTL-1.0
fn feil_linje(e: ParseError) {
    var line = "\(e.code)|\(e.start)|\(e.end)|\(hex(message_text(e.code, "en", e.args)))"
    if let s = e.suggestion {
        line += "|SUG:\(s.start):\(s.end):\(hex(s.replacement))"
    }
    print(line)
}

fn sjekk(src: String, pos: Int) {
    let lexed = lex_values(src)
    let p = Parser(source: src, tokens: lexed.tokens, norwegian: lexed.norwegian)
    p.pos = pos
    do {
        let t = try p.ty()
        try p.expect("=", "'=' and a value; a constant must have a value")
        let d = AstDumper(ast: Ast(norwegian: lexed.norwegian, imports: [], items: [], nodes: p.nodes))
        for line in d.run_node(t.node, "type") {
            print(line)
        }
    } catch .failed(e) {
        feil_linje(e)
    } catch {
        print("uventet")
    }
}
"#;

fn check(tag: &str, part: &[TypeCase]) {
    let mut main = String::from(TYPE_DRIVER);
    main.push_str("\nfn main() {\n");
    let mut expected = String::new();
    let (mut dumps, mut errors) = (0, 0);
    for (i, case) in part.iter().enumerate() {
        let src = case.source();
        let (lexed, _) = varde_syntax::lex_all(&src);
        let at = case.head().len();
        let pos = lexed
            .tokens
            .iter()
            .position(|t| t.span.start >= at)
            .expect("a token at the type");
        main.push_str(&format!(
            "    print(\"--- {i}\")\n    sjekk({}, {pos})\n",
            lex_dump::source_literal(&src)
        ));
        expected.push_str(&format!("--- {i}\n"));
        let result = rust_type_result(case);
        if result.starts_with("type: ") {
            dumps += 1;
        } else {
            errors += 1;
        }
        expected.push_str(&result);
    }
    main.push_str("}\n");
    let actual = varde_driver::run(&format!("types_{tag}"), &main, FUEL);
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
            "types {tag}: first difference in case {name} ({:?}), line {}\n  Varde: {}\n  Rust:  {}",
            part.get(index).map(|c| c.source()),
            i + 1,
            a.get(i).unwrap_or(&"<missing>"),
            e.get(i).unwrap_or(&"<missing>")
        );
    }
    println!(
        "types {tag}: {} types equal ({dumps} trees, {errors} errors)",
        part.len()
    );
}

/// `ty` builds the same tree as Rust, or fails with the same first error,
/// on the hand-written types.
#[test]
fn written_types_match_rust() {
    check("written", &written_cases());
}

fn random_part(k: usize) {
    let part: Vec<TypeCase> = random_cases()
        .into_iter()
        .enumerate()
        .filter(|(i, _)| i % PARTS == k)
        .map(|(_, c)| c)
        .collect();
    check(&format!("random{k}"), &part);
}

/// `ty` against Rust on random types (one part).
#[test]
#[ignore = "large volume: run by `just parser-slow` (in `just ci`)"]
fn random_types_match_rust_0() {
    random_part(0);
}

/// `ty` against Rust on random types (the other part).
#[test]
#[ignore = "large volume: run by `just parser-slow` (in `just ci`)"]
fn random_types_match_rust_1() {
    random_part(1);
}

/// The hand-written cases reach every branch they are meant for (trees,
/// each type error, the optional limit and the nesting limit), and the
/// random cases give many trees and many errors.
#[test]
fn type_cases_cover_the_parser() {
    let written: Vec<String> = written_cases().iter().map(rust_type_result).collect();
    let text = written.concat();
    for needle in [
        "Type.Named",
        "Type.Array",
        "Type.Dict",
        "Type.Tuple",
        "Type.Fn",
        "Type.Optional",
        "is_async=true",
        "blocking=true",
        "throws=true",
        &hex("too many '?' on one type (limit 8)"),
        &hex("expected '->' and a result type"),
        &hex("expected a type"),
        &hex("expected ']'"),
        &hex("expected ',' or ')'"),
        &hex("expected ',' or '>'"),
        &hex("code is nested too deeply (limit 100)"),
        &hex("expected '=' and a value; a constant must have a value"),
        &hex("expected '(' to start the parameter types of a function type"),
    ] {
        assert!(text.contains(needle), "no case gives {needle}");
    }
    let random: Vec<String> = random_cases().iter().map(rust_type_result).collect();
    let trees = random.iter().filter(|r| r.starts_with("type: ")).count();
    let errors = random.len() - trees;
    println!(
        "{} written and {} random type cases; random: {trees} trees, {errors} errors",
        written.len(),
        random.len()
    );
    assert!(
        trees >= 200 && errors >= 150,
        "{trees} trees, {errors} errors"
    );
}
