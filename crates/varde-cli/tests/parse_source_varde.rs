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
            "p5_hint_before",
            "const A = retrun 2 3\nconst B = 3\n".into(),
        ),
        (
            "p5_norwegian_hint_before",
            "const A = hvis 2 3\nconst B = 3\n".into(),
        ),
        (
            "import_hint_before",
            "import retrun a\nconst B = 3\n".into(),
        ),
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

/// Declarations written by hand (V10.3.5): every branch of `item`,
/// `unit`, `fn_decl`, `signature`, `param`, `generics`, `conforms`,
/// `type_decl`, `members` and `member`, every error they give, and the
/// recovery inside a body (P2, P4, P5, P8, D104).
fn decl_files() -> Vec<File> {
    let texts: Vec<(&str, &str)> = vec![
        ("fn_plain", "fn f() {}\n"),
        (
            "fn_full",
            "pub async fn f<T: A & B, U>(a: Int, b: T = 1) throws -> [T] {\n    return a\n}\n",
        ),
        (
            "fn_mods",
            "static mut blocking comptime fn f() {}\nasync fn g() {}\n",
        ),
        ("fn_mod_twice", "async async fn f() {}\nfn g() {}\n"),
        ("fn_mod_no_fn", "static f() {}\nfn g() {}\n"),
        ("fn_no_name", "fn () {}\nfn g() {}\n"),
        ("fn_no_paren", "fn f {}\nfn g() {}\n"),
        ("fn_no_body", "fn f()\nfn g() {}\n"),
        ("fn_ret_no_type", "fn f() -> {}\n"),
        ("fn_empty_generics", "fn f<>() {}\nfn g() {}\n"),
        (
            "fn_generic_errors",
            "fn f<1>() {}\nfn g<T:>() {}\nfn h<T, U() {}\n",
        ),
        (
            "fn_param_errors",
            "fn f(a) {}\nfn g(a Int) {}\nfn h(a: Int = ) {}\nfn i(1) {}\n",
        ),
        (
            "fn_params_newlines",
            "fn f(\n    a: Int,\n    b: Int,\n) {}\n",
        ),
        (
            "fn_body_errors",
            "fn f() {\n    let = 1\n    g()\n}\nfn h() {\n",
        ),
        ("fn_attrs", "@inline\n@test(\"a\")\nfn f() {}\n"),
        (
            "struct_full",
            "pub struct P<T>: Equatable, Hashable {\n    let x: Int\n    var y: T = 0\n    weak var w: P?\n    const C = 1\n    pub static fn make() -> P { P(x: 1, y: 2) }\n    @inline mut fn m() {}\n}\n",
        ),
        (
            "class_full",
            "class C: Base {\n    var a = [1, 2]\n    init_like fn f() {}\n}\n",
        ),
        (
            "struct_errors",
            "struct {\n}\nstruct S\nstruct T: {\n}\nstruct U {\n",
        ),
        (
            "member_errors",
            "struct S {\n    let = 1\n    var x\n    let y Int\n    weak let\n    weak fn f() {}\n    retrun 1\n    1 + 2\n    let z: Int\n}\n",
        ),
        (
            "member_sep",
            "struct S {\n    let a: Int let b: Int\n    let c: Int retrun\n    let d: Int\n}\n",
        ),
        (
            "member_brackets",
            "struct S {\n    let a = f(1,\n        2) +\n    let b = 2\n}\n",
        ),
        ("member_semicolons", "struct S { let a = 1; let b = 2 }\n"),
        ("member_eof", "struct S {\n    let a = 1\n"),
        (
            "enum_full",
            "enum E: Error {\n    a, b\n    c(Int, String)\n    d(x: Int, y: [String])\n    e\n    fn f() -> Int { 1 }\n}\n",
        ),
        ("enum_case_word", "enum E {\n    case a\n    b\n}\n"),
        ("enum_case_alone", "enum E {\n    case\n    case(Int)\n}\n"),
        ("enum_p8", "enum E {\n    a(Int), b(\n    c\n}\n"),
        (
            "enum_p8_tail",
            "enum E {\n    a(Int), b(String), 1\n    c\n}\n",
        ),
        ("enum_d104_eof", "enum E {\n    a(Int), b(\n"),
        (
            "enum_d104_eof_then",
            "enum E {\n    a(Int), b(\nfn f() {}\n",
        ),
        ("enum_space_paren", "enum E {\n    a (Int)\n}\n"),
        ("enum_pub_case", "enum E {\n    pub a\n    @x b\n}\n"),
        (
            "enum_generic",
            "enum Res<T, E: Error> {\n    ok(T)\n    err(E)\n}\n",
        ),
        (
            "protocol_full",
            "protocol P<T>: Q, R {\n    fn a()\n    @x mut fn b(x: Int) -> T\n    static fn c() throws; async fn d() {}\n}\n",
        ),
        (
            "protocol_errors",
            "protocol P {\n    let x: Int\n}\nprotocol Q {\n    fn a() fn b()\n}\nprotocol {\n}\nprotocol R\nfn f() {}\n",
        ),
        ("protocol_eof", "protocol P {\n    fn a()\n"),
        (
            "extend_full",
            "extend [Int]: P {\n    fn sum() -> Int { 0 }\n}\nextend Map<String, Int> {\n}\n",
        ),
        (
            "extend_errors",
            "extend {\n}\nextend Int: {\n}\nextend Int\nfn f() {}\n",
        ),
        (
            "app_full",
            "app Teller {\n    @tilstand var antall = 0\n    uses fil: FileHandle\n    vis {\n        Kolonne(avstand: .m) {\n            Tekst(\"Trykk: \\(antall)\")\n            Knapp(\"Øk\") { antall += 1 }\n        }\n    }\n    fn f() {}\n}\n",
        ),
        (
            "app_view_word",
            "app A {\n    view {\n        Tekst(\"a\")\n    }\n    view\n    uses\n    uses x\n    restart 1\n}\n",
        ),
        (
            "component_full",
            "component Kort<T>(tittel: String, verdi: T = 0) {\n    vis {\n        Tekst(tittel)\n    }\n}\n",
        ),
        (
            "component_errors",
            "component K {\n}\ncomponent L(a) {\n}\ncomponent M<>() {\n}\nfn f() {}\n",
        ),
        (
            "service_full",
            "service Logg {\n    uses nett: Net\n    var n = 0\n    message skriv(tekst: String) throws -> Int {\n        n += 1\n        return n\n    }\n    restart .always\n}\n",
        ),
        (
            "service_errors",
            "service S {\n    message (x: Int) {}\n    message m(x: Int)\n    restart\n    vis { }\n}\n",
        ),
        (
            "compiler_unit",
            "compiler K {\n    fn f() {}\n}\nkompilator L {\n}\n",
        ),
        (
            "unit_words_as_names",
            "fn app() {}\nfn f() {\n    let service = 1\n    app = 2\n}\n",
        ),
        ("unit_no_name", "app {\n}\nservice\nfn f() {}\n"),
        (
            "mistyped_decls",
            "fucn f() {}\nstrcut S {}\nenmu E {}\nprotcol P {}\nextedn E {}\nfn g() {}\n",
        ),
        (
            "p1_after_unit",
            "fn f() {\n    let a = )\n}\napp A {\n}\nconst B = 2\n",
        ),
        ("p6_fn", "fn f() {\n    let a = 1\nfn g() {}\n"),
        ("p6_struct", "fn f() {\n    if a {\nstruct S {}\n"),
        (
            "skip_to_unit",
            "const A = )\napp X {\n}\nconst B = )\nservice Y {\n}\nconst C = )\ncomponent Z() {\n}\n",
        ),
        (
            "skip_to_mods",
            "const A = )\nasync fn f() {}\nconst B = )\nstatic fn g() {}\n",
        ),
        (
            "norwegian_decls",
            "#språk norsk\nfunksjon f(a: Int) -> Int {\n    returner a\n}\nstruktur S {\n    la x: Int\n}\nkomponent K(t: String) {\n    vis {\n        Tekst(t)\n    }\n}\ntjeneste T {\n    melding m() {}\n}\n",
        ),
        (
            "norwegian_english_decl",
            "#språk norsk\nfn f() {}\nstruct S {}\n",
        ),
        ("nested_fn_in_body", "fn f() {\n    fn g() {}\n}\n"),
        (
            "deep_members",
            "struct S {\n    fn f() {\n        match x {\n            .a(let b) => { if b { [1: 2] } }\n            _ => {}\n        }\n    }\n}\n",
        ),
        (
            "member_at_mistyped",
            "struct S {\n    lte x = 1\n    fnn f() {}\n    let y = 2\n}\n",
        ),
        (
            "import_name_errors",
            "import a.1\nimport b as 1\n@1\nconst A = 1\n",
        ),
        ("three_bounds", "struct S<T: A & B & C>: P, Q, R {\n}\n"),
        ("enum_sep_hint", "enum E {\n    retrun a\n    b\n}\n"),
        (
            "member_sep_hint",
            "struct S {\n    let a = retrun x y\n    let b = 1\n}\n",
        ),
        (
            "member_sep_norwegian_hint",
            "struct S {\n    let a = hvis x y\n    let b = 1\n}\n",
        ),
        ("too_many_member_errors", ""),
    ];
    let mut files: Vec<File> = texts
        .into_iter()
        .map(|(name, source)| File {
            name: name.to_string(),
            source: source.to_string(),
        })
        .collect();
    let many: String = (0..60).map(|i| format!("    let x{i} = )\n")).collect();
    files.last_mut().unwrap().source = format!("struct S {{\n{many}}}\nfn f() {{}}\n");
    files
}

/// Declarations written by hand: every declaration, member and unit, with
/// errors and recovery (V10.3.5).
#[test]
fn parse_declaration_files_match_rust() {
    corpus::big_stack(|| check("decls", &decl_files()));
}

/// The hand-written declaration files alone reach every feature of the
/// schema outside the body grammar (items, members, units, functions,
/// fields, cases, imports, the file's mode) and every error message of the
/// declaration functions, as Rust's reference dumper records them.
///
/// Two messages cannot be reached and are left out: "expected a name"
/// (`unit`, `uses` and a named case field are only entered when the next
/// token is a name) and "expected a message name" (likewise for
/// `message`).
#[test]
fn declaration_files_cover_the_parser() {
    corpus::big_stack(|| {
        let mut files = decl_files();
        files.extend(written_files());
        let mut seen = BTreeSet::new();
        let mut dumps = String::new();
        for f in &files {
            let (file, _) = varde_syntax::parse_all(&f.source);
            seen.extend(ast_dump::features(&file));
            dumps.push_str(&ast_dump::dump_parse(&f.source));
        }
        let body = [
            "ExprKind::",
            "PatternKind::",
            "TypeExpr::",
            "Stmt::",
            "UnOp::",
            "BinOp::",
            "AssignOp::",
            "Cond::",
            "StrPart::",
            "Block.",
            "Arm.",
            "Catch.",
            "PatArg.",
            "Arg.",
            "Closure.",
            "ClosureParam.",
            "ElseIf.",
        ];
        let wanted: Vec<String> =
            ast_dump::ast_universe(include_str!("../../varde-syntax/src/ast.rs"))
                .into_iter()
                .filter(|f| !body.iter().any(|p| f.starts_with(p)))
                .collect();
        let missing: Vec<&String> = wanted.iter().filter(|f| !seen.contains(*f)).collect();
        println!(
            "declaration files cover {} of {} declaration features",
            wanted.len() - missing.len(),
            wanted.len()
        );
        assert!(
            missing.is_empty(),
            "declaration features without a case: {missing:?}"
        );
        let messages = [
            "this modifier is written twice",
            "expected 'fn'",
            "expected a function name after 'fn'",
            "expected '(' after the function name",
            "expected '{' to start the function body",
            "expected a parameter name",
            "expected ':' and a type after the parameter name",
            "expected a type parameter name between '<' and '>'",
            "expected a type parameter name",
            "expected a protocol name",
            "expected '{' to start the protocol body",
            "expected a function requirement ('fn ...') or '}'",
            "expected '(' to start the component's parameters",
            "expected a type name",
            "expected '{' to start the body",
            "expected a member (let, var, fn, const, ...) or '}'",
            "expected 'var' or 'let' after 'weak'",
            "expected a field name",
            "expected ':' between the name and its type",
            "expected ':' and a handle type after the name",
            "enum cases are written without 'case'",
            "expected a case name",
            "expected a declaration: fn, struct, class, enum, protocol, extend, const, app, component, service or kompilator",
            "expected a module name after 'import'",
            "expected a name after '.'",
            "expected a name after 'as'",
            "expected an attribute name after '@'",
            "expected a constant name after 'const'",
            "expected '=' and a value; a constant must have a value",
        ];
        let absent: Vec<&&str> = messages
            .iter()
            .filter(|m| !dumps.contains(&format!("en=\"{}\"", m.replace('"', "\\\""))))
            .collect();
        assert!(
            absent.is_empty(),
            "declaration errors without a case: {absent:?}"
        );
    });
}

/// Number of parallel parts of the ok corpus.
const OK_PARTS: usize = 8;

/// Plan §12, V10.3.5: every source that must parse without errors: the ok
/// files, the examples, the run programs, the synthetic cases without
/// errors, the spec blocks, `std/`, the template, the stage0 probes and
/// `compiler/*.varde` (the parser files included). Rust must find no
/// error in any of them except the synthetic lexer cases, which are left
/// out when they have errors.
fn ok_corpus() -> Vec<File> {
    let mut out = Vec::new();
    let mut unexpected = Vec::new();
    for s in corpus::full() {
        if s.group == "tests/parse/err" {
            continue;
        }
        let (_, errors) = varde_syntax::parse_all(&s.text);
        if !errors.is_empty() {
            if s.group != "synthetic" {
                unexpected.push(s.name.clone());
            }
            continue;
        }
        out.push(File {
            name: s.name,
            source: s.text,
        });
    }
    assert!(
        unexpected.is_empty(),
        "ok sources with Rust errors: {unexpected:?}"
    );
    out
}

/// Part `k` of `parts` of `files`: the files dealt largest first to the
/// part with the fewest lines so far, so the parts take about the same
/// time.
fn balanced_part(mut files: Vec<File>, parts: usize, k: usize) -> Vec<File> {
    files.sort_by(|a, b| {
        b.source
            .lines()
            .count()
            .cmp(&a.source.lines().count())
            .then(a.name.cmp(&b.name))
    });
    let mut load = vec![0usize; parts];
    let mut out: Vec<Vec<File>> = (0..parts).map(|_| Vec::new()).collect();
    for f in files {
        let i = (0..parts).min_by_key(|&i| (load[i], i)).unwrap();
        load[i] += f.source.lines().count() + 1;
        out[i].push(f);
    }
    out.swap_remove(k)
}

fn ok_part(k: usize) -> Vec<File> {
    balanced_part(ok_corpus(), OK_PARTS, k)
}

fn ok_corpus_part(k: usize) {
    corpus::big_stack(move || {
        let files = ok_part(k);
        check(&format!("ok{k}"), &files);
    });
}

/// The ok corpus: both modes, every group, and the parser's own files.
#[test]
fn ok_corpus_has_every_group() {
    let files = ok_corpus();
    let lines: usize = files.iter().map(|f| f.source.lines().count()).sum();
    for prefix in [
        "examples/",
        "tests/parse/ok/",
        "tests/run/",
        "spec/",
        "compiler/",
        "std/",
        "templates/app/",
        "tests/stage0/",
    ] {
        assert!(
            files.iter().any(|f| f.name.starts_with(prefix)),
            "no {prefix} file"
        );
    }
    for name in [
        "compiler/parser_core.varde",
        "compiler/parser_expr.varde",
        "compiler/parser_item.varde",
        "compiler/parse.varde",
    ] {
        assert!(files.iter().any(|f| f.name == name), "{name} is missing");
    }
    assert!(files.iter().any(|f| f.source.contains("#språk norsk")));
    let total: usize = (0..OK_PARTS).map(|k| ok_part(k).len()).sum();
    assert_eq!(total, files.len(), "the parts cover the corpus once");
    println!("ok corpus: {} files, {lines} lines", files.len());
}

/// A fixed sample of the ok corpus for `just check` (D98): the smallest
/// file of each group, and the smallest Norwegian file.
#[test]
fn parse_ok_corpus_sample_matches_rust() {
    corpus::big_stack(|| {
        let files = ok_corpus();
        let mut sample: Vec<File> = Vec::new();
        let group = |name: &str| {
            name.rsplit_once('/')
                .map_or(String::new(), |(g, _)| g.to_string())
        };
        let mut groups: Vec<String> = files.iter().map(|f| group(&f.name)).collect();
        groups.sort();
        groups.dedup();
        let smallest = |keep: &dyn Fn(&File) -> bool| {
            files
                .iter()
                .filter(|f| keep(f))
                .min_by_key(|f| (f.source.len(), f.name.clone()))
                .map(|f| File {
                    name: f.name.clone(),
                    source: f.source.clone(),
                })
        };
        for g in &groups {
            sample.extend(smallest(&|f: &File| &group(&f.name) == g));
        }
        sample.extend(smallest(&|f: &File| f.source.contains("#språk norsk")));
        check("ok_sample", &sample);
    });
}

/// Plan §12, V10.3.5 (part 0 of `OK_PARTS`).
#[test]
#[ignore = "large volume: run by `just parser-slow` (in `just ci`)"]
fn parse_ok_corpus_matches_rust_0() {
    ok_corpus_part(0);
}

#[test]
#[ignore = "large volume: run by `just parser-slow` (in `just ci`)"]
fn parse_ok_corpus_matches_rust_1() {
    ok_corpus_part(1);
}

#[test]
#[ignore = "large volume: run by `just parser-slow` (in `just ci`)"]
fn parse_ok_corpus_matches_rust_2() {
    ok_corpus_part(2);
}

#[test]
#[ignore = "large volume: run by `just parser-slow` (in `just ci`)"]
fn parse_ok_corpus_matches_rust_3() {
    ok_corpus_part(3);
}

#[test]
#[ignore = "large volume: run by `just parser-slow` (in `just ci`)"]
fn parse_ok_corpus_matches_rust_4() {
    ok_corpus_part(4);
}

#[test]
#[ignore = "large volume: run by `just parser-slow` (in `just ci`)"]
fn parse_ok_corpus_matches_rust_5() {
    ok_corpus_part(5);
}

#[test]
#[ignore = "large volume: run by `just parser-slow` (in `just ci`)"]
fn parse_ok_corpus_matches_rust_6() {
    ok_corpus_part(6);
}

#[test]
#[ignore = "large volume: run by `just parser-slow` (in `just ci`)"]
fn parse_ok_corpus_matches_rust_7() {
    ok_corpus_part(7);
}

/// Number of parallel parts of the error corpus.
const ERR_PARTS: usize = 4;

/// Plan §12, V10.3.6: every source that must give errors: the files in
/// `tests/parse/err/` and the synthetic lexer cases with errors. Rust must
/// find at least one error in each err file.
fn err_corpus() -> Vec<File> {
    let mut out = Vec::new();
    let mut clean = Vec::new();
    for s in corpus::base() {
        if s.group != "tests/parse/err" && s.group != "synthetic" {
            continue;
        }
        let (_, errors) = varde_syntax::parse_all(&s.text);
        if errors.is_empty() {
            if s.group == "tests/parse/err" {
                clean.push(s.name.clone());
            }
            continue;
        }
        out.push(File {
            name: s.name,
            source: s.text,
        });
    }
    assert!(
        clean.is_empty(),
        "err files without a Rust error: {clean:?}"
    );
    out
}

fn err_corpus_part(k: usize) {
    corpus::big_stack(move || {
        let files = balanced_part(err_corpus(), ERR_PARTS, k);
        check(&format!("err{k}"), &files);
    });
}

/// A fixed sample of the error corpus for `just check` (D98): every eighth
/// file by name.
#[test]
fn parse_err_corpus_sample_matches_rust() {
    corpus::big_stack(|| {
        let mut files = err_corpus();
        files.sort_by(|a, b| a.name.cmp(&b.name));
        let sample: Vec<File> = files.into_iter().step_by(8).collect();
        check("err_sample", &sample);
    });
}

/// Plan §12, V10.3.6: the whole error list and the whole partial tree of
/// every err file equal Rust's (part 0 of `ERR_PARTS`).
#[test]
#[ignore = "large volume: run by `just parser-slow` (in `just ci`)"]
fn parse_err_corpus_matches_rust_0() {
    err_corpus_part(0);
}

#[test]
#[ignore = "large volume: run by `just parser-slow` (in `just ci`)"]
fn parse_err_corpus_matches_rust_1() {
    err_corpus_part(1);
}

#[test]
#[ignore = "large volume: run by `just parser-slow` (in `just ci`)"]
fn parse_err_corpus_matches_rust_2() {
    err_corpus_part(2);
}

#[test]
#[ignore = "large volume: run by `just parser-slow` (in `just ci`)"]
fn parse_err_corpus_matches_rust_3() {
    err_corpus_part(3);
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

/// The string literals of a Rust source, in order. Comments are skipped;
/// the source has no raw strings or `'"'` characters (checked by the
/// caller's expectations: a missed literal can only make the wanted set
/// smaller, and the count of sites is printed).
fn string_literals(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = src.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '/' if chars.peek() == Some(&'/') => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            }
            '"' => {
                let mut text = String::new();
                while let Some(c) = chars.next() {
                    match c {
                        '\\' => {
                            if let Some(next) = chars.next() {
                                text.push(next);
                            }
                        }
                        '"' => break,
                        _ => text.push(c),
                    }
                }
                out.push(text);
            }
            _ => {}
        }
    }
    out
}

/// The string literal at the start of `s` and the text after it.
fn literal_at(s: &str) -> Option<(String, &str)> {
    let body = s.strip_prefix('"')?;
    let mut text = String::new();
    let mut chars = body.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '\\' => text.extend(chars.next().map(|(_, c)| c)),
            '"' => return Some((text, &body[i + 1..])),
            _ => text.push(c),
        }
    }
    None
}

/// Every English error message `parser.rs` can give, read from its
/// source: what `expect`, `ident` and `member_name` are told to expect,
/// the literal messages (those with a parser code, E0101–E0128, and those
/// starting with "expected"), and `list`'s "',' or" message for each
/// closer it is called with. Returns the messages and the number of call
/// sites read.
fn parser_messages(src: &str) -> (BTreeSet<String>, usize) {
    let mut out = BTreeSet::new();
    let mut sites = 0;
    for (call, skip) in [(".expect(", 1), (".ident(", 0), (".member_name(", 0)] {
        for (at, m) in src.match_indices(call) {
            let mut rest = &src[at + m.len()..];
            if skip == 1 {
                let Some((_, after)) = literal_at(rest) else {
                    continue;
                };
                rest = after
                    .trim_start()
                    .strip_prefix(',')
                    .unwrap_or("")
                    .trim_start();
            }
            if let Some((what, _)) = literal_at(rest) {
                out.insert(format!("expected {what}"));
                sites += 1;
            }
        }
    }
    let closers: BTreeSet<&str> = src
        .match_indices(".list(\"")
        .filter_map(|(at, m)| src[at + m.len()..].split('"').next())
        .collect();
    for lit in string_literals(src) {
        if lit.contains("{what}") {
            // `expect` and `ident` themselves: their messages are read
            // from the call sites above.
            continue;
        } else if lit.contains("{close}") {
            sites += 1;
            for close in &closers {
                out.insert(lit.replace("{close}", close));
            }
        } else {
            let code = varde_syntax::messages::lookup(&lit).code;
            if lit.starts_with("expected ") || (code.starts_with("E01") && code != "E0100") {
                out.insert(lit);
                sites += 1;
            }
        }
    }
    (out, sites)
}

/// The key a parser error is counted under: its code, or for the general
/// message E0100 the code and what was expected.
fn message_key(message: &str) -> String {
    let code = varde_syntax::messages::lookup(message).code;
    match message
        .strip_prefix("expected ")
        .filter(|_| code == "E0100")
    {
        Some(what) => format!("E0100 expected {what}"),
        None => code.to_string(),
    }
}

/// Messages of the Rust parser that no file can trigger, with the reason.
/// Each must still be a site in `parser.rs`; the test fails if one of them
/// is triggered after all, so the list cannot go stale.
const UNREACHABLE: &[(&str, &str)] = &[
    (
        "expected '('",
        "`call_args` is only called when the next token is '(' (attributes and postfix calls)",
    ),
    (
        "expected a name",
        "every site is entered only when the next token is a name (`unit` via `at_unit`, \
         `uses`, named arguments, case fields and pattern labels, pattern paths, closure \
         parameters), except a closure parameter after ',', where `closure_head` fails and \
         `closure` rolls back and reads the brace as statements",
    ),
    (
        "expected a message name",
        "`message` and `melding` are only members when a name follows",
    ),
    (
        "expected 'if'",
        "`if_expr` always links at least one branch before the chain is built",
    ),
];

/// Plan §9, "mechanical coverage": every error message the Rust parser can
/// give is read from `parser.rs` (the parser codes E0101–E0128 and every
/// E0100 argument: the table phrases used there and the quoted symbols),
/// and each must be triggered by at least one file of the corpora the
/// Varde parser is compared on. A new message without a test turns this
/// red. Messages that cannot be reached are listed in `UNREACHABLE`.
#[test]
fn parser_error_sites_are_covered() {
    corpus::big_stack(|| {
        let src = include_str!("../../varde-syntax/src/parser.rs");
        let src = src.split("#[cfg(test)]").next().unwrap_or(src);
        let (messages, sites) = parser_messages(src);
        let untranslated: Vec<&String> = messages
            .iter()
            .filter(|m| {
                let entry = varde_syntax::messages::lookup(m);
                !entry.complete || entry.code == varde_syntax::messages::UNKNOWN
            })
            .collect();
        assert!(
            untranslated.is_empty(),
            "parser messages without a code or Norwegian text: {untranslated:?}"
        );
        let wanted: BTreeSet<String> = messages.iter().map(|m| message_key(m)).collect();
        let catalogue: BTreeSet<String> = varde_syntax::messages::catalogue()
            .map(|(code, _, _)| code)
            .filter(|c| c.starts_with("E01") && *c != "E0100")
            .map(str::to_string)
            .collect();
        let without_site: Vec<&String> =
            catalogue.iter().filter(|c| !wanted.contains(*c)).collect();
        assert!(
            without_site.is_empty(),
            "parser codes in the catalogue without a site in parser.rs: {without_site:?}"
        );

        let mut files = err_corpus();
        files.extend(decl_files());
        files.extend(written_files());
        files.extend(body_corpus());
        files.extend(ok_corpus());
        let mut seen = BTreeSet::new();
        for f in &files {
            let (_, errors) = varde_syntax::parse_all(&f.source);
            seen.extend(errors.iter().map(|d| message_key(&d.message)));
        }
        let unreachable: BTreeSet<String> =
            UNREACHABLE.iter().map(|(m, _)| message_key(m)).collect();
        let missing: Vec<&String> = wanted
            .iter()
            .filter(|w| !seen.contains(*w) && !unreachable.contains(*w))
            .collect();
        let stale: Vec<&String> = unreachable
            .iter()
            .filter(|u| seen.contains(*u) || !wanted.contains(*u))
            .collect();
        println!(
            "{sites} sites in parser.rs give {} messages; {} files trigger {} of them ({} unreachable)",
            wanted.len(),
            files.len(),
            wanted.iter().filter(|w| seen.contains(*w)).count(),
            unreachable.len()
        );
        assert!(
            missing.is_empty(),
            "parser messages without a file: {missing:?}"
        );
        assert!(
            stale.is_empty(),
            "listed as unreachable but triggered or gone: {stale:?}"
        );
    });
}

/// The names of a file's items, in order (`<kind>` for items without a
/// name the checks below need).
fn item_names(file: &varde_syntax::File) -> Vec<String> {
    use varde_syntax::ItemKind;
    file.items
        .iter()
        .map(|item| match &item.kind {
            ItemKind::Fn(d) => d.name.name.clone(),
            ItemKind::Type(d) => d.name.name.clone(),
            ItemKind::Protocol(_) => "<protocol>".to_string(),
            ItemKind::Const(_) => "<const>".to_string(),
            _ => "<other>".to_string(),
        })
        .collect()
}

/// The number of statements in the body of function `name`.
fn body_len(file: &varde_syntax::File, name: &str) -> Option<usize> {
    file.items.iter().find_map(|item| match &item.kind {
        varde_syntax::ItemKind::Fn(d) if d.name.name == name => {
            d.body.as_ref().map(|b| b.stmts.len())
        }
        _ => None,
    })
}

/// The type declaration `name`.
fn type_decl<'a>(file: &'a varde_syntax::File, name: &str) -> Option<&'a varde_syntax::TypeDecl> {
    file.items.iter().find_map(|item| match &item.kind {
        varde_syntax::ItemKind::Type(d) if d.name.name == name => Some(d),
        _ => None,
    })
}

/// What a file marked `// partial: P<rule>` must show in Rust's result,
/// beyond having errors: the partial tree the rule keeps (plan v10.3 §4).
/// The files are written to this shape; the dumps themselves are compared
/// with the Varde parser by the error corpus tests.
fn partial_evidence(rule: u32, src: &str) -> Result<(), String> {
    let (file, errors) = varde_syntax::parse_all(src);
    let codes: Vec<&str> = errors.iter().map(|d| d.code()).collect();
    let names = item_names(&file);
    let has = |code: &str| codes.contains(&code);
    let ok = match rule {
        // The failing item is dropped; the items around it stay.
        1 => names == ["f", "h"],
        // The failing member is dropped; the members around it stay.
        2 => type_decl(&file, "S").is_some_and(|d| d.members.len() == 2),
        // The failing statement is dropped; the statements around it stay.
        3 => body_len(&file, "f") == Some(2),
        // One failing requirement drops the whole protocol.
        4 => names == ["g"],
        // A missing separator keeps the statement before it; `2` becomes
        // a statement of its own.
        5 => has("E0106") && body_len(&file, "f") == Some(3),
        // An unclosed block ends at the next declaration line.
        6 => has("E0125") && names == ["f", "g"] && body_len(&file, "f") == Some(1),
        // End of file inside a block drops the enclosing item.
        7 => has("E0109") && names.is_empty(),
        // Cases finished before the error on a case line stay.
        8 => type_decl(&file, "E")
            .is_some_and(|d| d.cases.first().is_some_and(|c| c.name.name == "a")),
        // A lexer error token where an expression is expected.
        9 => ast_dump::features(&file).contains("ExprKind::Error"),
        // After 50 parser errors nothing more is parsed.
        10 => errors.len() == 51 && codes.last() == Some(&"E0126"),
        // A depth error is an ordinary error that drops the statement.
        11 => has("E0101") && body_len(&file, "f") == Some(0),
        // The statement at `)` fails at the start of the separator error
        // before it: that second error is not recorded, but the statement
        // is still dropped.
        12 => codes == ["E0106"] && body_len(&file, "f") == Some(2),
        _ => return Err(format!("no rule P{rule}")),
    };
    if errors.is_empty() {
        return Err("no error".to_string());
    }
    if !ok {
        let f = body_len(&file, "f");
        return Err(format!(
            "items {names:?}, statements in f {f:?}, errors {codes:?}"
        ));
    }
    Ok(())
}

/// Plan v10.3 §8.5: each partial-tree rule P1–P12 has at least one named
/// file in `tests/parse/err/` with the header `// partial: P<n>`, and each
/// such file shows its rule.
#[test]
fn partial_rules_are_covered() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/parse/err");
    let mut found: std::collections::BTreeMap<u32, Vec<String>> = Default::default();
    let mut failures = Vec::new();
    let mut paths: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    paths.sort();
    for path in paths {
        let src = std::fs::read_to_string(&path).unwrap();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        for line in src.lines().take_while(|l| l.starts_with("// ")) {
            let Some(value) = line.strip_prefix("// partial: ") else {
                continue;
            };
            for rule in value.split(", ") {
                let Some(n) = rule.strip_prefix('P').and_then(|n| n.parse::<u32>().ok()) else {
                    failures.push(format!("{name}: bad rule {rule:?}"));
                    continue;
                };
                if let Err(e) = partial_evidence(n, &src) {
                    failures.push(format!("{name}: P{n}: {e}"));
                }
                found.entry(n).or_default().push(name.clone());
            }
        }
    }
    for n in 1..=12 {
        match found.get(&n) {
            Some(files) => println!("P{n}: {}", files.join(", ")),
            None => failures.push(format!("P{n}: no file")),
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// ---- V10.3.7: the full differential (plan v10.3 §8.6 and §12)

/// The whole named corpus of plan §8.6: the 257 sources of V10.2 (with
/// every file added to `tests/parse/` since) and the extra sources (spec
/// blocks, `compiler/`, `std/`, the template, the stage0 probes).
fn named_corpus() -> Vec<File> {
    corpus::full()
        .into_iter()
        .map(|s| File {
            name: s.name,
            source: s.text,
        })
        .collect()
}

/// Number of parallel parts of the named corpus.
const CORPUS_PARTS: usize = 4;

fn corpus_part(k: usize) {
    corpus::big_stack(move || {
        let files = balanced_part(named_corpus(), CORPUS_PARTS, k);
        check(&format!("corpus{k}"), &files);
    });
}

/// Plan §12, V10.3.7: every source of the named corpus, with and without
/// errors, gives Rust's whole dump (errors, tree, invariants) through
/// Varde's `parse_source`. Four parts run in parallel in `just check`.
#[test]
fn varde_parser_matches_rust_on_corpus_0() {
    corpus_part(0);
}

#[test]
fn varde_parser_matches_rust_on_corpus_1() {
    corpus_part(1);
}

#[test]
fn varde_parser_matches_rust_on_corpus_2() {
    corpus_part(2);
}

#[test]
fn varde_parser_matches_rust_on_corpus_3() {
    corpus_part(3);
}

/// The parts of the named corpus are the whole corpus, once each.
#[test]
fn corpus_parts_cover_the_named_corpus() {
    let all: Vec<String> = named_corpus().into_iter().map(|f| f.name).collect();
    let mut seen: Vec<String> = (0..CORPUS_PARTS)
        .flat_map(|k| balanced_part(named_corpus(), CORPUS_PARTS, k))
        .map(|f| f.name)
        .collect();
    let mut want = all.clone();
    seen.sort();
    want.sort();
    assert_eq!(seen, want);
}

/// Plan §8.6: the corpus has at least the counts per source of the plan
/// (the bounds can only be raised).
#[test]
fn parser_corpus_has_minimum_counts() {
    let sources = corpus::full();
    let counts = corpus::check_minimum(&sources);
    for (group, n) in &counts {
        println!("{group}: {n}");
    }
    println!("total: {}", sources.len());
}

/// Plan §12, V10.3.7: the Varde parser reads every file of `compiler/`,
/// its own files included, without errors and with Rust's tree.
#[test]
fn varde_parser_parses_the_compiler_itself() {
    corpus::big_stack(|| {
        let files: Vec<File> = corpus::full()
            .into_iter()
            .filter(|s| s.group == "compiler")
            .map(|s| File {
                name: s.name,
                source: s.text,
            })
            .collect();
        for own in [
            "parse.varde",
            "parser_core.varde",
            "parser_expr.varde",
            "parser_item.varde",
        ] {
            assert!(
                files.iter().any(|f| f.name.ends_with(own)),
                "compiler/{own} is not in the corpus"
            );
        }
        for f in &files {
            let (_, errors) = varde_syntax::parse_all(&f.source);
            assert!(errors.is_empty(), "{}: Rust finds errors", f.name);
        }
        check("compiler", &files);
    });
}

const DETERMINISM_DRIVER: &str = r##"// SPDX-License-Identifier: LicenseRef-VTL-1.0
// The whole arena of `parse_source` as text: the error list, the file's
// imports and items, and per node id its span, kind, values and the ids
// of its children (as the dumper's `expand` lists them).
fn arena(src: String) -> [String] {
    let parsed = parse_source(src)
    var lines = dump_errors(src, parsed.errors)
    lines.leggTil("FILE norwegian=\(parsed.ast.norwegian) imports=\(parsed.ast.imports.antall) nodes=\(parsed.ast.nodes.antall)")
    for item in parsed.ast.items {
        lines.leggTil("item #\(item.node)")
    }
    let dumper = AstDumper(ast: parsed.ast)
    dumper.import_lines()
    var id = 0
    while id < parsed.ast.nodes.antall {
        dumper.expand(id, 0, "#\(id)")
        for task in dumper.pending {
            match task {
                .dumpText(text) => lines.leggTil(text)
                .dumpNode(node, depth, label) => lines.leggTil("  \(depth) \(label) -> #\(node)")
            }
        }
        dumper.pending.fjernAlle()
        id += 1
    }
    lines
}

extend AstDumper {
    fn import_lines() {
        var i = 0
        for imp in self.ast.imports {
            self.import_line(0, "import[\(i)]", imp)
            i += 1
        }
    }
}

// Parses `first`, then `other`, then `first` again: both arenas of
// `first` must be the same, line for line.
fn sjekk(first: String, other: String) {
    let a = arena(first)
    let b = arena(other)
    let c = arena(first)
    if a.antall != c.antall {
        print("differ: \(a.antall) and \(c.antall) lines")
        return
    }
    var i = 0
    while i < a.antall {
        if a[i] != c[i] {
            print("differ at line \(i): \(a[i]) / \(c[i])")
            return
        }
        i += 1
    }
    print("same \(a.antall) \(b.antall)")
}
"##;

/// Plan §12, V10.3.7 and §5.8 point 9: the same source gives the same
/// arena, ids included, also when another file was parsed in between
/// (state left in the lexer or parser would show). One part of the named
/// corpus per test.
fn determinism_part(k: usize) {
    corpus::big_stack(move || {
        let files = balanced_part(named_corpus(), CORPUS_PARTS, k);
        let mut main = String::from(DETERMINISM_DRIVER);
        main.push_str("\nfn main() {\n");
        for (i, f) in files.iter().enumerate() {
            let other = &files[(i + 1) % files.len()];
            main.push_str(&format!(
                "    sjekk({}, {})\n",
                lex_dump::source_literal(&f.source),
                lex_dump::source_literal(&other.source)
            ));
        }
        main.push_str("}\n");
        let out = varde_driver::run(&format!("determinism{k}"), &main, FUEL);
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), files.len(), "{out}");
        let mut total = 0;
        for (f, line) in files.iter().zip(&lines) {
            let Some(rest) = line.strip_prefix("same ") else {
                panic!("{}: {line}", f.name);
            };
            total += rest.split(' ').next().unwrap().parse::<usize>().unwrap();
        }
        println!(
            "determinism{k}: {} files, {total} arena lines, the same twice",
            files.len()
        );
    });
}

#[test]
fn parser_is_deterministic_0() {
    determinism_part(0);
}

#[test]
fn parser_is_deterministic_1() {
    determinism_part(1);
}

#[test]
fn parser_is_deterministic_2() {
    determinism_part(2);
}

#[test]
fn parser_is_deterministic_3() {
    determinism_part(3);
}
