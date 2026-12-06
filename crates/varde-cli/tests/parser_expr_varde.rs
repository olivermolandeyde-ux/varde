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
#[path = "support/body_cases.rs"]
mod body_cases;
#[allow(dead_code)] // only `big_stack` is used here.
#[path = "support/corpus.rs"]
mod corpus;
#[path = "support/lex_dump.rs"]
mod lex_dump;
#[path = "support/varde_driver.rs"]
mod varde_driver;

use body_cases::*;

use varde_syntax::ItemKind;

/// Fuel for one driver run: a test budget, not a limit of the code tested.
const FUEL: u64 = 100_000_000_000;

/// Number of parallel parts.
const PARTS: usize = 2;

fn hex(text: &str) -> String {
    text.bytes().map(|b| format!("{b:02x}")).collect()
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
