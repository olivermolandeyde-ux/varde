// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V10.3.1: Rust-side checks of the AST schema, the canonical dump and the
//! corpus (plan v10.3 §5.2, §5.9 and §12). The Varde-side proofs are in
//! `ast_varde.rs`.

#[allow(dead_code)] // each test binary uses a subset of the dumper.
#[path = "support/ast_dump.rs"]
mod ast_dump;
#[allow(dead_code)] // each test binary uses a subset of the corpus helpers.
#[path = "support/corpus.rs"]
mod corpus;

use std::collections::BTreeSet;

fn universe() -> BTreeSet<String> {
    let ast_rs = std::fs::read_to_string(corpus::root().join("crates/varde-syntax/src/ast.rs"))
        .expect("ast.rs");
    ast_dump::ast_universe(&ast_rs)
}

fn corpus_features() -> BTreeSet<String> {
    corpus::big_stack(|| {
        let mut seen = BTreeSet::new();
        for source in corpus::full() {
            let (file, _) = varde_syntax::parse_all(&source.text);
            seen.extend(ast_dump::features(&file));
        }
        seen
    })
}

/// The universe read from `ast.rs` has every enum variant the dumper knows
/// (109 in V10.3.1) and the optional and boolean fields of the schema.
#[test]
fn ast_universe_is_read_from_the_rust_source() {
    let all = universe();
    let variants: Vec<&String> = all
        .iter()
        .filter(|f| f.contains("::") && !f.contains('.'))
        .collect();
    let per_enum = |name: &str| {
        variants
            .iter()
            .filter(|v| v.starts_with(&format!("{name}::")))
            .count()
    };
    let expected = [
        ("ItemKind", 9),
        ("MemberKind", 7),
        ("TypeKind", 3),
        ("TypeExpr", 6),
        ("Stmt", 11),
        ("AssignOp", 6),
        ("Cond", 2),
        ("ExprKind", 27),
        ("StrPart", 2),
        ("UnOp", 8),
        ("BinOp", 21),
        ("PatternKind", 7),
    ];
    for (name, count) in expected {
        assert_eq!(per_enum(name), count, "variants of {name}");
    }
    assert_eq!(variants.len(), 109, "enum variants in ast.rs");
    for f in [
        "File.norwegian=true",
        "FnMods.comptime=false",
        "FnDecl.ret=None",
        "FnDecl.body=Some",
        "Stmt::Return.0=None",
        "ExprKind::Bool.0=true",
        "ExprKind::Do.catches=None",
        "ExprKind::Call.trailing=Some",
        "TypeExpr::Fn.throws=true",
        "PatternKind::Range.inclusive=false",
        "Import.alias=Some",
    ] {
        assert!(all.contains(f), "universe lacks {f}");
    }
    println!(
        "universe: {} features, {} variants",
        all.len(),
        variants.len()
    );
}

/// The dumper records no feature the schema does not have: a typo in a
/// feature name, or a field the universe reader missed, fails here.
#[test]
fn ast_dump_features_are_in_the_universe() {
    let all = universe();
    let seen = corpus_features();
    let unknown: Vec<&String> = seen.difference(&all).collect();
    assert!(
        unknown.is_empty(),
        "features outside the universe: {unknown:?}"
    );
}

/// Plan §5.9.3: every variant, every `Some`/`None` and every boolean value
/// occurs in the Rust ASTs of the corpus.
#[test]
fn ast_variants_covered_by_corpus() {
    let all = universe();
    let seen = corpus_features();
    let missing: Vec<&String> = all.difference(&seen).collect();
    println!(
        "corpus covers {} of {} features",
        all.len() - missing.len(),
        all.len()
    );
    assert!(
        missing.is_empty(),
        "features without a corpus file: {missing:?}"
    );
}

/// `(depth, node span, text)` of one dump line.
type DumpLine = (usize, Option<(usize, usize)>, String);

/// Every line of a dump as `(depth, node span, text)`. Node lines are the
/// ones whose text starts with `Item @`, `Block @`, `Expr.`, `Pat.` or
/// `Type.`; other lines (records, `FILE`, `ERR`) have no node span.
fn dump_lines(dump: &str) -> Vec<DumpLine> {
    let mut out = Vec::new();
    for line in dump.lines() {
        let depth = (line.len() - line.trim_start().len()) / 2;
        let Some((_, text)) = line.trim_start().split_once(": ") else {
            out.push((depth, None, line.to_string()));
            continue;
        };
        let is_node = text.starts_with("Item @")
            || text.starts_with("Block @")
            || text.starts_with("Expr.")
            || text.starts_with("Pat.")
            || text.starts_with("Type.");
        let span = is_node.then(|| {
            let at = text.find(" @").expect("node span");
            let span = text[at + 2..].split(' ').next().unwrap();
            let (s, e) = span.split_once("..").unwrap();
            (s.parse().unwrap(), e.parse().unwrap())
        });
        out.push((depth, span, text.to_string()));
    }
    out
}

/// Number of node lines in a dump.
fn node_count(dump: &str) -> usize {
    dump_lines(dump).iter().filter(|l| l.1.is_some()).count()
}

/// Child nodes whose span is not inside the span of the nearest enclosing
/// node (records between them, such as `Arg` or `Param`, are skipped).
fn containment_violations(dump: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut stack: Vec<DumpLine> = Vec::new();
    for line in dump_lines(dump) {
        while stack.last().is_some_and(|p| p.0 >= line.0) {
            stack.pop();
        }
        if let Some((s, e)) = line.1
            && let Some((_, Some((ps, pe)), parent)) = stack.iter().rev().find(|p| p.1.is_some())
            && (s < *ps || e > *pe)
        {
            found.push(format!("{} in {parent}", line.2));
        }
        stack.push(line);
    }
    found
}

/// Plan §5.2 / S7: every child node's span lies inside the span of the
/// node that contains it, in the Rust AST of the whole corpus and of
/// mutants (each file cut and with one token deleted at up to 50 token
/// boundaries). Measured in V10.3.1 with 0 exceptions, so it is invariant 8
/// of `ast_check.varde`; this test keeps it true for the Rust oracle.
#[test]
fn ast_child_spans_are_inside_parent_spans() {
    let (nodes, trees, violations) = corpus::big_stack(|| {
        let mut nodes = 0usize;
        let mut trees = 0usize;
        let mut violations: Vec<String> = Vec::new();
        let mut check = |name: &str, text: &str| {
            let (file, _) = varde_syntax::parse_all(text);
            let dump = ast_dump::dump_file(&file);
            nodes += node_count(&dump);
            trees += 1;
            for v in containment_violations(&dump).into_iter().take(3) {
                violations.push(format!("{name}: {v}"));
            }
        };
        for source in corpus::full() {
            check(&source.name, &source.text);
            let (lexed, _) = varde_syntax::lex_all(&source.text);
            let count = lexed.tokens.len();
            let step = count.div_ceil(50).max(1);
            for i in (0..count).step_by(step) {
                let span = lexed.tokens[i].span;
                check(
                    &format!("{} cut at {}", source.name, span.start),
                    &source.text[..span.start],
                );
                let deleted = format!("{}{}", &source.text[..span.start], &source.text[span.end..]);
                check(
                    &format!("{} without token at {}", source.name, span.start),
                    &deleted,
                );
            }
        }
        (nodes, trees, violations)
    });
    println!(
        "{trees} trees, {nodes} nodes, {} containment violations",
        violations.len()
    );
    assert!(trees >= 15_000, "too few trees: {trees}");
    assert!(
        violations.is_empty(),
        "child spans outside their parent:\n{}",
        violations
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// The Varde files of the AST, parsed by the Rust parser as a test tool.
const AST_FILES: [&str; 3] = [
    "compiler/ast.varde",
    "compiler/ast_dump.varde",
    "compiler/ast_check.varde",
];

fn parse_compiler_file(path: &str) -> varde_syntax::File {
    let src = std::fs::read_to_string(corpus::root().join(path)).expect("compiler file");
    let (file, errors) = varde_syntax::parse_all(&src);
    assert!(errors.is_empty(), "{path} does not parse: {errors:?}");
    file
}

/// Declared names in a dump: types, cases, case labels, fields, functions,
/// parameters, generics, constants, closure parameters and local bindings.
fn declared_names(dump: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for line in dump.lines() {
        let Some((_, text)) = line.trim_start().split_once(": ") else {
            continue;
        };
        let declares = [
            "Type ",
            "Case ",
            "CaseField ",
            "Field ",
            "Fn ",
            "Param ",
            "GenericParam ",
            "Const ",
            "Protocol ",
            "ClosureParam ",
            "Pat.Bind ",
        ]
        .iter()
        .any(|tag| text.starts_with(tag));
        if !declares {
            continue;
        }
        if let Some(at) = text.find("name=\"") {
            let rest = &text[at + 6..];
            let end = rest.find('"').expect("closing quote");
            names.insert(rest[..end].to_string());
        }
    }
    names
}

/// Plan §5.3: no name declared in the AST files is a keyword, in English or
/// in Norwegian mode. Checked with the Rust lexer: each name must lex as a
/// single identifier in both modes.
#[test]
fn ast_names_are_not_keywords() {
    let mut names = BTreeSet::new();
    for path in AST_FILES {
        let file = parse_compiler_file(path);
        names.extend(declared_names(&ast_dump::dump_file(&file)));
    }
    assert!(names.len() > 150, "too few names: {}", names.len());
    let is_name = |name: &str, prefix: &str| {
        let (lexed, errors) = varde_syntax::lex_all(&format!("{prefix}{name}"));
        errors.is_empty()
            && lexed.tokens.len() == 2
            && matches!(&lexed.tokens[0].kind, varde_syntax::TokenKind::Ident(n) if n == name)
    };
    let modes = [("English", ""), ("Norwegian", "#språk norsk\n")];
    // The check itself must reject keywords of each mode.
    for (word, mode) in [("let", 0), ("guard", 0), ("la", 1), ("vokt", 1), ("let", 1)] {
        assert!(
            !is_name(word, modes[mode].1),
            "{word} passes in {} mode",
            modes[mode].0
        );
    }
    let mut bad = Vec::new();
    for name in &names {
        for (mode, prefix) in modes {
            if !is_name(name, prefix) {
                bad.push(format!("{name} ({mode})"));
            }
        }
    }
    println!("{} names checked in both modes", names.len());
    assert!(bad.is_empty(), "names that are keywords: {bad:?}");
}

/// Names of the user types a type expression mentions (built-in types are
/// left out by the caller).
fn mentioned(ty: &varde_syntax::Type, out: &mut Vec<String>) {
    use varde_syntax::TypeExpr;
    match &ty.kind {
        TypeExpr::Named { path, args } => {
            out.push(path.last().expect("path").name.clone());
            for a in args {
                mentioned(a, out);
            }
        }
        TypeExpr::Array(e) | TypeExpr::Optional(e) => mentioned(e, out),
        TypeExpr::Dict(k, v) => {
            mentioned(k, out);
            mentioned(v, out);
        }
        TypeExpr::Tuple(items) => items.iter().for_each(|t| mentioned(t, out)),
        TypeExpr::Fn { params, ret, .. } => {
            params.iter().for_each(|t| mentioned(t, out));
            mentioned(ret, out);
        }
    }
}

/// Plan §5.7: the value types of the AST form an acyclic graph (field by
/// field; a typed id is a struct with one `Int`, so it is a leaf), and the
/// longest chain of nested value types from `Ast` is bounded. Dropping a
/// node then takes a fixed number of frames, whatever the tree's height.
#[test]
fn ast_value_types_are_acyclic() {
    use std::collections::BTreeMap;
    use varde_syntax::{ItemKind, MemberKind};
    // Type name -> types its fields or case payloads contain.
    let mut graph: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for path in ["compiler/lexer.varde", "compiler/ast.varde"] {
        for item in parse_compiler_file(path).items {
            if let ItemKind::Type(t) = &item.kind {
                let mut out = Vec::new();
                for c in &t.cases {
                    for f in &c.fields {
                        mentioned(&f.ty, &mut out);
                    }
                }
                for m in &t.members {
                    if let MemberKind::Field(f) = &m.kind {
                        mentioned(f.ty.as_ref().expect("field type"), &mut out);
                    }
                }
                graph.insert(t.name.name.clone(), out);
            }
        }
    }
    // Longest chain from `name`, counting `name`; built-in types end it.
    fn depth(
        name: &str,
        graph: &BTreeMap<String, Vec<String>>,
        visiting: &mut Vec<String>,
        chain: &mut Vec<String>,
    ) -> usize {
        let Some(children) = graph.get(name) else {
            return 0;
        };
        assert!(
            !visiting.iter().any(|v| v == name),
            "value types form a cycle: {} -> {name}",
            visiting.join(" -> ")
        );
        visiting.push(name.to_string());
        let mut best = Vec::new();
        for c in children {
            let mut sub = Vec::new();
            depth(c, graph, visiting, &mut sub);
            if sub.len() > best.len() {
                best = sub;
            }
        }
        visiting.pop();
        chain.push(name.to_string());
        chain.extend(best);
        chain.len()
    }
    let mut chain = Vec::new();
    let d = depth("Ast", &graph, &mut Vec::new(), &mut chain);
    // Every schema type is reachable from `Ast`, so the walk above saw all
    // of them; check the rest too, in case one is not.
    for name in graph.keys() {
        depth(name, &graph, &mut Vec::new(), &mut Vec::new());
    }
    println!("deepest value nesting ({d}): {}", chain.join(" -> "));
    // Measured in V10.3.1: 12, the schema mirrors Rust's one to one. Each
    // level costs about two interpreter frames when a node is dropped (B6),
    // far below the 9 998 available (B5).
    assert!(d <= 12, "value types nest {d} deep: {}", chain.join(" -> "));
}

#[allow(dead_code)] // later steps use the rest of the comparator.
#[path = "support/compare.rs"]
mod compare;

use compare::Class;

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// The end (exclusive) of the subtree that starts at `lines[i]`.
fn subtree_end(lines: &[String], i: usize) -> usize {
    let d = indent(&lines[i]);
    let mut j = i + 1;
    while j < lines.len() && indent(&lines[j]) > d && !lines[j].starts_with("ERR") {
        j += 1;
    }
    j
}

fn relabel(line: &str, label: &str) -> String {
    let d = indent(line);
    let (_, text) = line.trim_start().split_once(": ").expect("labelled line");
    format!("{}{label}: {text}", " ".repeat(d))
}

fn label(line: &str) -> &str {
    line.trim_start().split_once(": ").map_or("", |(l, _)| l)
}

/// Replaces the first `@s..e` after byte `from` with `@s+1..e`.
fn shift_span(line: &str, from: usize) -> Option<String> {
    let at = from + line[from..].find('@')?;
    let digits: String = line[at + 1..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    let s: usize = digits.parse().ok()?;
    Some(format!(
        "{}@{}{}",
        &line[..at],
        s + 1,
        &line[at + 1 + digits.len()..]
    ))
}

/// Appends `x` to the quoted value after `key` (`key="…"` or `key=["…"`).
fn change_quoted(line: &str, key: &str) -> Option<String> {
    let at = line.find(key)? + key.len();
    let open = at + line[at..].find('"')?;
    let mut i = open + 1;
    let bytes = line.as_bytes();
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'"' => break,
            _ => i += 1,
        }
    }
    Some(format!("{}x{}", &line[..i], &line[i..]))
}

fn with_header(lines: &[String]) -> String {
    let errors = lines.iter().filter(|l| l.starts_with("ERR ")).count();
    let mut out = String::new();
    for l in lines {
        if l.starts_with("ERRORS ") {
            out.push_str(&format!("ERRORS {errors}\n"));
        } else {
            out.push_str(l);
            out.push('\n');
        }
    }
    out
}

/// Every mutant `(class, text)` of one dump that the plan lists (§8.4).
fn mutants(dump: &str) -> Vec<(Class, String)> {
    let lines: Vec<String> = dump.lines().map(str::to_string).collect();
    let errs: Vec<usize> = (0..lines.len())
        .filter(|&i| lines[i].starts_with("ERR "))
        .collect();
    let mut out = Vec::new();
    let mut edit = |class: Class, f: &dyn Fn(&mut Vec<String>) -> bool| {
        let mut m = lines.clone();
        if f(&mut m) {
            out.push((class, with_header(&m)));
        }
    };
    // Errors.
    edit(Class::MissingError, &|m| {
        errs.first().map(|&i| m.remove(i)).is_some()
    });
    edit(Class::ExtraError, &|m| match errs.first() {
        Some(&i) => {
            let l = m[i].clone();
            m.insert(i + 1, l);
            true
        }
        None => {
            m.insert(
                1,
                "ERR E0108 1:1 @0..0 args=[] sugg=- en=\"expected an expression\" no=\"forventet et uttrykk\"".into(),
            );
            true
        }
    });
    // Every pair of different errors swapped.
    for a in 0..errs.len() {
        for b in a + 1..errs.len() {
            edit(Class::WrongOrder, &|m| {
                if m[errs[a]] == m[errs[b]] {
                    return false;
                }
                m.swap(errs[a], errs[b]);
                true
            });
        }
    }
    edit(Class::WrongSpan, &|m| match errs.first() {
        Some(&i) => match shift_span(&m[i], 0) {
            Some(l) => {
                m[i] = l;
                true
            }
            None => false,
        },
        None => false,
    });
    edit(Class::WrongCode, &|m| match errs.first() {
        Some(&i) => {
            m[i] = m[i].replacen("ERR E", "ERR E9", 1);
            true
        }
        None => false,
    });
    edit(
        Class::WrongArgument,
        &|m| match errs.iter().find(|&&i| m[i].contains("args=[\"")) {
            Some(&i) => {
                m[i] = change_quoted(&m[i], "args=[").expect("argument");
                true
            }
            None => false,
        },
    );
    edit(Class::WrongSuggestion, &|m| match errs.first() {
        Some(&i) if m[i].contains(" sugg=- ") => {
            m[i] = m[i].replacen(" sugg=- ", " sugg=@0..0\"x\" ", 1);
            true
        }
        Some(&i) => {
            m[i] = change_quoted(&m[i], " sugg=").expect("suggestion");
            true
        }
        None => false,
    });
    edit(Class::WrongText, &|m| match errs.first() {
        Some(&i) => {
            m[i] = change_quoted(&m[i], " no=").expect("Norwegian text");
            true
        }
        None => false,
    });
    // Tree.
    let tree_start = lines
        .iter()
        .position(|l| l.starts_with("FILE "))
        .expect("FILE");
    let node = |l: &str| {
        let t = l.trim_start();
        indent(l) > 0
            && t.split_once(": ").is_some_and(|(_, x)| {
                x.starts_with("Expr.")
                    || x.starts_with("Pat.")
                    || x.starts_with("Type.")
                    || x.starts_with("Block @")
            })
    };
    edit(
        Class::TreeStructure,
        &|m| match (tree_start..m.len()).find(|&i| node(&m[i])) {
            Some(i) => {
                let end = subtree_end(m, i);
                m.drain(i..end);
                true
            }
            None => false,
        },
    );
    edit(Class::TreeStructure, &|m| {
        // Two neighbouring siblings with different shapes swap places; the
        // labels stay in order.
        for i in tree_start + 1..m.len() {
            let j = subtree_end(m, i);
            if j >= m.len() || indent(&m[j]) != indent(&m[i]) || label(&m[i]).is_empty() {
                continue;
            }
            let k = subtree_end(m, j);
            let a: Vec<String> = m[i..j].to_vec();
            let b: Vec<String> = m[j..k].to_vec();
            if a.len() == b.len()
                && a.iter().zip(&b).all(|(x, y)| {
                    x.split(' ').count() == y.split(' ').count()
                        && x.trim_start().split(' ').nth(1) == y.trim_start().split(' ').nth(1)
                })
            {
                continue;
            }
            let (la, lb) = (label(&a[0]).to_string(), label(&b[0]).to_string());
            let mut swapped = vec![relabel(&b[0], &la)];
            swapped.extend(b[1..].iter().cloned());
            swapped.push(relabel(&a[0], &lb));
            swapped.extend(a[1..].iter().cloned());
            m.splice(i..k, swapped);
            return true;
        }
        false
    });
    edit(Class::TreeValue, &|m| match (tree_start..m.len())
        .find(|&i| m[i].contains("=true") || m[i].contains("=false"))
    {
        Some(i) => {
            m[i] = if m[i].contains("=true") {
                m[i].replacen("=true", "=false", 1)
            } else {
                m[i].replacen("=false", "=true", 1)
            };
            true
        }
        None => false,
    });
    edit(
        Class::TreeSpan,
        &|m| match (tree_start..m.len()).find(|&i| node(&m[i])) {
            Some(i) => {
                let from = m[i].find(" @").expect("node span");
                m[i] = shift_span(&m[i], from).expect("span");
                true
            }
            None => false,
        },
    );
    out
}

/// Plan §8.4: real Rust dumps of the corpus, mutated in every listed way,
/// are reported as different with the right class; an unchanged dump is
/// equal. The argument column is checked against the catalogue: the first
/// template a message fits has the message's code.
#[test]
fn differential_comparator_detects_every_error_class() {
    let report = corpus::big_stack(|| {
        let mut counts: std::collections::BTreeMap<Class, usize> = Default::default();
        let mut wrong = Vec::new();
        let mut errors_seen = 0usize;
        for source in corpus::full() {
            let (_, errors) = varde_syntax::parse_all(&source.text);
            for e in &errors {
                errors_seen += 1;
                let code = varde_syntax::messages::catalogue()
                    .find(|(_, en, _)| ast_dump::fit(en, &e.message).is_some())
                    .map(|(c, _, _)| c);
                assert_eq!(code, Some(e.code()), "{}: {}", source.name, e.message);
            }
            let dump = ast_dump::dump_parse(&source.text);
            assert_eq!(compare::compare(&dump, &dump), Ok(()));
            for (class, mutant) in mutants(&dump) {
                assert_ne!(
                    mutant, dump,
                    "{}: a {class:?} mutant is unchanged",
                    source.name
                );
                match compare::compare(&mutant, &dump) {
                    Ok(()) => {
                        wrong.push(format!("{}: {class:?} mutant compares equal", source.name))
                    }
                    Err(m) if m.class != class => {
                        wrong.push(format!("{}: {class:?} mutant reported as {m}", source.name))
                    }
                    Err(_) => *counts.entry(class).or_default() += 1,
                }
            }
        }
        (counts, wrong, errors_seen)
    });
    let (counts, wrong, errors_seen) = report;
    println!("{errors_seen} errors fit their catalogue entry; mutants per class: {counts:?}");
    assert!(
        wrong.is_empty(),
        "{} misclassified mutants:\n{}",
        wrong.len(),
        wrong
            .iter()
            .take(20)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
    let all = [
        Class::MissingError,
        Class::ExtraError,
        Class::WrongOrder,
        Class::WrongSpan,
        Class::WrongCode,
        Class::WrongArgument,
        Class::WrongSuggestion,
        Class::WrongText,
        Class::TreeStructure,
        Class::TreeValue,
        Class::TreeSpan,
    ];
    for class in all {
        let n = counts.get(&class).copied().unwrap_or(0);
        assert!(n >= 10, "only {n} mutants of class {class:?}");
    }
}
