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

/// Block forms written by hand: `if`, `match`, `do`, closures, every
/// statement, every pattern, recovery inside blocks (P3, P5, P7) and the
/// errors of these functions.
fn written_blocks() -> Vec<Case> {
    let english = [
        // if
        "if a { 1 } else { 2 }",
        "if a { 1 }",
        "if a { 1 } else if b { 2 } else { 3 }",
        "if a, b { 1 }",
        "if let x = y { x }",
        "if let .some(v) = o, v > 1 { v }",
        "if a = b { 1 }",
        "if a == b\n{ 1 }",
        "if { 1 }",
        "if a 1",
        "if a { 1 } else 2",
        "if a { 1 } else",
        "if a {",
        "if a { 1 } else if { 2 }",
        "if a { 1 }\nelse { 2 }",
        "if f { 1 }",
        "if a { 1 } else if b { 2 }",
        "if let = y { 1 }",
        "if let x y { 1 }",
        "if a,\nb { 1 }",
        "if a = b\n{ 1 }",
        // match
        "match x { .a => 1, .b => 2 }",
        "match x {\n.a => 1\n.b => 2\n}",
        "match x { 1 | 2 => a, _ => b }",
        "match x { n if n > 0 => n, _ => 0 }",
        "match x { .a(v) => v, .b(x: y, z) => y }",
        "match x { 1...5 => a, -1..<0 => b, 1.5 => c }",
        r#"match x { "s" => 1, true => 2, nil => 3, false => 4 }"#,
        "match x { (a, b) => a, (c) => c, ((d)) => d }",
        "match x { is Int => 1 }",
        "match x { T.a.b(c) => 1 }",
        "match x { .a => { 1 } }",
        "match x { .a 1 }",
        "match x .a",
        "match x { .a => 1 .b => 2 }",
        "match x {",
        "match x { - => 1 }",
        "match x { -a => 1 }",
        "match x { ( => 1 }",
        "match x { .a => 1, }",
        "match { }",
        "match x {\n.a(v) => v.y\n.b => 2\n}",
        "match x { .a(v) => v\n.y => 2 }",
        "match x { a.b => 1 }",
        "match x { a\n.b => 1 }",
        "match x { .a (v) => 1 }",
        "match x { .a(1...) => 1 }",
        "match x { 1..<x => 1 }",
        "match x { .a(v,) => 1 }",
        "match x { .a(l: ) => 1 }",
        "match x { () => 1 }",
        "match x { (a,) => 1 }",
        "match x { -1.5 => 1 }",
        "match x { . => 1 }",
        "match x { .is => 1 }",
        "match x { a.is => 1 }",
        "match x { 1 | => 1 }",
        "match x { _ if => 1 }",
        "match x { .a => if b { 1 } else { 2 } }",
        "match x { .a => 1 }.y",
        "match x { .a => }",
        // do
        "do { f() } catch { 0 }",
        "do { try f() } catch .failed(e) { e } catch { 0 }",
        "do { 1 }",
        "do 1",
        "do { 1 } catch",
        "do { 1 } catch e { 2 }",
        "do { 1 } catch .a(x) 2",
        // closures
        "{ 1 }",
        "{ x in x }",
        "{ x, y in x + y }",
        "{ (x: Int) -> Int in x }",
        "{ (x) in x }",
        "{ x }",
        "{ (x: ) in 1 }",
        "{ (a, b) }",
        "{ a b in 1 }",
        "f { 1 }",
        "f(1) { x in x }",
        "a.b { 1 }",
        "{ }",
        "{ in 1 }",
        "{ x, in 1 }",
        "{ (x: Int, y: [Int]) in x }",
        "{ () -> Int in 1 }",
        "{ (x: Int) -> in 1 }",
        "{ x\n}",
        "{ { 1 } }",
        "f() { 1 }",
        "f(1)\n{ 2 }",
        ".a { 1 }",
        "a?.b { 1 }",
        "f() { 1 }.x",
        "{ x in }",
        // statements
        "{\nlet a = 1\nvar b: Int = 2\nb += a\nreturn b\n}",
        "{\nlet a Int = 1\n}",
        "{\nreturn\n}",
        "{ return }",
        "{ return; }",
        "{ return 1; 2 }",
        "{\nbreak\ncontinue\nthrow e\n}",
        "{\nwhile a { b }\nfor x in xs { f(x) }\nguard let y = o else { return }\ndefer { g() }\n}",
        "{\nfor x xs { }\n}",
        "{\nguard a { }\n}",
        "{\na = 1\na -= 1\na *= 2\na /= 2\na %= 2\n}",
        "{ a b }",
        "{\nretrun 1\n}",
        "{\nhvis a { }\n}",
        "{\nlet = 1\nlet b = 2\n}",
        "{\nlet a = 1\n",
        "{ let (a, b) = t }",
        "{ let _ = f() }",
        "{ for (k, v) in d { } }",
        "{\nx = if a { 1 } else { 2 }\n}",
        "{\nlet = 1\nvar = 2\n}",
        "{\n1 2 3\n}",
        "{\nf(]\ng()\n}",
        "{\nf(a\nb)\nc\n}",
        "{\nlet a\n= 1\n}",
        "{\nlet a: = 1\n}",
        "{\nvar a\n}",
        "{\nthrow\n}",
        "{\nwhile { }\n}",
        "{\nfor in xs { }\n}",
        "{\ndefer 1\n}",
        "{\nguard a else 1\n}",
        "{\na = \n}",
        "{\na += = 1\n}",
        "{\nf() g()\n}",
        "{\nx\n.y\n}",
        "{\nfor x in xs.map { 1 } { }\n}",
        "{\nwhile let x = f() { }\n}",
        "{\na\n= 1\n}",
        "{ ; }",
        "{\n;\n}",
        "{\nreturn 1 2\n}",
        "{\nenmu\n}",
        "{ (a\n}",
        "{\n[1,\n2\n}",
        "{\nf({\n)\n}",
        "{\nlet a = { 1 }\n}",
        "{\nreturn }",
        "{\nlet x: Int\n}",
        "{\nfunksjon\n}",
        "{\nlett a = 1\n}",
        "{\nlet a = 1 let b = 2\n}",
        "{\nf(1 2\n3)\ng()\n}",
        "{\nf(1 2\n[3\n]\n)\ng()\n}",
        "{\nf(1 2 [3,\n4]\ng()\n}",
        "{\nfor x i xs { }\n}",
        "if a\n= b { 1 }",
        "{\n{ (x: Int) -> [Int] }\n}",
        "{\nlet a = { (x: Int) in }\n}",
    ];
    let norwegian = [
        "hvis a { 1 } ellers { 2 }",
        "velg x { .a => 1 }",
        "gjør { 1 } fang { 2 }",
        "{\nfor x i xs { }\n}",
        "{\nla a = 1\nreturner a\n}",
        "{\nvokt la y = o ellers { bryt }\n}",
        "{\nmens a { fortsett }\n}",
        "{\nutsett { }\nkast e\n}",
        "{\nfor x xs { }\n}",
        "{\nfor x in xs { }\n}",
        "{ x i x }",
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
    // Block forms: the first size Rust refuses and the one below it, found
    // from Rust (the limits combine nesting and height per form).
    let forms: [fn(usize) -> String; 6] = [
        |n| format!("{}1{}", "{ ".repeat(n), " }".repeat(n)),
        |n| format!("{}1{}", "if a { ".repeat(n), " }".repeat(n)),
        |n| format!("if a {{ 1 }}{} else {{ 2 }}", " else if a { 1 }".repeat(n)),
        |n| {
            format!(
                "match x {{ {} => 1 }}",
                "(".repeat(n) + "a" + &")".repeat(n)
            )
        },
        |n| format!("{{ let {}a{} = 1 }}", ".a(".repeat(n), ")".repeat(n)),
        |n| format!("{}1{}", "do { ".repeat(n), " }".repeat(n)),
    ];
    for make in forms {
        let first = first_refused(make);
        for n in [first - 1, first] {
            out.push(Case::expr(false, make(n)));
        }
    }
    out
}

/// The smallest size in 1..=4096 at which Rust's parser reports an error
/// for `make(size)`, found by bisection (larger sizes stay refused).
fn first_refused(make: fn(usize) -> String) -> usize {
    let refused = |n: usize| {
        let src = Case::expr(false, make(n)).source();
        !varde_syntax::parse_all(&src).1.is_empty()
    };
    let (mut low, mut high) = (1, 4096);
    assert!(!refused(low) && refused(high), "no limit for {:?}", make(1));
    while high - low > 1 {
        let mid = (low + high) / 2;
        if refused(mid) {
            high = mid;
        } else {
            low = mid;
        }
    }
    high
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
    // No `=` or `{`: these cases stay with the expression chain; block
    // forms and statements have their own generator (`random_blocks`).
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

/// A case the driver can follow: the lexer reads it without errors, and
/// Rust does not go on to a second item after the constant (the driver
/// parses one).
fn usable(case: &Case) -> bool {
    let src = case.source();
    let (lexed, lex_errors) = varde_syntax::lex_all(&src);
    if !lex_errors.is_empty() {
        return false;
    }
    let (file, _) = varde_syntax::parse_all(&src);
    if file.items.len() > 1 {
        return false;
    }
    match file.items.first() {
        Some(item) => !lexed.tokens.iter().any(|t| {
            t.span.start >= item.span.end && t.nl_before && t.kind != varde_syntax::TokenKind::Eof
        }),
        None => true,
    }
}

/// Random closures with statements, conditions, patterns and block forms,
/// some of them corrupted by one deleted or inserted piece.
fn random_blocks(seed: u64, count: usize) -> Vec<Case> {
    let mut state = seed;
    let mut next = move |n: usize| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((state >> 33) as usize) % n
    };
    const EXPRS: &[&str] = &[
        "a",
        "1",
        "f(x)",
        "a + b * c",
        "a.b?.c",
        "[1, 2]",
        "[k: v]",
        "(a, b)",
        "x as T",
        "a ?? b",
        "try f()",
        "-n",
        "\"s\\(a)\"",
        "g(n: 1) { y in y }",
        ".a",
    ];
    const PATS: &[&str] = &[
        "_",
        "x",
        ".a(x, l: y)",
        "(a, b)",
        "1...2",
        "-1",
        "\"s\"",
        "is Int",
        "T.a",
        "nil",
        "1.5..<2",
        "(x)",
    ];
    fn pick<'a>(next: &mut dyn FnMut(usize) -> usize, list: &[&'a str]) -> &'a str {
        list[next(list.len())]
    }
    fn stmt(next: &mut dyn FnMut(usize) -> usize, depth: usize, out: &mut String) {
        let e = |next: &mut dyn FnMut(usize) -> usize| pick(next, EXPRS).to_string();
        let p = |next: &mut dyn FnMut(usize) -> usize| pick(next, PATS).to_string();
        let choice = if depth > 2 { next(6) } else { next(15) };
        let text = match choice {
            0 => format!("let {} = {}", p(next), e(next)),
            1 => format!("var x: [Int] = {}", e(next)),
            2 => format!("x += {}", e(next)),
            3 => format!("return {}", e(next)),
            4 => e(next),
            5 => ["break", "continue", "return", "throw e"][next(4)].to_string(),
            6 => {
                let mut b = format!("if {} ", e(next));
                block(next, depth + 1, &mut b);
                if next(2) == 0 {
                    b.push_str(" else ");
                    block(next, depth + 1, &mut b);
                }
                b
            }
            7 => {
                let mut b = format!("while let {} = {} ", p(next), e(next));
                block(next, depth + 1, &mut b);
                b
            }
            8 => {
                let mut b = format!("for {} in {} ", p(next), e(next));
                block(next, depth + 1, &mut b);
                b
            }
            9 => format!("guard let {} = {} else {{ return }}", p(next), e(next)),
            10 => {
                let mut b = "defer ".to_string();
                block(next, depth + 1, &mut b);
                b
            }
            11 => {
                let mut b = format!("match {} {{\n", e(next));
                for _ in 0..next(3) + 1 {
                    b.push_str(&format!("{} => {}\n", p(next), e(next)));
                }
                b.push('}');
                b
            }
            12 => {
                let mut b = "do ".to_string();
                block(next, depth + 1, &mut b);
                b.push_str(&format!(" catch {} ", p(next)));
                block(next, depth + 1, &mut b);
                b
            }
            13 => format!(
                "x = {{ {} in {} }}",
                ["a", "a, b", "(a: Int) -> Int"][next(3)],
                e(next)
            ),
            _ => format!("f({}) {{ {} }}", e(next), e(next)),
        };
        out.push_str(&text);
    }
    fn block(next: &mut dyn FnMut(usize) -> usize, depth: usize, out: &mut String) {
        out.push_str("{\n");
        for _ in 0..next(3) + 1 {
            stmt(next, depth, out);
            out.push('\n');
        }
        out.push('}');
    }
    const PIECES: &[&str] = &[
        "{", "}", "(", ")", "=", "\n", ",", "in", "else", "=>", "let", ".", "-", "|", ":", "1",
    ];
    let mut out = Vec::new();
    while out.len() < count {
        let mut text = String::new();
        block(&mut next, 0, &mut text);
        match next(3) {
            0 => {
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

/// The hand-written block forms the driver can follow (in `just check`).
fn written_block_cases() -> Vec<Case> {
    written_blocks().into_iter().filter(usable).collect()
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

/// Rust's answer: every error, then the dump of the constant's type or
/// value if the constant was kept.
fn rust_result(case: &Case) -> String {
    let src = case.source();
    let (file, errors) = varde_syntax::parse_all(&src);
    let mut out = String::new();
    for e in &errors {
        let suggestion = e.suggestion.as_ref().map_or(String::new(), |s| {
            format!(
                "|SUG:{}:{}:{}",
                s.span.start,
                s.span.end,
                hex(&s.replacement)
            )
        });
        out.push_str(&format!(
            "{}|{}|{}|{}{suggestion}\n",
            e.code(),
            e.span.start,
            e.span.end,
            hex(&e.message)
        ));
    }
    let Some(item) = file.items.first() else {
        return out;
    };
    let ItemKind::Const(c) = &item.kind else {
        panic!("not a constant: {src:?}")
    };
    let mut d = ast_dump::Dumper::new();
    if case.expr {
        d.expr(0, "value", &c.value);
    } else {
        d.ty(0, "type", c.ty.as_ref().expect("a type"));
    }
    out.push_str(&d.out);
    out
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

// Errors are recorded as Rust's `file` loop does: the error of a failed
// constant, or of `sep` after a kept one. The list is then put in Rust's
// order by `merge_errors` (M1-M4; the cases have no lexer errors).
fn feilene(p: Parser) {
    for e in merge_errors(p.source, [], p.errors) {
        feil_linje(e)
    }
}

// The constant as Rust's `item` builds it (the tokens are `const`, the
// name, then `:` or `=`), and the arena invariants I1-I8 of `check_ast`
// for it: every node reachable exactly once, children below parents and
// inside their spans. A dropped statement or closure head that left its
// nodes behind shows up here, not in the dump.
fn invarianter(p: Parser, norwegian: Bool, ty: TypeId?, value: ExprId, end: Int) {
    let keyword = p.tokens[0]
    let name = p.tokens[1]
    let decl = ConstDecl(name: Ident(name: "X", span: Span(start: name.start, end: name.end)), ty: ty, value: value)
    let item = p.add_node(Span(start: keyword.start, end: end), .itemNode(Item(attrs: [], public: false, kind: .constItem(decl))))
    let ast = Ast(norwegian: norwegian, imports: [], items: [ItemId(node: item)], nodes: p.nodes)
    for problem in check_ast(ast, p.source.bytes.antall, []) {
        print("INVARIANT \(problem)")
    }
}

// A type, then `=` and the value as in Rust's `const_decl`.
fn sjekk_type(src: String, pos: Int) {
    let lexed = lex_values(src)
    let p = Parser(source: src, tokens: lexed.tokens, norwegian: lexed.norwegian)
    p.pos = pos
    var kept: TypeId? = nil
    var value: ExprId? = nil
    do {
        let t = try p.ty()
        try p.expect("=", "'=' and a value; a constant must have a value")
        value = try p.expr()
        kept = t
    } catch .failed(e) {
        p.record(e)
    } catch {
        print("uventet")
    }
    let end = p.tokens[p.pos - 1].end
    feilene(p)
    if let t = kept {
        dump_node(p, lexed.norwegian, t.node, "type")
        invarianter(p, lexed.norwegian, t, value!, end)
    }
}

// A value, then the end of the item as in Rust's `file` (`sep(false)`).
fn sjekk_uttrykk(src: String, pos: Int) {
    let lexed = lex_values(src)
    let p = Parser(source: src, tokens: lexed.tokens, norwegian: lexed.norwegian)
    p.pos = pos
    var kept: ExprId? = nil
    do {
        kept = try p.expr()
    } catch .failed(e) {
        p.record(e)
    } catch {
        print("uventet")
    }
    let end = p.tokens[p.pos - 1].end
    if kept != nil {
        do {
            try p.sep(false)
        } catch .failed(e) {
            p.record(e)
        } catch {
            print("uventet")
        }
    }
    feilene(p)
    if let e = kept {
        dump_node(p, lexed.norwegian, e.node, "value")
        invarianter(p, lexed.norwegian, nil, e, end)
    }
}
"#;

fn check(tag: &str, part: &[Case]) {
    let mut main = String::from(DRIVER);
    main.push_str("\nfn main() {\n");
    let mut expected = String::new();
    let (mut dumps, mut errors, mut with_errors) = (0, 0, 0);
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
        if result.starts_with('E') {
            with_errors += 1;
        }
        if result.contains("type: ") || result.contains("value: ") {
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
        "{tag}: {} cases equal ({dumps} trees, {errors} without a tree, {with_errors} with errors)",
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

/// Blocks, statements, patterns and the block forms against Rust: the
/// whole error list and the tree.
#[test]
fn written_blocks_match_rust() {
    corpus::big_stack(|| check("blocks_written", &written_block_cases()));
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

/// The hand-written block cases reach every statement, condition, pattern
/// and block form, and every error of these functions that Rust can give.
#[test]
fn block_cases_cover_the_parser() {
    corpus::big_stack(block_coverage);
}

fn block_coverage() {
    let results: Vec<String> = written_block_cases().iter().map(rust_result).collect();
    let text = results.concat();
    let mut needles: Vec<String> = [
        "Stmt.Let",
        "Stmt.Return",
        "Stmt.Break",
        "Stmt.Continue",
        "Stmt.Throw",
        "Stmt.While",
        "Stmt.For",
        "Stmt.Guard",
        "Stmt.Defer",
        "Stmt.Expr",
        "Cond.Expr",
        "Cond.Let",
        "Pat.Bind",
        "Pat.Case",
        "Pat.Is",
        "Pat.Literal",
        "Pat.Range",
        "Pat.Tuple",
        "Pat.Wildcard",
        "PatArg label=",
        "Expr.If",
        "Expr.Block",
        "Expr.Match",
        "Expr.Do",
        "Catch",
        "Expr.Closure",
        "ClosureParam name=",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    for op in ["Set", "Add", "Sub", "Mul", "Div", "Rem"] {
        needles.push(format!("Stmt.Assign op={op}\n"));
    }
    for message in [
        "expected a statement or '}'",
        "expected ':' between the name and its type",
        "expected 'in' after the loop variable",
        "expected 'else' after the guard condition",
        "expected '=>' after the pattern",
        "expected '{' after the value to match on",
        "expected a pattern",
        "expected a number",
        "'=' assigns; to compare two values use '=='",
        "expected '=' after the pattern in 'let'",
        "expected a case name after '.'",
        "expected '{'",
        "expected a line break or ';' before this",
        "unknown word 'retrun'; did you mean 'return'?",
        "'hvis' is a Norwegian keyword, but this file is in English mode",
    ] {
        needles.push(hex(message));
    }
    for needle in &needles {
        assert!(text.contains(needle.as_str()), "no case gives {needle}");
    }
    // Recovery inside a block: a dropped statement (P3) next to kept ones.
    assert!(
        results
            .iter()
            .any(|r| r.contains("Stmt.Let") && r.lines().next().is_some_and(|l| l.starts_with('E'))),
        "no case keeps statements after an error"
    );
    println!("{} block cases", results.len());
}

fn random_block_part(k: usize) {
    let part: Vec<Case> = random_blocks(0x7e57_0003, 400)
        .into_iter()
        .enumerate()
        .filter(|(i, _)| i % PARTS == k)
        .map(|(_, c)| c)
        .collect();
    check(&format!("blocks_random{k}"), &part);
}

/// Blocks against Rust on random closures (one part).
#[test]
#[ignore = "large volume: run by `just parser-slow` (in `just ci`)"]
fn random_blocks_match_rust_0() {
    corpus::big_stack(|| random_block_part(0));
}

/// Blocks against Rust on random closures (the other part).
#[test]
#[ignore = "large volume: run by `just parser-slow` (in `just ci`)"]
fn random_blocks_match_rust_1() {
    corpus::big_stack(|| random_block_part(1));
}
