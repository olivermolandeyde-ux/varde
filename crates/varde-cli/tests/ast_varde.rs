// SPDX-License-Identifier: Apache-2.0
//! V10.3.1: the Varde AST dumper and invariant checker, proven before the
//! parser exists (plan v10.3 §8.2 and §12).
//!
//! For every source in the corpus, Rust parses it with `varde_syntax` and
//! `support/ast_build.rs` turns the tree into Varde code that builds the
//! same arena. Stage0 compiles that code together with `compiler/*.varde`,
//! and the program runs on `varde-wasm`: it checks the invariants with
//! `check_ast` and prints `dump_ast`. The output must equal the Rust dump
//! (`support/ast_dump.rs`) exactly. Because the Rust dumper writes every
//! field, the generator and the Varde dumper must both get every field right.
//!
//! The Varde side gets only the generated construction code, the source
//! length and the spans of the error tokens; it never sees the Rust dump.

#[allow(dead_code)] // the tests use a subset of the generator.
#[path = "support/ast_build.rs"]
mod ast_build;
#[allow(dead_code)] // the tests use a subset of the dumper.
#[path = "support/ast_dump.rs"]
mod ast_dump;
#[allow(dead_code)] // the tests use a subset of the corpus helpers.
#[path = "support/corpus.rs"]
mod corpus;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use varde_syntax::TokenKind;

static NEXT: AtomicU32 = AtomicU32::new(0);

/// Fuel for one driver run: a test-driver budget, not a dumper limit.
const FUEL: u64 = 50_000_000_000;

/// Number of parallel parts the corpus is split into.
const PARTS: usize = 8;

/// Nodes per generated helper function.
const CHUNK: usize = 200;

fn temp_package(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "varde-ast-{tag}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).expect("temp package");
    dir
}

fn copy_compiler(package: &Path) {
    for entry in std::fs::read_dir(corpus::root().join("compiler")).expect("compiler/") {
        let path = entry.expect("entry").path();
        if path.extension().is_some_and(|e| e == "varde") {
            std::fs::copy(&path, package.join(path.file_name().unwrap()))
                .expect("copy compiler file");
        }
    }
}

/// Compiles `main` with the compiler package and returns the program's log.
fn run_driver(tag: &str, main: &str) -> String {
    let package = temp_package(tag);
    copy_compiler(&package);
    std::fs::write(package.join("main.varde"), main).expect("write driver");
    let started = std::time::Instant::now();
    let wasm = varde_cli::package::compile(&package, None).unwrap_or_else(|errors| {
        let shown: Vec<&String> = errors.iter().take(20).collect();
        panic!(
            "the AST test driver does not compile ({} errors; package kept at {}):\n{}",
            errors.len(),
            package.display(),
            shown
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        )
    });
    let compiled = started.elapsed();
    let output = varde_host_mock::run_with_fuel(&wasm, FUEL).expect("the driver runs");
    println!(
        "{tag}: {} lines of Varde, compiled in {:.2} s, ran in {:.2} s",
        main.lines().count(),
        compiled.as_secs_f64(),
        (started.elapsed() - compiled).as_secs_f64()
    );
    assert_eq!(output.live, Some(0), "the driver leaks memory");
    std::fs::remove_dir_all(package).ok();
    output.log
}

/// The spans of the error tokens of `src`, as Varde `Span` literals.
fn error_spans(src: &str) -> String {
    let (lexed, _) = varde_syntax::lex_all(src);
    let spans: Vec<String> = lexed
        .tokens
        .iter()
        .filter(|t| matches!(t.kind, TokenKind::Error))
        .map(|t| format!("xs({}, {})", t.span.start, t.span.end))
        .collect();
    format!("[{}]", spans.join(", "))
}

/// The driver and the expected output for `sources`.
fn driver(sources: &[corpus::Source]) -> (String, String) {
    corpus::big_stack({
        let sources = sources.to_vec();
        move || {
            let mut main = String::from("// SPDX-License-Identifier: Apache-2.0\n");
            main.push_str(ast_build::PRELUDE);
            main.push_str(
                "
fn kjør(navn: String, ast: Ast, lengde: Int, feil: [Span]) {
    print(\"--- \" + navn)
    for p in check_ast(ast, lengde, feil) {
        print(\"CHECK \" + p)
    }
    for linje in dump_ast(ast) {
        print(linje)
    }
}

",
            );
            let mut calls = String::new();
            let mut expected = String::new();
            for (i, source) in sources.iter().enumerate() {
                let (file, _) = varde_syntax::parse_all(&source.text);
                main.push_str(&ast_build::build_function(
                    &format!("bygg{i}"),
                    &file,
                    CHUNK,
                ));
                calls.push_str(&format!(
                    "    kjør({}, bygg{i}(), {}, {})\n",
                    ast_build::varde_string(&source.name),
                    source.text.len(),
                    error_spans(&source.text)
                ));
                expected.push_str(&format!("--- {}\n", source.name));
                expected.push_str(&ast_dump::dump_file(&file));
            }
            main.push_str("fn main() {\n");
            main.push_str(&calls);
            main.push_str("}\n");
            (main, expected)
        }
    })
}

/// First differing line per case, for the failure message.
fn differences(actual: &str, expected: &str) -> Vec<String> {
    let split = |text: &str| {
        let mut out: Vec<(String, Vec<String>)> = Vec::new();
        for line in text.lines() {
            if let Some(name) = line.strip_prefix("--- ") {
                out.push((name.to_string(), Vec::new()));
            } else if let Some(last) = out.last_mut() {
                last.1.push(line.to_string());
            }
        }
        out
    };
    let (a, e) = (split(actual), split(expected));
    let mut found = Vec::new();
    for (name, lines) in &e {
        let Some((_, got)) = a.iter().find(|(n, _)| n == name) else {
            found.push(format!("{name}: missing from the Varde output"));
            continue;
        };
        for i in 0..lines.len().max(got.len()) {
            let want = lines.get(i).map_or("<missing>", String::as_str);
            let have = got.get(i).map_or("<missing>", String::as_str);
            if want != have {
                found.push(format!(
                    "{name}:{}\n  Varde: {have}\n  Rust:  {want}",
                    i + 1
                ));
                break;
            }
        }
    }
    found
}

fn part(k: usize) -> Vec<corpus::Source> {
    let mut sources = corpus::full();
    if let Ok(filter) = std::env::var("VARDE_AST_CASE") {
        sources.retain(|s| s.name.contains(&filter));
    }
    sources
        .into_iter()
        .enumerate()
        .filter(|(i, _)| i % PARTS == k)
        .map(|(_, s)| s)
        .collect()
}

fn check_part(k: usize) {
    let sources = part(k);
    if sources.is_empty() {
        return;
    }
    let (main, expected) = driver(&sources);
    let actual = run_driver(&format!("dump{k}"), &main);
    if actual != expected {
        let diffs = differences(&actual, &expected);
        panic!(
            "part {k}: the Varde dump differs from Rust in {} of {} trees:\n{}",
            diffs.len(),
            sources.len(),
            diffs.into_iter().take(20).collect::<Vec<_>>().join("\n")
        );
    }
    println!("part {k}: {} trees equal", sources.len());
}

/// The corpus is split into `PARTS` parts that cargo runs in parallel; every
/// source is in exactly one part.
#[test]
fn ast_dump_parts_cover_the_corpus() {
    let all = corpus::full();
    let counts = corpus::check_minimum(&all);
    let total: usize = (0..PARTS)
        .map(|k| {
            all.iter()
                .enumerate()
                .filter(|(i, _)| i % PARTS == k)
                .count()
        })
        .sum();
    assert_eq!(total, all.len());
    println!("corpus: {} sources {counts:?}", all.len());
}

macro_rules! parts {
    ($($name:ident = $k:expr;)*) => {
        $(
            /// `ast_dump_matches_rust_on_generated_trees`, one part of the corpus.
            #[test]
            fn $name() {
                check_part($k);
            }
        )*
    };
}

parts! {
    ast_dump_matches_rust_on_generated_trees_0 = 0;
    ast_dump_matches_rust_on_generated_trees_1 = 1;
    ast_dump_matches_rust_on_generated_trees_2 = 2;
    ast_dump_matches_rust_on_generated_trees_3 = 3;
    ast_dump_matches_rust_on_generated_trees_4 = 4;
    ast_dump_matches_rust_on_generated_trees_5 = 5;
    ast_dump_matches_rust_on_generated_trees_6 = 6;
    ast_dump_matches_rust_on_generated_trees_7 = 7;
}

/// Plan §12 (V10.3.1): the Varde dumper writes every feature of the schema.
/// A greedy cover picks corpus sources until the features they exercise are
/// the whole universe read from `ast.rs` (every enum variant, both states of
/// every optional and boolean field); the Varde dump of exactly those trees
/// must equal the Rust dump, with no invariant problem. A feature missing
/// from the corpus fails here too, not only in `ast_variants_covered_by_corpus`.
#[test]
fn ast_every_variant_is_dumped() {
    let (chosen, covered, total) = corpus::big_stack(|| {
        let ast_rs = std::fs::read_to_string(corpus::root().join("crates/varde-syntax/src/ast.rs"))
            .expect("ast.rs");
        let universe = ast_dump::ast_universe(&ast_rs);
        let mut candidates: Vec<(corpus::Source, BTreeSet<String>)> = corpus::full()
            .into_iter()
            .map(|s| {
                let (file, _) = varde_syntax::parse_all(&s.text);
                let features = ast_dump::features(&file);
                (s, features)
            })
            .collect();
        let mut covered: BTreeSet<String> = BTreeSet::new();
        let mut chosen = Vec::new();
        loop {
            // The first source (corpus order) that adds the most new features.
            let best = candidates
                .iter()
                .enumerate()
                .map(|(i, (_, f))| (f.difference(&covered).count(), i))
                .max_by_key(|&(gain, i)| (gain, std::cmp::Reverse(i)));
            let Some((gain, i)) = best else { break };
            if gain == 0 {
                break;
            }
            let (source, features) = candidates.remove(i);
            covered.extend(features);
            chosen.push(source);
        }
        let missing: Vec<&String> = universe.difference(&covered).collect();
        assert!(
            missing.is_empty(),
            "features no corpus source exercises: {missing:?}"
        );
        let unknown: Vec<&String> = covered.difference(&universe).collect();
        assert!(
            unknown.is_empty(),
            "features outside the universe: {unknown:?}"
        );
        (chosen, covered.len(), universe.len())
    });
    let (main, expected) = driver(&chosen);
    let actual = run_driver("every-variant", &main);
    assert!(
        !actual.contains("\nCHECK "),
        "invariant problems on the covering trees"
    );
    if actual != expected {
        let diffs = differences(&actual, &expected);
        panic!(
            "the Varde dump differs from Rust in {} of {} covering trees:\n{}",
            diffs.len(),
            chosen.len(),
            diffs.into_iter().take(20).collect::<Vec<_>>().join("\n")
        );
    }
    println!(
        "{covered} of {total} features dumped equal by Varde from {} covering sources: {}",
        chosen.len(),
        chosen
            .iter()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    );
}

/// A small valid tree with an error expression, a float, a typed constant
/// and a function, used as the base of the corruption tests.
const CORRUPTION_BASE: &str = "const a: Int = (1 + 2)
const b = 2.5
const c = §
fn f(x: Int) -> Int {
    return x
}
";

/// Plan §12 (V10.3.1): `check_ast` accepts the valid base and rejects each
/// corruption with the right invariant. The corruptions are made in Varde
/// on the arena the generator built.
#[test]
fn ast_check_rejects_corrupted_arenas() {
    let src = CORRUPTION_BASE;
    let (file, errors) = varde_syntax::parse_all(src);
    assert!(!errors.is_empty(), "the base has a lexer error token");
    assert!(
        ast_dump::dump_file(&file).contains("Expr.Error"),
        "the base has an error expression"
    );
    let len = src.len();
    let mut main = String::from("// SPDX-License-Identifier: Apache-2.0\n");
    main.push_str(ast_build::PRELUDE);
    main.push_str(&corpus::big_stack(move || {
        let (file, _) = varde_syntax::parse_all(CORRUPTION_BASE);
        ast_build::build_function("grunn", &file, CHUNK)
    }));
    main.push_str(&format!(
        "
fn rapport(navn: String, ast: Ast, feil: [Span]) {{
    let problemer = check_ast(ast, {len}, feil)
    print(\"--- \" + navn)
    for p in problemer {{
        print(p)
    }}
}}

fn med_node(ast: Ast, s: Int, e: Int, kind: NodeKind) -> Ast {{
    var a = ast
    a.nodes.leggTil(Node(span: xs(s, e), kind: kind))
    a
}}

// Appends `const z = <value>` as a new item with span s..e.
fn med_konstant(ast: Ast, verdi: Int, s: Int, e: Int) -> Ast {{
    var a = ast
    let id = a.nodes.antall
    a.nodes.leggTil(Node(span: xs(s, e), kind: NodeKind.itemNode(Item(attrs: [], public: false, kind: ItemKind.constItem(ConstDecl(name: xn(\"z\", s, s), ty: nil, value: xe(verdi)))))))
    a.items.leggTil(xi(id))
    a
}}

// The value of the first constant.
fn første_verdi(ast: Ast) -> Int {{
    match ast.nodes[ast.items[0].node].kind {{
        .itemNode(item) => verdi_av(item.kind)
        _ => -1
    }}
}}

fn verdi_av(kind: ItemKind) -> Int {{
    match kind {{
        .constItem(c) => c.value.node
        _ => -1
    }}
}}

fn main() {{
    let feil = {errors}
    let grunn = grunn()
    let n = grunn.nodes.antall
    rapport(\"valid\", grunn, feil)

    var i1 = grunn
    i1.items.leggTil(xi(n + 5))
    rapport(\"I1\", i1, feil)

    let i2 = med_konstant(med_node(med_node(grunn, 0, 2, NodeKind.exprNode(ExprKind.paren(inner: xe(n + 1)))), 0, 1, NodeKind.exprNode(ExprKind.intLit(value: 1))), n, 0, 2)
    rapport(\"I2\", i2, feil)

    rapport(\"I3-shared\", med_konstant(grunn, første_verdi(ast: grunn), 0, {len}), feil)

    rapport(\"I3-orphan\", med_node(grunn, 0, 1, NodeKind.exprNode(ExprKind.nilLit)), feil)

    let i4 = med_konstant(med_node(grunn, 0, 3, NodeKind.typeNode(TypeExpr.namedType(path: [xn(\"Int\", 0, 3)], args: []))), n, 0, 3)
    rapport(\"I4\", i4, feil)

    rapport(\"I5\", grunn, [])

    let i6 = med_konstant(med_node(grunn, 0, {len} + 1, NodeKind.exprNode(ExprKind.intLit(value: 7))), n, 0, {len} + 1)
    rapport(\"I6\", i6, feil)

    let i7 = med_konstant(med_node(grunn, 0, 3, NodeKind.exprNode(ExprKind.floatLit(bits: 9223372036854775808))), n, 0, 3)
    rapport(\"I7\", i7, feil)

    let i8 = med_konstant(med_node(grunn, 5, 6, NodeKind.exprNode(ExprKind.intLit(value: 8))), n, 0, 2)
    rapport(\"I8\", i8, feil)
}}
",
        errors = error_spans(src)
    ));
    let log = run_driver("corrupt", &main);
    let mut sections: Vec<(String, Vec<String>)> = Vec::new();
    for line in log.lines() {
        if let Some(name) = line.strip_prefix("--- ") {
            sections.push((name.to_string(), Vec::new()));
        } else if let Some(last) = sections.last_mut() {
            last.1.push(line.to_string());
        }
    }
    print!("{log}");
    let names: Vec<&str> = sections.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        [
            "valid",
            "I1",
            "I2",
            "I3-shared",
            "I3-orphan",
            "I4",
            "I5",
            "I6",
            "I7",
            "I8"
        ]
    );
    for (name, problems) in &sections {
        if name == "valid" {
            assert!(
                problems.is_empty(),
                "the valid base is rejected: {problems:?}"
            );
            continue;
        }
        let code = name.split('-').next().unwrap();
        assert!(
            problems.iter().any(|p| p.starts_with(&format!("{code} "))),
            "{name}: no {code} violation in {problems:?}"
        );
    }
}
