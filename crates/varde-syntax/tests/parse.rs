// SPDX-License-Identifier: LicenseRef-VTL-1.0
use varde_syntax::*;

/// Message and 1-based line:column of the error `src` must produce.
fn err(src: &str) -> (String, usize, usize) {
    let Err(d) = parse(src) else {
        panic!("source should not parse")
    };
    let (line, col) = line_col(src, d.span.start);
    (d.message, line, col)
}

fn kinds(src: &str) -> Vec<TokenKind> {
    lex(src)
        .unwrap()
        .tokens
        .into_iter()
        .map(|t| t.kind)
        .collect()
}

/// The statements of the only function in `src`.
fn body(src: &str) -> Vec<Stmt> {
    let file = parse(src).unwrap_or_else(|d| panic!("{}", d.render("test", src)));
    match &file.items[0].kind {
        ItemKind::Fn(f) => f.body.clone().unwrap().stmts,
        other => panic!("not a function: {other:?}"),
    }
}

/// The expression `src`, parsed as the only statement of a function.
fn expr(src: &str) -> ExprKind {
    match body(&format!("fn f() {{\n{src}\n}}")).remove(0) {
        Stmt::Expr(e) => e.kind,
        other => panic!("not an expression: {other:?}"),
    }
}

/// Fully parenthesised form of binary and unary expressions.
fn show(e: &ExprKind) -> String {
    match e {
        ExprKind::Int(n) => n.to_string(),
        ExprKind::Ident(n) => n.clone(),
        ExprKind::Paren(e) => show(&e.kind),
        ExprKind::Binary(op, a, b) => format!("({} {op:?} {})", show(&a.kind), show(&b.kind)),
        ExprKind::Unary(op, a) => format!("({op:?} {})", show(&a.kind)),
        other => format!("{other:?}"),
    }
}

#[test]
fn parses_hello() {
    let stmts = body("fn main() {\n    print(\"Hei, verden!\")\n}\n");
    let Stmt::Expr(Expr {
        kind: ExprKind::Call {
            callee,
            args,
            trailing,
        },
        ..
    }) = &stmts[0]
    else {
        panic!("not a call")
    };
    assert_eq!(callee.kind, ExprKind::Ident("print".into()));
    assert_eq!(
        args[0].value.kind,
        ExprKind::Str(vec![StrPart::Text("Hei, verden!".into())])
    );
    assert!(trailing.is_none());
}

#[test]
fn empty_file_is_an_empty_program() {
    assert!(parse("").unwrap().items.is_empty());
    assert!(parse("  // only a comment").unwrap().items.is_empty());
    assert!(
        parse("\u{feff}/* a /* nested */ comment */")
            .unwrap()
            .items
            .is_empty()
    );
}

#[test]
fn identifiers_may_use_any_letters() {
    use TokenKind::*;
    assert_eq!(
        kinds("blåbær _x1 fn fnord 名前"),
        [
            Ident("blåbær".into()),
            Ident("_x1".into()),
            Sym("fn"),
            Ident("fnord".into()),
            Ident("名前".into()),
            Eof
        ]
    );
}

#[test]
fn numbers() {
    use TokenKind::*;
    assert_eq!(
        kinds("42 1_000 0xff 0b101 0o17"),
        [Int(42), Int(1000), Int(255), Int(5), Int(15), Eof]
    );
    assert_eq!(
        kinds("3.25 1e3 2.5e-3"),
        [Float(3.25), Float(1000.0), Float(0.0025), Eof]
    );
    // Ranges and tuple fields must not be read as floats.
    assert_eq!(kinds("1..<5"), [Int(1), Sym("..<"), Int(5), Eof]);
    assert_eq!(
        kinds("t.0.1"),
        [Ident("t".into()), Sym("."), Int(0), Sym("."), Int(1), Eof]
    );
    assert!(lex("99999999999999999999").is_err());
    assert!(lex("0x").is_err());
    assert!(lex("12abc").is_err());
}

#[test]
fn string_escapes_and_interpolation() {
    let tokens = lex(r#""a\n\t\0\\\"\u{e5}b""#).unwrap().tokens;
    assert_eq!(
        tokens[0].kind,
        TokenKind::Str(vec![StrPiece::Text("a\n\t\0\\\"åb".into())])
    );
    let ExprKind::Str(parts) = expr(r#""Trykk: \(antall + 1)!""#) else {
        panic!()
    };
    assert_eq!(parts.len(), 3);
    let StrPart::Expr(inner) = &parts[1] else {
        panic!()
    };
    assert_eq!(show(&inner.kind), "(antall Add 1)");
    // Strings and parentheses may nest inside an interpolation.
    let ExprKind::Str(parts) = expr(r#""a \(f("x \(y)", (1))) b""#) else {
        panic!()
    };
    assert_eq!(parts.len(), 3);
}

#[test]
fn bad_strings_are_reported() {
    assert_eq!(
        err("fn main() { print(\"abc) }").0,
        "string is missing its closing quote (\")"
    );
    assert_eq!(err("fn main() { print(\"a\nb\") }").2, 19);
    let (message, line, col) = err(r#"fn main() { print("a\q") }"#);
    assert!(message.starts_with("unknown escape"));
    assert_eq!((line, col), (1, 21));
    assert!(parse("\"\\").is_err());
    assert!(err("fn f() { \"\\(a + 1\n}").0.contains("never closed"));
    assert_eq!(
        err(r#"fn f() { "\(a b)" }"#).0,
        "expected ')' to end the interpolation"
    );
    assert_eq!(err(r#"fn f() { "\()" }"#).0, "expected an expression");
    assert!(err(r#"fn f() { "\u{110000}" }"#).0.starts_with("bad \\u"));
}

#[test]
fn precedence_and_associativity() {
    assert_eq!(show(&expr("1 + 2 * 3")), "(1 Add (2 Mul 3))");
    assert_eq!(show(&expr("1 - 2 - 3")), "((1 Sub 2) Sub 3)");
    assert_eq!(show(&expr("a ?? b ?? c")), "(a Coalesce (b Coalesce c))");
    assert_eq!(show(&expr("a || b && c == d")), "(a Or (b And (c Eq d)))");
    assert_eq!(show(&expr("-a * !b")), "((Neg a) Mul (Not b))");
    assert_eq!(
        show(&expr("1 << 2 >> 3 & 4 | 5")),
        "((((1 Shl 2) Shr 3) BitAnd 4) BitOr 5)"
    );
    assert_eq!(
        show(&expr("a + 1 ..< b * 2")),
        "((a Add 1) RangeExcl (b Mul 2))"
    );
    assert_eq!(show(&expr("(1 + 2) * 3")), "((1 Add 2) Mul 3)");
    assert_eq!(show(&expr("a > b")), "(a Gt b)");
}

#[test]
fn comparisons_do_not_chain() {
    assert!(err("fn f() { a < b < c }").0.contains("cannot be chained"));
    assert!(err("fn f() { 1...2...3 }").0.contains("cannot be chained"));
    assert_eq!(show(&expr("a < b && b < c")), "((a Lt b) And (b Lt c))");
}

#[test]
fn line_breaks_end_statements() {
    assert_eq!(body("fn f() {\n a\n -b\n}").len(), 2);
    assert_eq!(body("fn f() {\n a -\n b\n}").len(), 1);
    assert_eq!(body("fn f() {\n a\n (b)\n}").len(), 2);
    assert_eq!(body("fn f() {\n a\n [b]\n}").len(), 2);
    assert_eq!(body("fn f() {\n a\n { b }\n}").len(), 2);
    assert_eq!(body("fn f() {\n a\n  .b()\n  ?.c\n}").len(), 1);
    assert_eq!(body("fn f() {\n g(a\n + b,\n c)\n}").len(), 1);
    assert_eq!(body("fn f() { a; b; c }").len(), 3);
    assert_eq!(
        err("fn f() { a b }"),
        ("expected a line break or ';' before this".into(), 1, 12)
    );
}

#[test]
fn calls_arguments_and_trailing_closures() {
    let ExprKind::Call { args, trailing, .. } = expr("Kolonne(avstand: .m) { Tekst(\"a\") }")
    else {
        panic!()
    };
    assert_eq!(args[0].name.as_ref().unwrap().name, "avstand");
    assert!(matches!(&args[0].value.kind, ExprKind::ImplicitMember(m) if m.name == "m"));
    assert_eq!(trailing.unwrap().body.stmts.len(), 1);
    let ExprKind::Call { args, trailing, .. } = expr("liste.map { x in x * 2 }") else {
        panic!()
    };
    assert!(args.is_empty());
    assert_eq!(trailing.unwrap().params[0].name.name, "x");
    let ExprKind::Closure(c) = expr("{ (a: Int, b: Int) -> Int in a + b }") else {
        panic!()
    };
    assert_eq!((c.params.len(), c.ret.is_some()), (2, true));
    // A parenthesised first statement is not a parameter list.
    let ExprKind::Closure(c) = expr("{ (a).b() }") else {
        panic!()
    };
    assert!(c.params.is_empty());
}

#[test]
fn conditions_do_not_take_trailing_closures() {
    let stmts = body("fn f() {\n if klar { g() }\n while x.y { }\n for a in b { }\n}");
    assert_eq!(stmts.len(), 3);
    let ExprKind::If { conds, .. } = expr("if let a = b, a > (c { 1 }) { }") else {
        panic!()
    };
    assert_eq!(conds.len(), 2);
}

#[test]
fn postfix_forms() {
    assert!(matches!(expr("a!"), ExprKind::Force(_)));
    assert!(matches!(expr("a?.b"), ExprKind::OptMember(..)));
    assert!(matches!(expr("a[1]"), ExprKind::Index(..)));
    assert!(matches!(expr("t.0"), ExprKind::Member(_, i) if i.name == "0"));
    assert!(matches!(
        expr("x as Int"),
        ExprKind::Cast {
            optional: false,
            ..
        }
    ));
    assert!(matches!(
        expr("x as? [Int]"),
        ExprKind::Cast { optional: true, .. }
    ));
    assert!(matches!(expr("x is String?"), ExprKind::Is(..)));
    assert!(matches!(expr("try? f()"), ExprKind::Unary(UnOp::TryOpt, _)));
    assert!(matches!(
        expr("try! f()"),
        ExprKind::Unary(UnOp::TryForce, _)
    ));
    assert!(matches!(
        expr("try await f()"),
        ExprKind::Unary(UnOp::Try, _)
    ));
}

#[test]
fn collections_and_tuples() {
    assert_eq!(expr("[]"), ExprKind::Array(vec![]));
    assert_eq!(expr("[:]"), ExprKind::Dict(vec![]));
    assert_eq!(expr("()"), ExprKind::Tuple(vec![]));
    assert!(matches!(expr("[1, 2, 3,]"), ExprKind::Array(v) if v.len() == 3));
    assert!(matches!(expr("[\"a\": 1, \"b\": 2]"), ExprKind::Dict(v) if v.len() == 2));
    assert!(matches!(expr("(1, 2)"), ExprKind::Tuple(v) if v.len() == 2));
    assert!(matches!(expr("(1,)"), ExprKind::Tuple(v) if v.len() == 1));
    assert!(matches!(expr("(1)"), ExprKind::Paren(_)));
}

#[test]
fn match_arms_and_patterns() {
    let src = "match form {\n .sirkel(r) => 3 * r\n .rektangel(b, h) => b * h\n Form.punkt | nil => 0\n 1...9 => 1\n -1 => 2\n (a, _) if a > 0 => { a }\n is Int => 3, \"x\" => 4\n _ => 5\n}";
    let ExprKind::Match { arms, .. } = expr(src) else {
        panic!()
    };
    assert_eq!(arms.len(), 9);
    assert!(
        matches!(&arms[0].patterns[0].kind, PatternKind::Case { name, args, .. } if name.name == "sirkel" && args.len() == 1)
    );
    assert_eq!(arms[2].patterns.len(), 2);
    assert!(matches!(&arms[2].patterns[0].kind, PatternKind::Case { path, .. } if path.len() == 1));
    assert!(matches!(
        arms[3].patterns[0].kind,
        PatternKind::Range {
            inclusive: true,
            ..
        }
    ));
    assert!(arms[5].guard.is_some());
    assert!(matches!(arms[8].patterns[0].kind, PatternKind::Wildcard));
}

#[test]
fn statements() {
    let stmts = body(
        "fn f() {\n let a = 1\n var (b, c): (Int, Int) = (1, 2)\n a += 1\n x[0].y = 2\n guard let z = q else { return }\n defer { g() }\n while true { break }\n for i in 0..<3 { continue }\n throw Feil.x\n return a\n}",
    );
    assert_eq!(stmts.len(), 10);
    assert!(matches!(
        &stmts[1],
        Stmt::Let {
            mutable: true,
            ty: Some(_),
            ..
        }
    ));
    assert!(matches!(
        &stmts[2],
        Stmt::Assign {
            op: AssignOp::Add,
            ..
        }
    ));
    assert!(matches!(&stmts[9], Stmt::Return(Some(_), _)));
    assert!(matches!(
        &body("fn f() {\n return\n a\n}")[0],
        Stmt::Return(None, _)
    ));
}

#[test]
fn types() {
    let file = parse(
        "fn f(a: [Int], b: [String: [Int]?], c: (Int, Bool), d: async (Int) throws -> Void, e: Result<[Int], a.Feil>??, g: () -> ()) {}",
    )
    .unwrap();
    let ItemKind::Fn(f) = &file.items[0].kind else {
        panic!()
    };
    assert!(matches!(f.params[0].ty.kind, TypeExpr::Array(_)));
    assert!(matches!(f.params[1].ty.kind, TypeExpr::Dict(..)));
    assert!(matches!(&f.params[2].ty.kind, TypeExpr::Tuple(t) if t.len() == 2));
    assert!(matches!(
        f.params[3].ty.kind,
        TypeExpr::Fn {
            is_async: true,
            throws: true,
            ..
        }
    ));
    let TypeExpr::Optional(inner) = &f.params[4].ty.kind else {
        panic!()
    };
    assert!(matches!(inner.kind, TypeExpr::Optional(_)));
    assert!(matches!(f.params[5].ty.kind, TypeExpr::Fn { .. }));
}

#[test]
fn declarations() {
    let src = "import a.b as c\n@attr(1) pub struct S<T: P & Q>: R { weak var x: S?\n let y = 1\n static fn make() -> S { S() } }\nenum E { a, b(Int), c(navn: String)\n d\n fn f() {} }\nprotocol P { fn f() -> Int\n async fn g() throws { } }\nextend Int: P { mut fn f() {} }\nconst K: Int = comptime 1 + 2\nclass C {}\nblocking fn sov() {}";
    let file = parse(src).unwrap_or_else(|d| panic!("{}", d.render("t", src)));
    assert_eq!(file.imports[0].path.len(), 2);
    assert_eq!(file.items.len(), 7);
    let ItemKind::Type(s) = &file.items[0].kind else {
        panic!()
    };
    assert!(file.items[0].public);
    assert_eq!((s.generics[0].bounds.len(), s.members.len()), (2, 3));
    let ItemKind::Type(e) = &file.items[1].kind else {
        panic!()
    };
    assert_eq!((e.cases.len(), e.members.len()), (4, 1));
    assert_eq!(e.cases[2].fields[0].name.as_ref().unwrap().name, "navn");
    let ItemKind::Protocol(p) = &file.items[2].kind else {
        panic!()
    };
    assert!(p.fns[0].body.is_none() && p.fns[1].body.is_some() && p.fns[1].mods.is_async);
    let ItemKind::Fn(f) = &file.items[6].kind else {
        panic!()
    };
    assert!(f.mods.blocking);
}

#[test]
fn apps_components_and_services() {
    let src = "app Teller {\n uses filer: Files\n @tilstand var antall = 0\n vis {\n  Knapp(\"Øk\") { antall += 1 }\n }\n}\nkomponent Rad(tittel: String) { view { Tekst(tittel) } }\ntjeneste Lager {\n var n = 0\n melding øk(med: Int) -> Int { n += med; n }\n restart .alltid(maks: 3)\n}";
    let file = parse(src).unwrap_or_else(|d| panic!("{}", d.render("t", src)));
    let ItemKind::App(app) = &file.items[0].kind else {
        panic!()
    };
    assert!(matches!(app.members[0].kind, MemberKind::Uses(..)));
    assert_eq!(app.members[1].attrs[0].name.name, "tilstand");
    assert!(matches!(app.members[2].kind, MemberKind::View(_)));
    let ItemKind::Component(c) = &file.items[1].kind else {
        panic!()
    };
    assert_eq!(c.params.len(), 1);
    let ItemKind::Service(s) = &file.items[2].kind else {
        panic!()
    };
    assert!(matches!(s.members[1].kind, MemberKind::Message(_)));
    assert!(matches!(s.members[2].kind, MemberKind::Restart(_)));
    // The contextual words are still ordinary names elsewhere.
    assert_eq!(
        body("fn f() {\n let app = 1\n let vis = app\n let uses = vis\n}").len(),
        3
    );
}

#[test]
fn norwegian_mode() {
    let src = "#språk norsk\nfunksjon f(tall: [Int]) -> Int {\n var s = 0\n for t i tall { hvis t > 0 { s += t } ellers { fortsett } }\n returner s\n}";
    let file = parse(src).unwrap_or_else(|d| panic!("{}", d.render("t", src)));
    assert!(file.norwegian);
    // Without the directive the aliases are ordinary names.
    assert!(!parse("fn f() { let hvis = 1 }").unwrap().norwegian);
    assert!(parse("funksjon f() {}").is_err());
    assert!(err("fn f() {}\n#språk norsk").0.contains("first line"));
    assert!(err("#språk klingon").0.starts_with("unknown directive"));
}

#[test]
fn errors_point_at_the_problem() {
    assert!(err("main() {}").0.starts_with("expected a declaration"));
    assert_eq!(
        err("fn () {}"),
        ("expected a function name after 'fn'".into(), 1, 4)
    );
    assert_eq!(
        err("fn main {}"),
        ("expected '(' after the function name".into(), 1, 9)
    );
    assert_eq!(
        err("fn main() {\n  print(\"a\"\n}"),
        ("expected ',' or ')'".into(), 3, 1)
    );
    assert_eq!(
        err("fn main() {"),
        ("expected a statement or '}'".into(), 1, 12)
    );
    assert_eq!(
        err("fn f() { 1 + }"),
        ("expected an expression".into(), 1, 14)
    );
    assert_eq!(
        err("fn f(a) {}"),
        (
            "expected ':' and a type after the parameter name".into(),
            1,
            7
        )
    );
    assert_eq!(err("fn f() -> {}"), ("expected a type".into(), 1, 11));
    assert_eq!(
        err("fn æøå() { % }"),
        ("expected an expression".into(), 1, 12)
    );
    assert_eq!(
        err("fn f() { § }"),
        ("unexpected character '§'".into(), 1, 10)
    );
    assert_eq!(
        err("/* open"),
        ("comment is never closed; add '*/'".into(), 1, 1)
    );
    assert_eq!(
        err("async async fn f() {}").0,
        "this modifier is written twice"
    );
    assert_eq!(
        err("struct S { 1 }").0,
        "expected a member (let, var, fn, const, ...) or '}'"
    );
}

#[test]
fn deep_nesting_is_an_error_not_a_crash() {
    for (open, close) in [
        ("(", ")"),
        ("[", "]"),
        ("-", ""),
        ("{", "}"),
        ("f(", ")"),
        ("if a {", "}"),
    ] {
        let src = format!("fn f() {{ {}1{} }}", open.repeat(5000), close.repeat(5000));
        assert_eq!(
            err(&src).0,
            "code is nested too deeply (limit 100)",
            "{open}"
        );
    }
    let ty = format!("fn f(a: {}Int{}) {{}}", "[".repeat(5000), "]".repeat(5000));
    assert_eq!(err(&ty).0, "code is nested too deeply (limit 100)");
    let strings = format!("fn f() {{ {}1{} }}", "\"\\(".repeat(100), ")\"".repeat(100));
    assert!(parse(&strings).is_err());
    let ok = format!("fn f() {{ {}1{} }}", "(".repeat(90), ")".repeat(90));
    assert!(parse(&ok).is_ok());
}

#[test]
fn render_formats_file_line_column() {
    let src = "fn main() {\n    §\n}";
    let d = parse(src).unwrap_err();
    assert_eq!(
        d.render("a.varde", src),
        "a.varde:2:5: error: unexpected character '§'"
    );
}

// ----- regressions from the V1 review -----

#[test]
fn cast_binds_tighter_than_coalesce() {
    assert!(matches!(
        expr("v as? Int ?? 0"),
        ExprKind::Binary(BinOp::Coalesce, lhs, _) if matches!(lhs.kind, ExprKind::Cast { optional: true, .. })
    ));
    assert!(matches!(
        expr("v is Int? && b"),
        ExprKind::Binary(BinOp::And, ..)
    ));
    // A `?` that touches the type still makes it optional.
    let ExprKind::Cast { ty, .. } = expr("v as Int??") else {
        panic!()
    };
    assert!(matches!(ty.kind, TypeExpr::Optional(_)));
    assert!(err("fn f(a: Int?????????) {}").0.contains("too many '?'"));
}

#[test]
fn long_chains_are_an_error_not_a_crash() {
    let too_long = "expression is too long or too deeply nested (limit 1000); split it up";
    for chain in ["+1", ".a", "(1)", "[1]", "!"] {
        let src = format!("fn f() {{\n let x = a{}\n}}", chain.repeat(300_000));
        assert_eq!(err(&src).0, too_long, "{chain}");
    }
    let ok = format!(
        "fn f() {{\n let x = 1{}\n let y = a{}\n}}",
        "+1".repeat(900),
        ".b".repeat(900)
    );
    assert!(parse(&ok).is_ok());
    // Chains in the first operand add up along the path, even though the
    // nesting is far below its own limit.
    let left = format!(
        "fn f() {{ {}1{} }}",
        "(".repeat(45),
        ")+1+1+1+1+1+1+1+1+1+1+1+1+1+1+1+1+1+1+1+1+1+1+1+1+1".repeat(45)
    );
    assert_eq!(err(&left).0, too_long);
    // In the last operand they do not: that tree is shallow.
    let right = format!(
        "fn f() {{ {}1{} }}",
        "(1+1+1+1+1+1+1+1+1+1+1+1+1+1+1+1+1+1+1+1+".repeat(45),
        ")".repeat(45)
    );
    assert!(parse(&right).is_ok());
}

#[test]
fn else_if_chains_are_not_nesting() {
    let chain = |n: usize| {
        let mut src = String::from("fn f(x: Int) -> Int {\n if x == 0 { 0 }");
        for i in 1..n {
            src.push_str(&format!(" else if x == {i} {{ {i} }}"));
        }
        src + " else { -1 }\n}"
    };
    let ExprKind::If { els, .. } = expr("if a { 1 } else if b { 2 } else { 3 }") else {
        panic!()
    };
    assert!(matches!(
        els.unwrap().kind,
        ExprKind::If { els: Some(_), .. }
    ));
    assert!(parse(&chain(150)).is_ok());
    assert!(err(&chain(100_000)).0.starts_with("expression is too long"));
}

#[test]
fn reserved_words_are_fine_as_member_names() {
    assert!(matches!(expr("a.is"), ExprKind::Member(_, n) if n.name == "is"));
    assert!(matches!(expr("a?.match"), ExprKind::OptMember(_, n) if n.name == "match"));
    let src = "#språk norsk\nfunksjon f(klokke: Clock) {\n klokke.vent(1)\n a.er\n}";
    let file = parse(src).unwrap_or_else(|d| panic!("{}", d.render("t", src)));
    let ItemKind::Fn(f) = &file.items[0].kind else {
        panic!()
    };
    let Stmt::Expr(Expr {
        kind: ExprKind::Call { callee, .. },
        ..
    }) = &f.body.as_ref().unwrap().stmts[0]
    else {
        panic!()
    };
    assert!(matches!(&callee.kind, ExprKind::Member(_, n) if n.name == "vent"));
}

#[test]
fn directives_generics_and_function_types() {
    assert!(
        parse("#språk norsk // med kommentar\nfunksjon f() {}")
            .unwrap()
            .norwegian
    );
    assert!(
        err("#språk norsk\n#lang en\nfn f() {}")
            .0
            .contains("only one")
    );
    assert!(err("fn f<>() {}").0.contains("type parameter name"));
    let file = parse("fn f(a: blocking (Int) -> Int, b: async () throws -> ()) {}").unwrap();
    let ItemKind::Fn(f) = &file.items[0].kind else {
        panic!()
    };
    assert!(matches!(
        f.params[0].ty.kind,
        TypeExpr::Fn {
            blocking: true,
            is_async: false,
            ..
        }
    ));
    assert!(matches!(
        f.params[1].ty.kind,
        TypeExpr::Fn {
            blocking: false,
            is_async: true,
            ..
        }
    ));
}

#[test]
fn error_spans_end_on_character_boundaries() {
    for src in [
        "fn main() { let a = 1å }",
        "fn f() { \"\\é\" }",
        "fn f() { let a\u{30a} = 1 }",
        "§",
        "fn f() { 1 § }",
    ] {
        let d = parse(src).unwrap_err();
        assert!(
            src.is_char_boundary(d.span.start) && src.is_char_boundary(d.span.end),
            "{src}"
        );
    }
    assert!(
        err("fn f() { let a\u{30a} = 1 }")
            .0
            .starts_with("combining accent")
    );
}

/// The deepest input the limits allow must parse within 1 MiB of stack,
/// the default stack of a WebAssembly module (docs/decisions.md D16).
/// An overflow aborts the test binary, which fails the run.
#[test]
fn deepest_allowed_input_fits_in_one_mebibyte_of_stack() {
    let cases = [
        ("fn f() { ", "(", "1", ")", " }"),
        ("fn f() { ", "[", "1", "]", " }"),
        ("fn f() { ", "-", "1", "", " }"),
        ("fn f() { ", "{", "1", "}", " }"),
        ("fn f() { ", "f(", "1", ")", " }"),
        ("fn f() { ", "if a {", "1", "}", " }"),
        ("fn f() { ", "g { ", "1", " }", " }"),
        ("fn f() { ", "match a { _ => ", "1", " }", " }"),
        ("fn f() { ", "a[", "1", "]", " }"),
        ("fn f() { ", "\"\\(", "1", ")\"", " }"),
        ("fn f(a: ", "[", "Int", "]", ") {}"),
        ("fn f() { ", "(", "a.b.c.d.e.f.g.h.i.j.k.l", ")", " }"),
    ];
    let build = |c: &(&str, &str, &str, &str, &str), n: usize| {
        format!("{}{}{}{}{}", c.0, c.1.repeat(n), c.2, c.3.repeat(n), c.4)
    };
    // The largest depth each construct may reach.
    let deepest: Vec<String> = cases
        .iter()
        .map(|c| {
            let n = (1..200)
                .take_while(|&n| parse(&build(c, n)).is_ok())
                .last()
                .unwrap_or(0);
            assert!(n >= 15, "{:?} parses only to depth {n}", c.1);
            build(c, n)
        })
        .collect();
    let parsed = std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(move || deepest.iter().filter(|s| parse(s).is_ok()).count())
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(parsed, cases.len());
}

#[test]
fn lexer_keeps_comments_and_the_directive() {
    let src = "#språk norsk // modus\n/// doc\nfunksjon f() { // slutt\n  /* a /* b */ c */ 1\n}\n// sist";
    let lexed = lex(src).unwrap();
    let texts: Vec<&str> = lexed
        .comments
        .iter()
        .map(|s| &src[s.start..s.end])
        .collect();
    assert_eq!(
        texts,
        [
            "#språk norsk // modus",
            "/// doc",
            "// slutt",
            "/* a /* b */ c */",
            "// sist"
        ]
    );
    // Comments are not tokens.
    assert_eq!(
        lexed.tokens.len(),
        lex("#språk norsk\nfunksjon f() {\n 1\n}")
            .unwrap()
            .tokens
            .len()
    );
}
