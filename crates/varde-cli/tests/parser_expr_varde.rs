// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V10.3.4: the expression parser in Varde (`compiler/parser_expr.varde`)
//! against Rust's `varde_syntax::parser` (plan v10.3 §12).
//!
//! Each case is a constant declaration `const X: TYPE = 0` parsed by Rust's
//! `parse_all`. The Varde driver starts a `Parser` at the type token, runs
//! `ty` and then expects `=` as Rust's `const_decl` does. Either both
//! dumps of the type (Rust's reference dumper and Varde's `AstDumper`) are
//! equal, or both first errors are.

#[allow(dead_code)] // only the type and expression dumpers are used here.
#[path = "support/ast_dump.rs"]
mod ast_dump;
#[allow(dead_code)] // only `big_stack` is used here.
#[path = "support/corpus.rs"]
mod corpus;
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

/// A case: the file's mode, and the text of a type (`const X: TEXT = 0`)
/// or of an expression (`const X = TEXT`).
#[derive(Clone)]
struct Case {
    norwegian: bool,
    text: String,
    expr: bool,
}

impl Case {
    fn ty(norwegian: bool, text: impl Into<String>) -> Case {
        Case {
            norwegian,
            text: text.into(),
            expr: false,
        }
    }

    fn expr(norwegian: bool, text: impl Into<String>) -> Case {
        Case {
            norwegian,
            text: text.into(),
            expr: true,
        }
    }

    fn head(&self) -> &'static str {
        match (self.norwegian, self.expr) {
            (true, false) => "#språk norsk\nkonstant X: ",
            (false, false) => "const X: ",
            (true, true) => "#språk norsk\nkonstant X = ",
            (false, true) => "const X = ",
        }
    }

    fn source(&self) -> String {
        if self.expr {
            format!("{}{}\n", self.head(), self.text)
        } else {
            format!("{}{} = 0\n", self.head(), self.text)
        }
    }
}

/// Types written by hand: every branch of `ty`, `type_atom` and
/// `member_name`, and every error they report.
fn written_types() -> Vec<Case> {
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
    let mut out: Vec<Case> = english
        .iter()
        .map(|t| Case::ty(false, t.to_string()))
        .collect();
    out.extend(norwegian.iter().map(|t| Case::ty(true, t.to_string())));
    // The nesting limit (100) of `nested`: under, at and over it.
    for n in [98, 99, 100, 101] {
        out.push(Case::ty(
            false,
            format!("{}Int{}", "[".repeat(n), "]".repeat(n)),
        ));
        out.push(Case::ty(
            false,
            format!("{}Int{}", "(".repeat(n), ")".repeat(n)),
        ));
    }
    out
}

/// Random types from the type grammar, some of them corrupted by one
/// deleted or inserted piece.
fn random_types(seed: u64, count: usize) -> Vec<Case> {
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
        let case = Case::ty(false, ty);
        // Lexer errors come first in Rust's list; the cases are about the
        // parser.
        if varde_syntax::lex_all(&case.source()).1.is_empty() {
            out.push(case);
        }
    }
    out
}

/// Expressions written by hand: every branch of `expr` down to `primary`
/// (without the forms that hold blocks), every precedence level and every
/// error these functions report.
fn written_exprs() -> Vec<Case> {
    let english = [
        // literals and names
        "0",
        "42",
        "0xFF",
        "0b101",
        "0o17",
        "18446744073709551615",
        "1_000",
        "1.5",
        "1e10",
        "0.1",
        "2.5e-3",
        "1.7976931348623157e308",
        "4.9e-324",
        "true",
        "false",
        "nil",
        "self",
        "x",
        "æøå",
        "名前",
        // strings and interpolation
        r#""abc""#,
        r#""""#,
        r#""a\(b)c""#,
        r#""\(1 + 2)""#,
        r#""\(a)\(b)""#,
        r#""\(f(x: "y\(z)"))""#,
        r#""\(a b)""#,
        r#""\()""#,
        r#""\(1e999)""#,
        r#""\(1e308 * 10)""#,
        r#""\(a,)""#,
        r#""\((1, 2))""#,
        // parentheses, tuples, lists, dictionaries
        "(1)",
        "(1,)",
        "()",
        "(1, 2)",
        "((1))",
        "(1, 2,)",
        "(1 2)",
        "(1",
        "(,)",
        "[]",
        "[:]",
        "[1]",
        "[1, 2]",
        "[1,]",
        "[1: 2]",
        "[1: 2, 3: 4]",
        "[1: 2,]",
        "[1 2]",
        "[1: 2 3]",
        "[1, 2: 3]",
        "[1: 2, 3]",
        "[:",
        "[: 1]",
        "[1:]",
        "[1",
        "[[1], [2: 3]]",
        ".a",
        ".is",
        ".self",
        ".",
        ".1",
        // unary
        "-1",
        "!x",
        "~x",
        "await f()",
        "comptime f()",
        "try f()",
        "try? f()",
        "try! f()",
        "try ?f",
        "try !f",
        "- -1",
        "!!x",
        "-",
        "try",
        "await",
        "-x.y",
        "-a[0]",
        "!a!",
        // binary, precedence and associativity
        "1 + 2 * 3",
        "1 * 2 + 3",
        "1 - 2 - 3",
        "a ?? b ?? c",
        "a || b && c",
        "a && b || c",
        "a == b",
        "a != b",
        "a < b",
        "a <= b",
        "a > b",
        "a >= b",
        "a == b == c",
        "a < b < c",
        "a < b == c",
        "a..<b",
        "a...b",
        "a..<b..<c",
        "a...b...c",
        "a == b..<c",
        "a..<b == c",
        "a | b",
        "a ^ b",
        "a & b",
        "a << b",
        "a >> b",
        "a > > b",
        "a >>= b",
        "a & b | c ^ d",
        "a | b & c",
        "a + b << c",
        "a * b % c / d",
        "a ?? b || c",
        "a || b ?? c",
        "1 +",
        "+ 1",
        "a +* b",
        "a..b",
        "a * -b",
        "a - -b",
        "a + b * c - d / e % f",
        // `as` and `is`
        "a as T",
        "a as? T",
        "a as ? T",
        "a as T as U",
        "a + b as T",
        "-a as T",
        "a as T + b",
        "a is T",
        "a is T is U",
        "a is T == b",
        "a == b is T",
        "a is T && b",
        "a < b is T",
        "a as T?",
        "a as [Int: String]",
        "a is",
        "a as",
        "a as 1",
        "a is T?",
        "a ?? b as T",
        // postfix
        "f()",
        "f(1, 2)",
        "f(x: 1, y: 2)",
        "f(x: 1 2)",
        "f(1",
        "f(1,)",
        "f(,)",
        "f(x:)",
        "f(x 1)",
        "f(1 = 2)",
        "a.b",
        "a.b.c",
        "a?.b",
        "a?.0",
        "a.0",
        "a.0x1",
        "a.is",
        "a.self",
        "a.vent",
        "a.",
        "a?.",
        "a.(1)",
        "a[0]",
        "a[0][1]",
        "a[",
        "a[]",
        "a[0",
        "a[0, 1]",
        "a!",
        "a !",
        "a!.b",
        "a!!",
        "f(x)(y)",
        "a.b(c)[d]!",
        "a?.b?.c",
        "f(g(h(1)))",
        "a .b",
        "a. b",
        // line breaks
        "a\n.b",
        "f(\n1,\n2\n)",
        "[\n1,\n2\n]",
        "a +\nb",
        "(a\n+ b)",
        "[a\n: b]",
        "f(x:\n1)",
        "a[\n0\n]",
        // the end of the item
        "1 2",
        "a b",
        "x;",
        "f() g()",
        "a = b",
    ];
    let norwegian = [
        "sann",
        "usann",
        "ingen",
        "selv",
        "prøv f()",
        "prøv? f()",
        "vent f()",
        "a som T",
        "a som? T",
        "a er T",
        "a.vent",
        "klokke.er",
        r#""\(selv)""#,
    ];
    let mut out: Vec<Case> = english.iter().map(|t| Case::expr(false, *t)).collect();
    out.extend(norwegian.iter().map(|t| Case::expr(true, *t)));
    out
}

/// Expressions at the nesting and height limits. They are long, so they
/// run in `just parser-slow` (D98).
fn limit_exprs() -> Vec<Case> {
    let mut out = Vec::new();
    // The nesting limit (100): parentheses, unary operators, lists.
    for n in [98, 99, 100, 101] {
        out.push(Case::expr(
            false,
            format!("{}1{}", "(".repeat(n), ")".repeat(n)),
        ));
        out.push(Case::expr(false, format!("{}1", "-".repeat(n))));
        out.push(Case::expr(
            false,
            format!("{}1{}", "[".repeat(n), "]".repeat(n)),
        ));
    }
    // The height limit (1000): long chains of `+`, calls and members.
    for n in [998, 999, 1000, 1001] {
        out.push(Case::expr(false, vec!["1"; n].join(" + ")));
        out.push(Case::expr(false, format!("a{}", ".b".repeat(n))));
        out.push(Case::expr(false, format!("f{}", "()".repeat(n))));
    }
    out
}

/// Random expressions from the expression grammar without blocks, some of
/// them corrupted by one deleted or inserted piece.
fn random_exprs(seed: u64, count: usize) -> Vec<Case> {
    let mut state = seed;
    let mut next = move |n: usize| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((state >> 33) as usize) % n
    };
    fn atom(next: &mut dyn FnMut(usize) -> usize, depth: usize, out: &mut String) {
        const ATOMS: &[&str] = &[
            "a", "b", "x", "æ", "0", "1", "42", "0xFF", "1.5", "2e3", "true", "false", "nil",
            "self", ".a", r#""s""#,
        ];
        let pick = if depth > 3 { 0 } else { next(8) };
        match pick {
            0..=2 => out.push_str(ATOMS[next(ATOMS.len())]),
            3 => {
                out.push('(');
                let n = next(3);
                for i in 0..n {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    expr(next, depth + 1, out);
                }
                if n == 1 && next(2) == 0 {
                    out.push(',');
                }
                if n == 0 {
                    expr(next, depth + 1, out);
                }
                out.push(')');
            }
            4 => {
                out.push('[');
                for i in 0..next(3) {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    expr(next, depth + 1, out);
                }
                out.push(']');
            }
            5 => {
                out.push('[');
                let n = next(3);
                if n == 0 {
                    out.push(':');
                }
                for i in 0..n {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    expr(next, depth + 1, out);
                    out.push_str(": ");
                    expr(next, depth + 1, out);
                }
                out.push(']');
            }
            6 => {
                out.push_str("\"t\\(");
                expr(next, depth + 1, out);
                out.push_str(")\"");
            }
            _ => {
                const PREFIX: &[&str] = &["-", "!", "~", "try ", "try? ", "await "];
                out.push_str(PREFIX[next(PREFIX.len())]);
                atom(next, depth + 1, out);
            }
        }
        // Postfix operators.
        for _ in 0..next(3) {
            match next(6) {
                0 => {
                    out.push('(');
                    for i in 0..next(3) {
                        if i > 0 {
                            out.push_str(", ");
                        }
                        if next(2) == 0 {
                            out.push_str("n: ");
                        }
                        expr(next, depth + 1, out);
                    }
                    out.push(')');
                }
                1 => out.push_str(".m"),
                2 => out.push_str("?.m"),
                3 => out.push_str(".0"),
                4 => {
                    out.push('[');
                    expr(next, depth + 1, out);
                    out.push(']');
                }
                _ => out.push('!'),
            }
        }
    }
    fn expr(next: &mut dyn FnMut(usize) -> usize, depth: usize, out: &mut String) {
        const OPS: &[&str] = &[
            "??", "||", "&&", "==", "!=", "<", "<=", ">", ">=", "..<", "...", "|", "^", "&", "<<",
            ">>", "+", "-", "*", "/", "%",
        ];
        atom(next, depth, out);
        let terms = if depth > 2 { 0 } else { next(4) };
        for _ in 0..terms {
            match next(8) {
                0 => out.push_str(" as T"),
                1 => out.push_str(" is T"),
                _ => {
                    out.push(' ');
                    out.push_str(OPS[next(OPS.len())]);
                    out.push(' ');
                    atom(next, depth + 1, out);
                }
            }
        }
    }
    // No `=` or `{`: the first starts an assignment that Rust reads as an
    // error in the item, the second a block form not ported yet.
    const PIECES: &[&str] = &[
        "?", ",", ":", "]", ")", "[", "(", ".", "1", "x", " ", "-", "+", "!", "as", "is", "?.",
        "\"",
    ];
    let mut out = Vec::new();
    while out.len() < count {
        let mut text = String::new();
        expr(&mut next, 0, &mut text);
        match next(4) {
            0 if !text.is_empty() => {
                let chars: Vec<char> = text.chars().collect();
                let at = next(chars.len());
                text = chars
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| *i != at)
                    .map(|(_, c)| c)
                    .collect();
            }
            1 => {
                let bounds: Vec<usize> = text
                    .char_indices()
                    .map(|(i, _)| i)
                    .chain([text.len()])
                    .collect();
                let at = bounds[next(bounds.len())];
                text.insert_str(at, PIECES[next(PIECES.len())]);
            }
            _ => {}
        }
        let case = Case::expr(false, text);
        if usable(&case) {
            out.push(case);
        }
    }
    out
}

/// A case the driver can follow: the lexer reads it without errors, it has
/// no block form (not ported yet), and Rust does not go on to a second
/// item after the constant (the driver parses one).
fn usable(case: &Case) -> bool {
    let src = case.source();
    let (lexed, lex_errors) = varde_syntax::lex_all(&src);
    if !lex_errors.is_empty() {
        return false;
    }
    let blocks = lexed.tokens.iter().any(|t| {
        matches!(
            t.kind,
            varde_syntax::TokenKind::Sym("{" | "if" | "match" | "do")
        )
    });
    if blocks {
        return false;
    }
    let (file, _) = varde_syntax::parse_all(&src);
    match file.items.first() {
        Some(item) => !lexed.tokens.iter().any(|t| {
            t.span.start >= item.span.end && t.nl_before && t.kind != varde_syntax::TokenKind::Eof
        }),
        None => true,
    }
}

/// The hand-written cases the lexer reads without errors (in `just check`).
fn written_cases() -> Vec<Case> {
    let mut out = written_types();
    out.retain(|c| varde_syntax::lex_all(&c.source()).1.is_empty());
    out
}

/// The hand-written expressions the driver can follow (in `just check`).
fn written_expr_cases() -> Vec<Case> {
    written_exprs().into_iter().filter(usable).collect()
}

/// The limit cases the driver can follow (in `just parser-slow`).
fn limit_expr_cases() -> Vec<Case> {
    limit_exprs().into_iter().filter(usable).collect()
}

/// The random expressions (in `just parser-slow`, D98).
fn random_expr_cases() -> Vec<Case> {
    random_exprs(0x7e57_0002, 600)
}

/// The random cases (in `just parser-slow`, D98).
fn random_cases() -> Vec<Case> {
    random_types(0x7e57_0001, 600)
}

/// Rust's answer: the dump of the constant's type or value, or the first
/// error.
fn rust_result(case: &Case) -> String {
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
    if case.expr {
        d.expr(0, "value", &c.value);
    } else {
        d.ty(0, "type", c.ty.as_ref().expect("a type"));
    }
    d.out
}

const DRIVER: &str = r#"// SPDX-License-Identifier: LicenseRef-VTL-1.0
fn feil_linje(e: ParseError) {
    var line = "\(e.code)|\(e.start)|\(e.end)|\(hex(message_text(e.code, "en", e.args)))"
    if let s = e.suggestion {
        line += "|SUG:\(s.start):\(s.end):\(hex(s.replacement))"
    }
    print(line)
}

fn dump_node(p: Parser, norwegian: Bool, node: Int, label: String) {
    let d = AstDumper(ast: Ast(norwegian: norwegian, imports: [], items: [], nodes: p.nodes))
    for line in d.run_node(node, label) {
        print(line)
    }
}

// A type, then `=` as in Rust's `const_decl`.
fn sjekk_type(src: String, pos: Int) {
    let lexed = lex_values(src)
    let p = Parser(source: src, tokens: lexed.tokens, norwegian: lexed.norwegian)
    p.pos = pos
    do {
        let t = try p.ty()
        try p.expect("=", "'=' and a value; a constant must have a value")
        dump_node(p, lexed.norwegian, t.node, "type")
    } catch .failed(e) {
        feil_linje(e)
    } catch {
        print("uventet")
    }
}

// A value, then the end of the item as in Rust's `file` (`sep(false)`).
fn sjekk_uttrykk(src: String, pos: Int) {
    let lexed = lex_values(src)
    let p = Parser(source: src, tokens: lexed.tokens, norwegian: lexed.norwegian)
    p.pos = pos
    do {
        let e = try p.expr()
        try p.sep(false)
        dump_node(p, lexed.norwegian, e.node, "value")
    } catch .failed(e) {
        feil_linje(e)
    } catch {
        print("uventet")
    }
}
"#;

fn check(tag: &str, part: &[Case]) {
    let mut main = String::from(DRIVER);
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
            .expect("a token at the type or value");
        let driver = if case.expr {
            "sjekk_uttrykk"
        } else {
            "sjekk_type"
        };
        main.push_str(&format!(
            "    print(\"--- {i}\")\n    {driver}({}, {pos})\n",
            lex_dump::source_literal(&src)
        ));
        expected.push_str(&format!("--- {i}\n"));
        let result = rust_result(case);
        if result.starts_with("type: ") || result.starts_with("value: ") {
            dumps += 1;
        } else {
            errors += 1;
        }
        expected.push_str(&result);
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
            "{tag}: first difference in case {name} ({:?}), line {}\n  Varde: {}\n  Rust:  {}",
            part.get(index).map(|c| c.source()),
            i + 1,
            a.get(i).unwrap_or(&"<missing>"),
            e.get(i).unwrap_or(&"<missing>")
        );
    }
    println!(
        "{tag}: {} cases equal ({dumps} trees, {errors} errors)",
        part.len()
    );
}

/// `ty` builds the same tree as Rust, or fails with the same first error,
/// on the hand-written types.
#[test]
fn written_types_match_rust() {
    check("types_written", &written_cases());
}

fn random_part(k: usize) {
    let part: Vec<Case> = random_cases()
        .into_iter()
        .enumerate()
        .filter(|(i, _)| i % PARTS == k)
        .map(|(_, c)| c)
        .collect();
    check(&format!("types_random{k}"), &part);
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
    let written: Vec<String> = written_cases().iter().map(rust_result).collect();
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
    let random: Vec<String> = random_cases().iter().map(rust_result).collect();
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

/// `expr` builds the same tree as Rust, or fails with the same first
/// error, on the hand-written expressions.
#[test]
fn written_exprs_match_rust() {
    corpus::big_stack(|| check("exprs_written", &written_expr_cases()));
}

/// `expr` against Rust at the nesting limit (100) and the height limit
/// (1 000).
#[test]
#[ignore = "long expressions: run by `just parser-slow` (in `just ci`)"]
fn limit_exprs_match_rust() {
    corpus::big_stack(|| check("exprs_limits", &limit_expr_cases()));
}

fn random_expr_part(k: usize) {
    let part: Vec<Case> = random_expr_cases()
        .into_iter()
        .enumerate()
        .filter(|(i, _)| i % PARTS == k)
        .map(|(_, c)| c)
        .collect();
    check(&format!("exprs_random{k}"), &part);
}

/// `expr` against Rust on random expressions (one part).
#[test]
#[ignore = "large volume: run by `just parser-slow` (in `just ci`)"]
fn random_exprs_match_rust_0() {
    corpus::big_stack(|| random_expr_part(0));
}

/// `expr` against Rust on random expressions (the other part).
#[test]
#[ignore = "large volume: run by `just parser-slow` (in `just ci`)"]
fn random_exprs_match_rust_1() {
    corpus::big_stack(|| random_expr_part(1));
}

/// The hand-written expressions reach every variant without blocks, every
/// operator and every error of `expr` .. `primary`; the random ones give
/// many trees and many errors.
#[test]
fn expr_cases_cover_the_parser() {
    corpus::big_stack(expr_coverage);
}

fn expr_coverage() {
    let mut cases = written_expr_cases();
    cases.extend(limit_expr_cases());
    let written: Vec<String> = cases.iter().map(rust_result).collect();
    let text = written.concat();
    let mut needles: Vec<String> = [
        "Expr.Int",
        "Expr.Float",
        "Expr.Str",
        "Expr.Bool",
        "Expr.Nil",
        "Expr.SelfRef",
        "Expr.Ident",
        "Expr.Paren",
        "Expr.Tuple",
        "Expr.Array",
        "Expr.Dict",
        "Expr.ImplicitMember",
        "Expr.Unary",
        "Expr.Binary",
        "Expr.Cast",
        "Expr.Is",
        "Expr.Call",
        "Expr.Index",
        "Expr.Member",
        "Expr.OptMember",
        "Expr.Force",
        "Interp",
        "optional=true",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    for op in [
        "Neg", "Not", "BitNot", "Await", "Try", "TryOpt", "TryForce", "Comptime",
    ] {
        needles.push(format!("op={op}\n"));
    }
    for op in [
        "Coalesce",
        "Or",
        "And",
        "Eq",
        "Ne",
        "Lt",
        "Le",
        "Gt",
        "Ge",
        "RangeExcl",
        "RangeIncl",
        "BitOr",
        "BitXor",
        "BitAnd",
        "Shl",
        "Shr",
        "Add",
        "Sub",
        "Mul",
        "Div",
        "Rem",
    ] {
        needles.push(format!("op={op}\n"));
    }
    for message in [
        "expected an expression",
        "comparison and range operators cannot be chained; use '&&' or parentheses",
        "expected ')' to end the interpolation",
        "expected ',' or ']'",
        "expected ',' or ')'",
        "expected ':' between key and value",
        "expected ']'",
        "expected a name after '.'",
        "code is nested too deeply (limit 100)",
        "expression is too long or too deeply nested (limit 1000); split it up",
        "expected a line break or ';' before this",
        "'=' assigns; to compare two values use '=='",
    ] {
        needles.push(hex(message));
    }
    for needle in &needles {
        assert!(text.contains(needle.as_str()), "no case gives {needle}");
    }
    // A float overflow inside an interpolation is the parser's error E0006.
    assert!(
        text.contains("E0006|"),
        "no case gives E0006 in an interpolation"
    );
    let random: Vec<String> = random_expr_cases().iter().map(rust_result).collect();
    let trees = random.iter().filter(|r| r.starts_with("value: ")).count();
    let errors = random.len() - trees;
    println!(
        "{} written and {} random expressions; random: {trees} trees, {errors} errors",
        written.len(),
        random.len()
    );
    assert!(
        trees >= 200 && errors >= 150,
        "{trees} trees, {errors} errors"
    );
}
