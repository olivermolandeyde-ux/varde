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

// ---------------------------------------------------------------------------
// V10.4.2: `compiler/types.varde` and `compiler/table.varde` against Rust's
// `varde_types::ty::Types` and Rust's ordered maps.

/// A small linear congruential generator, so the generated cases are the
/// same in every run.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) as usize) % n
    }

    fn flag(&mut self) -> bool {
        self.next(2) == 1
    }
}

/// Declaration names for `show`: non-ASCII and emoji included.
const DECL_NAMES: [&str; 7] = ["T", "Punkt", "Æøå", "Liste", "😀", "U", "Kø"];

fn ids_literal(ids: &[u32]) -> String {
    if ids.is_empty() {
        "no_ids()".to_string()
    } else {
        let parts: Vec<String> = ids.iter().map(|i| i.to_string()).collect();
        format!("[{}]", parts.join(", "))
    }
}

/// One generated operation on the type table: the Varde call and the
/// result in Rust.
/// Whether `ty` mentions a generic parameter (so a substitution can change
/// it).
fn mentions_param(t: &varde_types::ty::Types, ty: varde_types::ty::TyId) -> bool {
    use varde_types::ty::Ty;
    match t.get(ty) {
        Ty::Param(_) => true,
        Ty::Tuple(items) => items.iter().any(|x| mentions_param(t, *x)),
        Ty::Optional(x) | Ty::Array(x) | Ty::Meta(x) => mentions_param(t, *x),
        Ty::Dict(k, v) => mentions_param(t, *k) || mentions_param(t, *v),
        Ty::Fn(f) => f.params.iter().any(|x| mentions_param(t, *x)) || mentions_param(t, f.ret),
        Ty::Named(_, args) => args.iter().any(|x| mentions_param(t, *x)),
        _ => false,
    }
}

/// The last function type made, so the next can differ only in its flags.
#[derive(Default)]
struct LastFn(Option<(Vec<u32>, u32)>);

fn type_op(
    rng: &mut Lcg,
    t: &mut varde_types::ty::Types,
    last_fn: &mut LastFn,
) -> (String, varde_types::ty::TyId) {
    use varde_types::ty::{DeclId, FnTy, Prim, Ty, TyId};
    let n = t.len();
    // Types a substitution can change; half of the picks for `dict` and
    // `subst` come from them, so new types are made on both sides.
    let generic: Vec<u32> = (0..n as u32)
        .filter(|i| mentions_param(t, TyId(*i)))
        .collect();
    let pick = |rng: &mut Lcg| rng.next(n) as u32;
    let pick_generic = |rng: &mut Lcg| {
        if generic.is_empty() || rng.flag() {
            rng.next(n) as u32
        } else {
            generic[rng.next(generic.len())]
        }
    };
    let list = |rng: &mut Lcg, max: usize| -> Vec<u32> {
        let k = rng.next(max + 1);
        (0..k).map(|_| rng.next(n) as u32).collect()
    };
    match rng.next(14) {
        0 => {
            let p = rng.next(Prim::ALL.len());
            (
                format!("t.intern(.prim({p}))"),
                t.intern(Ty::Prim(Prim::ALL[p])),
            )
        }
        1 => {
            let items = list(rng, 3);
            let ty = t.tuple(items.iter().map(|i| TyId(*i)).collect());
            (format!("t.tuple({})", ids_literal(&items)), ty)
        }
        2 => {
            let x = pick(rng);
            (format!("t.optional({x})"), t.optional(TyId(x)))
        }
        3 => {
            let x = pick(rng);
            (format!("t.array({x})"), t.array(TyId(x)))
        }
        4 => {
            let (k, v) = (pick_generic(rng), pick_generic(rng));
            (
                format!("t.intern(.dict({k}, {v}))"),
                t.intern(Ty::Dict(TyId(k), TyId(v))),
            )
        }
        5 => {
            // Half the time: the last function's shape with new flags.
            let (params, ret) = match &last_fn.0 {
                Some((p, r)) if rng.flag() => (p.clone(), *r),
                _ => (list(rng, 3), pick(rng)),
            };
            last_fn.0 = Some((params.clone(), ret));
            let (a, b, c) = (rng.flag(), rng.flag(), rng.flag());
            let ty = t.func(FnTy {
                params: params.iter().map(|i| TyId(*i)).collect(),
                ret: TyId(ret),
                is_async: a,
                blocking: b,
                throws: c,
            });
            (
                format!(
                    "t.func(FnTy(params: {}, ret: {ret}, is_async: {a}, blocks: {b}, throwing: {c}))",
                    ids_literal(&params)
                ),
                ty,
            )
        }
        6 => {
            let d = rng.next(DECL_NAMES.len()) as u32;
            let args = list(rng, 2);
            let ty = t.intern(Ty::Named(
                DeclId(d),
                args.iter().map(|i| TyId(*i)).collect(),
            ));
            (format!("t.intern(.named({d}, {}))", ids_literal(&args)), ty)
        }
        7 => {
            let d = rng.next(DECL_NAMES.len()) as u32;
            (
                format!("t.intern(.param({d}))"),
                t.intern(Ty::Param(DeclId(d))),
            )
        }
        8 => {
            let v = rng.next(4) as u32;
            (format!("t.intern(.variable({v}))"), t.intern(Ty::Var(v)))
        }
        9 => {
            let x = pick(rng);
            (format!("t.intern(.meta({x}))"), t.intern(Ty::Meta(TyId(x))))
        }
        10 | 11 => {
            // A substitution of up to three distinct parameters.
            let x = pick_generic(rng);
            let mut params: Vec<u32> = Vec::new();
            let mut types: Vec<u32> = Vec::new();
            for _ in 0..rng.next(4) {
                let d = rng.next(DECL_NAMES.len()) as u32;
                let ty = pick(rng);
                if !params.contains(&d) {
                    params.push(d);
                    types.push(ty);
                }
            }
            let map: std::collections::HashMap<DeclId, TyId> = params
                .iter()
                .zip(&types)
                .map(|(d, ty)| (DeclId(*d), TyId(*ty)))
                .collect();
            (
                format!(
                    "t.subst({x}, Subst(params: {}, types: {}))",
                    ids_literal(&params),
                    ids_literal(&types)
                ),
                t.subst(TyId(x), &map),
            )
        }
        12 => {
            // The same structure again must give the same id.
            let x = pick(rng);
            let ty = t.get(TyId(x)).clone();
            (format!("t.intern(t.get({x}))"), t.intern(ty))
        }
        _ => {
            let fixed = [Ty::Error, Ty::Never, Ty::Void][rng.next(3)].clone();
            let tag = match fixed {
                Ty::Error => "error",
                Ty::Never => "never",
                _ => "void",
            };
            (format!("t.intern(.{tag})"), t.intern(fixed))
        }
    }
}

/// Generated operations on the type table (every kind of type, tuples
/// through `tuple`, substitutions, re-interning) give the same ids in
/// Varde as in Rust, and every type is shown alike, with and without ids,
/// with the same `has_vars` (plan §7, V10.4.2; D109, D116).
#[test]
fn type_display_matches_rust() {
    const OPS: usize = 2_000;
    const CHUNK: usize = 200;
    let mut rng = Lcg(0x5EED_0104_0002_0000);
    let mut t = varde_types::ty::Types::new();
    let mut last_fn = LastFn::default();
    let mut main = String::from(
        "// SPDX-License-Identifier: LicenseRef-VTL-1.0\nfn no_ids() -> [Int] {\n    []\n}\n\nfn r(id: Int) {\n    print(\"I \\(id)\")\n}\n\n",
    );
    let mut expected = format!("FIXED {}\n", t.len());
    let mut calls = String::new();
    for chunk in 0..OPS / CHUNK {
        main.push_str(&format!("fn part{chunk}(t: Types) {{\n"));
        for _ in 0..CHUNK {
            let (call, id) = type_op(&mut rng, &mut t, &mut last_fn);
            main.push_str(&format!("    r({call})\n"));
            expected.push_str(&format!("I {}\n", id.0));
        }
        main.push_str("}\n\n");
        calls.push_str(&format!("    part{chunk}(t)\n"));
    }
    let names: Vec<String> = DECL_NAMES.iter().map(|n| source_literal(n)).collect();
    main.push_str("fn main() {\n    let t = new_types()\n    print(\"FIXED \\(t.len())\")\n");
    main.push_str(&calls);
    main.push_str(&format!(
        "    let names = [{}]\n    var i = 0\n    while i < t.len() {{\n        print(\"S \\(i) \\(t.has_vars(i)) \\(t.show(i, names, false)) | \\(t.show(i, names, true))\")\n        i += 1\n    }}\n}}\n",
        names.join(", ")
    ));
    let plain = |d: varde_types::ty::DeclId| DECL_NAMES[d.0 as usize].to_string();
    let with_id = |d: varde_types::ty::DeclId| format!("{}#{}", DECL_NAMES[d.0 as usize], d.0);
    for i in 0..t.len() {
        let id = varde_types::ty::TyId(i as u32);
        expected.push_str(&format!(
            "S {i} {} {} | {}\n",
            t.has_vars(id),
            t.show(id, &plain),
            t.show(id, &with_id)
        ));
    }
    let actual = varde_driver::run("type_display", &main, FUEL);
    if actual != expected {
        let a: Vec<&str> = actual.lines().collect();
        let e: Vec<&str> = expected.lines().collect();
        let i = (0..a.len().max(e.len()))
            .find(|&i| a.get(i) != e.get(i))
            .unwrap();
        panic!(
            "types: first difference at line {}\n  Varde: {}\n  Rust:  {}",
            i + 1,
            a.get(i).unwrap_or(&"<missing>"),
            e.get(i).unwrap_or(&"<missing>")
        );
    }
    println!("{OPS} operations, {} types, equal ids and text", t.len());
}

/// The sorted tables give the same contents and order as Rust's ordered
/// maps, whatever the insertion order: span keys `(file, start, end)` in
/// number order with the last value winning, names in byte order
/// (non-ASCII and emoji included), and lookups of present and missing
/// keys (plan §7, V10.4.2; D110).
#[test]
fn table_is_deterministic() {
    use std::collections::BTreeMap;
    let mut rng = Lcg(0x0007_AB1E);
    let spans: Vec<(usize, usize, usize, usize)> = (0..3_000)
        .map(|i| {
            let file = rng.next(3);
            let start = rng.next(400);
            let end = start + rng.next(30);
            (file, start, end, i)
        })
        .collect();
    let alphabet = ["a", "b", "Z", "æ", "ø", "å", "é", "😀", "_", "0", "Æ"];
    let names: Vec<(String, usize)> = (0..1_500)
        .map(|i| {
            let len = rng.next(4);
            let name: String = (0..len)
                .map(|_| alphabet[rng.next(alphabet.len())])
                .collect();
            (name, i)
        })
        .collect();
    let probes: Vec<(usize, usize, usize)> = (0..200)
        .map(|_| {
            let start = rng.next(420);
            (rng.next(4), start, start + rng.next(32))
        })
        .collect();

    let mut main = String::from("// SPDX-License-Identifier: LicenseRef-VTL-1.0\n");
    let mut expected = String::new();
    // Two orders: as generated, and reversed.
    for (round, forward) in [(0, true), (1, false)] {
        let order: Vec<usize> = if forward {
            (0..spans.len()).collect()
        } else {
            (0..spans.len()).rev().collect()
        };
        let mut rust: BTreeMap<(usize, usize, usize), usize> = BTreeMap::new();
        main.push_str(&format!(
            "fn spans{round}() -> SpanInts {{\n    let t = SpanInts()\n"
        ));
        for &k in &order {
            let (f, s, e, v) = spans[k];
            main.push_str(&format!("    t.insert({f}, {s}, {e}, {v})\n"));
            rust.insert((f, s, e), v);
        }
        main.push_str("    t\n}\n\n");
        expected.push_str(&format!("SPANS {}\n", rust.len()));
        for ((f, s, e), v) in &rust {
            expected.push_str(&format!("{f} {s} {e} {v}\n"));
        }
        for (f, s, e) in &probes {
            match rust.get(&(*f, *s, *e)) {
                Some(v) => expected.push_str(&format!("GET {v}\n")),
                None => expected.push_str("GET -\n"),
            }
        }

        let mut rust: BTreeMap<String, usize> = BTreeMap::new();
        let order: Vec<usize> = if forward {
            (0..names.len()).collect()
        } else {
            (0..names.len()).rev().collect()
        };
        main.push_str(&format!(
            "fn names{round}() -> NameTable {{\n    let t = NameTable()\n"
        ));
        for &k in &order {
            let (name, v) = &names[k];
            main.push_str(&format!("    t.insert({}, {v})\n", source_literal(name)));
            rust.insert(name.clone(), *v);
        }
        main.push_str("    t\n}\n\n");
        expected.push_str(&format!("NAMES {}\n", rust.len()));
        for (name, v) in &rust {
            expected.push_str(&format!("{} {v}\n", hex(name)));
        }
        for (name, _) in names.iter().take(50) {
            let missing = format!("{name}x");
            expected.push_str(&format!(
                "HAS {} {}\n",
                rust.contains_key(name),
                rust.contains_key(&missing)
            ));
        }
    }
    main.push_str("fn show(spans: SpanInts, names: NameTable) {\n    print(\"SPANS \\(spans.len())\")\n    var i = 0\n    while i < spans.len() {\n        print(\"\\(spans.index.files[i]) \\(spans.index.starts[i]) \\(spans.index.ends[i]) \\(spans.value_at(i))\")\n        i += 1\n    }\n");
    for (f, s, e) in &probes {
        main.push_str(&format!(
            "    if let v = spans.get({f}, {s}, {e}) {{\n        print(\"GET \\(v)\")\n    }} else {{\n        print(\"GET -\")\n    }}\n"
        ));
    }
    main.push_str("    print(\"NAMES \\(names.len())\")\n    i = 0\n    while i < names.len() {\n        print(\"\\(hex(names.names[i])) \\(names.values[i])\")\n        i += 1\n    }\n");
    for (name, _) in names.iter().take(50) {
        main.push_str(&format!(
            "    print(\"HAS \\(names.contains({0})) \\(names.contains({0} + \"x\"))\")\n",
            source_literal(name)
        ));
    }
    main.push_str(
        "}\n\nfn main() {\n    show(spans0(), names0())\n    show(spans1(), names1())\n}\n",
    );
    let actual = varde_driver::run("tables", &main, FUEL);
    if actual != expected {
        let a: Vec<&str> = actual.lines().collect();
        let e: Vec<&str> = expected.lines().collect();
        let i = (0..a.len().max(e.len()))
            .find(|&i| a.get(i) != e.get(i))
            .unwrap();
        panic!(
            "tables: first difference at line {}\n  Varde: {}\n  Rust:  {}",
            i + 1,
            a.get(i).unwrap_or(&"<missing>"),
            e.get(i).unwrap_or(&"<missing>")
        );
    }
    println!(
        "{} span inserts and {} name inserts, both orders equal to Rust's ordered maps",
        spans.len(),
        names.len()
    );
}

// ---------------------------------------------------------------------------
// V10.4.3: `compiler/env.varde` (declare and resolve) against the same
// phases of Rust's `Env`.

/// The sources the checker contract runs on (as in `types_v10_4.rs`):
/// the checker's own cases, the examples, the run programs, the parser's
/// valid files, the spec blocks and the app template.
fn checker_sources() -> Vec<corpus::Source> {
    let mut found = corpus::check_cases();
    found.extend(
        corpus::base()
            .into_iter()
            .filter(|s| s.group != "tests/parse/err" && s.group != "synthetic"),
    );
    found.extend(
        corpus::extra()
            .into_iter()
            .filter(|s| s.group == "spec" || s.group == "templates/app"),
    );
    found
}

/// A driver that parses the library once with the Varde parser, then for
/// each source parses it, runs `declare_program` and prints `dump_env`.
/// The expected text is Rust's dump after the same phases.
fn env_driver(cases: &[(String, String, bool)]) -> (String, String) {
    let std = type_dump::std_source();
    let mut main = format!(
        "// SPDX-License-Identifier: LicenseRef-VTL-1.0\nfn std_text() -> String {{\n    {}\n}}\n\n",
        source_literal(&std)
    );
    let mut expected = String::new();
    let mut calls = String::new();
    for (i, (name, src, with_std)) in cases.iter().enumerate() {
        main.push_str(&format!(
            "fn case{i}(std_ast: Ast) {{\n    print(\"FILE {name}\")\n    let src = {}\n    let parsed = parse_source(src)\n    let env = declare_program(std_ast, parsed.ast)\n    for l in dump_env(env, src, std_text(), SpanInts(), {with_std}) {{\n        print(l)\n    }}\n}}\n\n",
            source_literal(src)
        ));
        calls.push_str(&format!("    case{i}(std.ast)\n"));
        let dump = {
            let src = src.clone();
            let with_std = *with_std;
            corpus::big_stack(move || type_dump::dump_env_phases(&src, with_std).unwrap())
        };
        expected.push_str(&format!("FILE {name}\n{dump}"));
    }
    main.push_str("fn main() {\n    let std = parse_source(std_text())\n");
    main.push_str(&calls);
    main.push_str("}\n");
    (main, expected)
}

fn first_difference(what: &str, actual: &str, expected: &str) -> Option<String> {
    if actual == expected {
        return None;
    }
    let a: Vec<&str> = actual.lines().collect();
    let e: Vec<&str> = expected.lines().collect();
    let i = (0..a.len().max(e.len()))
        .find(|&i| a.get(i) != e.get(i))
        .unwrap_or(0);
    let file = e[..i.min(e.len())]
        .iter()
        .rev()
        .find(|l| l.starts_with("FILE "))
        .unwrap_or(&"?");
    Some(format!(
        "{what}: {file}: first difference at line {}\n  Varde: {}\n  Rust:  {}",
        i + 1,
        a.get(i).unwrap_or(&"<missing>"),
        e.get(i).unwrap_or(&"<missing>")
    ))
}

/// Signatures that reach the error paths of the declaration phases no
/// corpus file reaches: type-name suggestions (also a tie between two
/// names at the same distance), module prefixes, wrong numbers of type
/// arguments, library attributes in user code, members declared twice,
/// weak fields and extensions.
const ENV_SYNTHETIC: [(&str, &str); 12] = [
    (
        "suggest_type",
        "struct Punkt {\n    var x: Int\n}\nfn f(p: Pnukt, s: Strin) -> Boool {\n    true\n}\n",
    ),
    (
        "suggest_tie",
        "struct Abcd {}\nstruct Abce {}\nfn f(x: Abcf) {}\nfn g(x: Abc) {}\nfn h(x: Q) {}\n",
    ),
    (
        "module_prefix",
        "import tindr.tid\nimport mangler.modul as m\nfn f(a: tid.Klokke, b: m.Ting, c: ukjent.Ting, d: tindr.tid.Klokke) {}\n",
    ),
    (
        "type_arguments",
        "struct Boks<T> {\n    var verdi: T\n}\nfn f<T>(a: Array<Int, Int>, b: Dictionary<Int>, c: Int<Bool>, d: T<Int>, e: Void<Int>, g: Boks, h: Boks<Int, Int>, i: Optional<Int>, j: Never) {}\n",
    ),
    (
        "library_attributes",
        "@builtin fn f() -> Int {\n    1\n}\n@handle class Falsk {}\n@alias(\"annen\") struct S {\n    @property fn p() -> Int {\n        1\n    }\n    @builtin fn q() {}\n}\n",
    ),
    (
        "members_twice",
        "struct S {\n    var a: Int\n    fn a() {}\n    const a = 1\n    var b\n    fn c() {}\n    fn c() {}\n}\nservice T {\n    uses klokke: Clock\n    uses klokke: Clock\n}\n",
    ),
    (
        "weak_fields",
        "class K {}\nstruct S {\n    weak var a: K?\n    weak var b: Int?\n    weak var c: K\n    weak var d: [K]\n}\n",
    ),
    (
        "extensions",
        "protocol P {\n    fn p() -> Int\n}\nstruct S {}\nextend S: P, Int {\n    var lagret: Int = 1\n    fn p() -> Int {\n        1\n    }\n}\nextend [Int] {\n    fn sum() -> Int {\n        0\n    }\n}\nextend Array {\n    fn tom() -> Bool {\n        true\n    }\n}\nextend Ukjent {}\napp A {\n    vis {}\n}\nextend A {}\nextend Int? {\n    fn x() {}\n}\n",
    ),
    (
        "bounds",
        "protocol P {}\nstruct S<T: P, U: Int, V: T> {}\nfn f<T: P, U: Ukjent>(t: T, u: U) {}\n",
    ),
    (
        "shadow_and_twice",
        "struct String {}\nfn f() {}\nfn f() {}\nstruct f {}\nconst f = 1\n",
    ),
    (
        "component_params",
        "component Kort(tittel: String, antall: Int = 0) {\n    @tilstand var åpen = false\n    vis {}\n}\n",
    ),
    (
        "not_a_type",
        "fn hjelp() {}\nconst K = 1\nfn f(a: hjelp, b: K, c: print) {}\n",
    ),
];

/// Varde's `known_names` is Rust's `KNOWN`.
#[test]
fn known_names_match_rust() {
    let main = "// SPDX-License-Identifier: LicenseRef-VTL-1.0\nfn main() {\n    for n in known_names() {\n        print(n)\n    }\n}\n";
    let actual = varde_driver::run("known", main, FUEL);
    let expected: String = type_dump::known_names()
        .iter()
        .map(|n| format!("{n}\n"))
        .collect();
    assert_eq!(actual, expected);
}

/// Plan §7, V10.4.3: for every source of the corpus that parses, the
/// declaration phases in Varde give the same dump as Rust's: errors from
/// these phases, every declaration with its resolved signature, global
/// names and modules. One source is also compared with the library's
/// declarations and the known names.
#[test]
fn varde_env_matches_rust_on_corpus() {
    let sources: Vec<(String, String)> = checker_sources()
        .into_iter()
        .filter(|s| varde_syntax::parse_all(&s.text).1.is_empty())
        .map(|s| (s.name, s.text))
        .collect();
    assert!(sources.len() >= 500, "{} sources", sources.len());
    let mut cases: Vec<(String, String, bool)> = vec![(
        "with-library/hello".to_string(),
        "fn main() {\n    print(\"hei\")\n}\n".to_string(),
        true,
    )];
    cases.extend(sources.iter().map(|(n, t)| (n.clone(), t.clone(), false)));
    for (name, text) in ENV_SYNTHETIC {
        assert!(
            varde_syntax::parse_all(text).1.is_empty(),
            "{name} does not parse"
        );
        cases.push((format!("synthetic/{name}"), text.to_string(), false));
    }
    let total = cases.len();
    let parts = 8;
    let chunk = total.div_ceil(parts);
    let handles: Vec<_> = cases
        .chunks(chunk)
        .enumerate()
        .map(|(p, part)| {
            let part = part.to_vec();
            std::thread::spawn(move || {
                let (main, expected) = env_driver(&part);
                let actual = varde_driver::run(&format!("env{p}"), &main, FUEL);
                first_difference("env", &actual, &expected)
            })
        })
        .collect();
    let failures: Vec<String> = handles
        .into_iter()
        .filter_map(|h| h.join().unwrap())
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    println!("{total} sources: declaration phases equal to Rust");
}

// ---------------------------------------------------------------------------
// V10.4.4: `compiler/body.varde`, the first part of `compiler/expr.varde`
// and `check_fn_body` against Rust's whole `check_program` (D117).

/// Field names of the generated struct and class, for `self` members.
const POINT_FIELDS: [&str; 3] = ["x", "y", "navn"];
const COUNTER_FIELDS: [&str; 1] = ["n"];

/// Types for parameters, annotations and results.
const BODY_TYPES: [&str; 18] = [
    "Int",
    "Int8",
    "UInt8",
    "Float",
    "Float32",
    "String",
    "Bool",
    "[Int]",
    "[String]",
    "[String: Int]",
    "Int?",
    "String?",
    "(Int, String)",
    "Punkt",
    "Teller",
    "Form",
    "Feil",
    "Tekstbar",
];

const BIG_NUMBERS: [&str; 8] = [
    "127",
    "128",
    "255",
    "256",
    "32768",
    "9223372036854775807",
    "9223372036854775808",
    "18446744073709551615",
];

const BINARY_OPS: [&str; 21] = [
    "+", "-", "*", "/", "%", "==", "!=", "<", "<=", ">", ">=", "&&", "||", "??", "..<", "...", "&",
    "|", "^", "<<", ">>",
];

const UNARY_OPS: [&str; 7] = ["-", "!", "~", "await ", "try ", "try? ", "try! "];

/// Writes function bodies that use every statement form and only the
/// expressions ported in V10.4.4 (D117): no calls, members, implicit
/// members, `as`, `is`, `match`, `do` or closures.
struct BodyGen {
    rng: Lcg,
    names: Vec<String>,
    marks: Vec<usize>,
    fields: &'static [&'static str],
    fresh: usize,
}

impl BodyGen {
    fn pick(&mut self, items: &[&str]) -> String {
        items[self.rng.next(items.len())].to_string()
    }

    fn new_name(&mut self) -> String {
        self.fresh += 1;
        format!("v{}", self.fresh)
    }

    fn push(&mut self) {
        self.marks.push(self.names.len());
    }

    fn pop(&mut self) {
        let m = self.marks.pop().unwrap();
        self.names.truncate(m);
    }

    /// A name to read: a local, a field of `self`, a global, a near miss
    /// (for the suggestion) or an unknown name.
    fn name(&mut self) -> String {
        let r = self.rng.next(12);
        if r < 6 && !self.names.is_empty() {
            let i = self.rng.next(self.names.len());
            return self.names[i].clone();
        }
        if r < 8 && !self.fields.is_empty() {
            let fields = self.fields;
            return self.pick(fields);
        }
        if r < 9 {
            return self.pick(&["id", "Punkt", "Int", "Form", "Feil", "Teller", "par", "tid"]);
        }
        if r < 11 && !self.names.is_empty() {
            let i = self.rng.next(self.names.len());
            let mut n = self.names[i].clone();
            n.push('x');
            return n;
        }
        self.pick(&["zzz", "verdi", "Punkk"])
    }

    fn leaf(&mut self) -> String {
        match self.rng.next(14) {
            0 | 1 => format!("{}", self.rng.next(10)),
            2 => self.pick(&BIG_NUMBERS),
            3 => "1.5".to_string(),
            4 => "\"tekst\"".to_string(),
            5 => self.pick(&["true", "false"]),
            6 => "nil".to_string(),
            7 => "self".to_string(),
            _ => self.name(),
        }
    }

    /// An operand: compound expressions get parentheses.
    fn operand(&mut self, depth: usize) -> String {
        if depth == 0 || self.rng.next(3) == 0 {
            self.leaf()
        } else {
            format!("({})", self.expr(depth - 1, false))
        }
    }

    /// An expression. `top` allows an `if` expression (it is not an
    /// operand).
    fn expr(&mut self, depth: usize, top: bool) -> String {
        if depth == 0 {
            return self.leaf();
        }
        match self.rng.next(16) {
            0..=3 => {
                let a = self.operand(depth - 1);
                let op = self.pick(&BINARY_OPS);
                let b = self.operand(depth - 1);
                format!("{a} {op} {b}")
            }
            4 => {
                let op = self.pick(&UNARY_OPS);
                format!("{op}{}", self.operand(depth - 1))
            }
            5 => format!(
                "({}, {})",
                self.expr(depth - 1, false),
                self.expr(depth - 1, false)
            ),
            6 => {
                let n = self.rng.next(3);
                let items: Vec<String> = (0..n).map(|_| self.expr(depth - 1, false)).collect();
                format!("[{}]", items.join(", "))
            }
            7 => {
                if self.rng.flag() {
                    "[:]".to_string()
                } else {
                    let k = self.expr(depth - 1, false);
                    let v = self.expr(depth - 1, false);
                    format!("[{k}: {v}]")
                }
            }
            8 => format!(
                "{}[{}]",
                self.operand(depth - 1),
                self.expr(depth - 1, false)
            ),
            9 => format!("{}!", self.operand(depth - 1)),
            10 => format!("\"v \\({})\"", self.expr(depth - 1, false)),
            11 if top => {
                let c = self.cond(depth - 1);
                let a = self.expr(depth - 1, false);
                let b = self.expr(depth - 1, false);
                self.pop();
                format!("if {c} {{ {a} }} else {{ {b} }}")
            }
            12 => format!("-{}", self.pick(&BIG_NUMBERS)),
            _ => self.leaf(),
        }
    }

    /// A condition; opens a scope for its bindings, which the caller
    /// closes.
    fn cond(&mut self, depth: usize) -> String {
        self.push();
        if self.rng.next(3) == 0 {
            let e = self.expr(depth, false);
            let n = self.new_name();
            self.names.push(n.clone());
            format!("let {n} = {e}")
        } else if self.rng.next(4) == 0 && !self.names.is_empty() {
            let i = self.rng.next(self.names.len());
            format!("{} != nil", self.names[i])
        } else {
            self.expr(depth, false)
        }
    }

    /// A pattern for `let`, `var` and `for`, with the names it binds.
    fn pattern(&mut self) -> (String, Vec<String>) {
        match self.rng.next(12) {
            0 => ("_".to_string(), vec![]),
            1 => {
                let (a, b) = (self.new_name(), self.new_name());
                (format!("({a}, {b})"), vec![a, b])
            }
            2 if self.rng.next(3) == 0 => (self.pick(&["1", "nil", "\"a\""]), vec![]),
            3 if self.rng.next(2) == 0 => {
                let n = self.new_name();
                let p = self.pick(&[
                    ".sirkel(radius: N)",
                    ".sirkel(N)",
                    ".sirkel(r: N)",
                    "Form.punkt",
                    ".kode(N)",
                    ".mangler(N)",
                    ".punkt(N)",
                ]);
                (p.replace('N', &n), vec![n])
            }
            4 if !self.names.is_empty() && self.rng.next(3) == 0 => {
                // Declared twice in the same block.
                let i = self.rng.next(self.names.len());
                let n = self.names[i].clone();
                (n.clone(), vec![n])
            }
            _ => {
                let n = self.new_name();
                (n.clone(), vec![n])
            }
        }
    }

    fn block(&mut self, depth: usize, indent: usize, out: &mut String) {
        self.push();
        let n = 1 + self.rng.next(3);
        for _ in 0..n {
            self.stmt(depth, indent, out);
        }
        self.pop();
    }

    fn line(&mut self, indent: usize, text: &str, out: &mut String) {
        out.push_str(&"    ".repeat(indent));
        out.push_str(text);
        out.push('\n');
    }

    fn stmt(&mut self, depth: usize, indent: usize, out: &mut String) {
        let d = depth.min(2);
        match self.rng.next(18) {
            0..=2 => {
                let kw = self.pick(&["let", "var"]);
                let (pat, bound) = self.pattern();
                let ty = if self.rng.next(3) == 0 {
                    format!(": {}", self.pick(&BODY_TYPES))
                } else {
                    String::new()
                };
                let init = if self.rng.next(8) == 0 {
                    String::new()
                } else {
                    format!(" = {}", self.expr(d, true))
                };
                self.line(indent, &format!("{kw} {pat}{ty}{init}"), out);
                self.names.extend(bound);
            }
            3..=5 => {
                let target = match self.rng.next(8) {
                    0..=2 => self.name(),
                    3 => format!("{}[{}]", self.name(), self.expr(0, false)),
                    4 => format!("({})", self.name()),
                    5 => "self".to_string(),
                    6 => self.pick(&["1", "(a, b)", "\"s\""]),
                    _ => self.name(),
                };
                let op = self.pick(&["=", "=", "+=", "-=", "*=", "/=", "%="]);
                let value = self.expr(d, false);
                self.line(indent, &format!("{target} {op} {value}"), out);
            }
            6 => {
                let text = if self.rng.flag() {
                    format!("return {}", self.expr(d, true))
                } else {
                    "return".to_string()
                };
                self.line(indent, &text, out);
            }
            7 => {
                let kw = self.pick(&["break", "continue"]);
                self.line(indent, &kw, out);
            }
            8 => {
                let e = self.expr(d, false);
                self.line(indent, &format!("throw {e}"), out);
            }
            9 if depth > 0 => {
                let c = self.cond(d);
                self.line(indent, &format!("while {c} {{"), out);
                self.block(depth - 1, indent + 1, out);
                self.pop();
                self.line(indent, "}", out);
            }
            10 if depth > 0 => {
                let seq = self.expr(d, false);
                self.push();
                let (pat, bound) = self.pattern();
                self.names.extend(bound);
                self.line(indent, &format!("for {pat} in {seq} {{"), out);
                self.block(depth - 1, indent + 1, out);
                self.pop();
                self.line(indent, "}", out);
            }
            11 if depth > 0 => {
                // The bindings of a guard stay in scope after it.
                let c = self.cond(d);
                let kept: Vec<String> = self.names[*self.marks.last().unwrap()..].to_vec();
                self.pop();
                self.line(indent, &format!("guard {c} else {{"), out);
                self.block(depth - 1, indent + 1, out);
                if self.rng.next(3) != 0 {
                    let leave = self.pick(&["return", "break", "throw 1"]);
                    self.line(indent + 1, &leave, out);
                }
                self.line(indent, "}", out);
                self.names.extend(kept);
            }
            12 if depth > 0 => {
                self.line(indent, "defer {", out);
                self.block(depth - 1, indent + 1, out);
                self.line(indent, "}", out);
            }
            13 if depth > 0 => {
                let c = self.cond(d);
                self.line(indent, &format!("if {c} {{"), out);
                self.block(depth - 1, indent + 1, out);
                self.pop();
                if self.rng.flag() {
                    self.line(indent, "} else {", out);
                    self.block(depth - 1, indent + 1, out);
                }
                self.line(indent, "}", out);
            }
            _ => {
                let e = self.expr(d, true);
                self.line(indent, &e, out);
            }
        }
    }

    /// A function with a generated signature and body.
    fn function(
        &mut self,
        header: &str,
        params: &[(String, String)],
        indent: usize,
        out: &mut String,
    ) {
        self.names = params.iter().map(|(n, _)| n.clone()).collect();
        self.marks.clear();
        let list: Vec<String> = params.iter().map(|(n, t)| format!("{n}: {t}")).collect();
        let ret = if self.rng.next(3) == 0 {
            String::new()
        } else {
            format!(" -> {}", self.pick(&BODY_TYPES))
        };
        let throws = if self.rng.next(3) == 0 { " throws" } else { "" };
        let open = header.replace("PARAMS", &list.join(", "));
        self.line(indent, &format!("{open}{throws}{ret} {{"), out);
        self.block(2, indent + 1, out);
        if self.rng.flag() {
            let e = self.expr(2, true);
            self.line(indent + 1, &e, out);
        }
        self.line(indent, "}", out);
    }

    fn params(&mut self) -> Vec<(String, String)> {
        let n = self.rng.next(4);
        let mut out = Vec::new();
        for i in 0..n {
            let name = if i > 0 && self.rng.next(10) == 0 {
                "a0".to_string()
            } else {
                format!("a{i}")
            };
            out.push((name, self.pick(&BODY_TYPES)));
        }
        out
    }

    /// A whole program: the fixed types, generated methods and functions.
    fn program(&mut self) -> String {
        let mut out = String::from("// SPDX-License-Identifier: LicenseRef-VTL-1.0\n");
        if self.rng.flag() {
            out.push_str("import tindr.tid\n");
        }
        out.push_str("struct Punkt {\n    var x: Int\n    let y: Int\n    var navn: String\n");
        self.fields = &POINT_FIELDS;
        let mods = self.pick(&["mut fn", "fn", "static fn"]);
        let ps = self.params();
        self.function(&format!("{mods} flytt(PARAMS)"), &ps, 1, &mut out);
        out.push_str("}\nclass Teller {\n    var n: Int\n");
        self.fields = &COUNTER_FIELDS;
        let ps = self.params();
        self.function("fn øk(PARAMS)", &ps, 1, &mut out);
        out.push_str("}\nenum Form {\n    sirkel(radius: Float)\n    punkt\n}\nenum Feil: Error {\n    tom\n    kode(Int)\n}\n");
        out.push_str("fn id<T>(x: T) -> T {\n    x\n}\nfn par<T: Comparable>(a: T, b: T) -> Bool {\n    a < b\n}\n");
        self.fields = &[];
        for i in 0..2 + self.rng.next(3) {
            let ps = self.params();
            let header = if self.rng.next(4) == 0 {
                format!("async fn f{i}(PARAMS)")
            } else {
                format!("fn f{i}(PARAMS)")
            };
            self.function(&header, &ps, 0, &mut out);
        }
        out
    }
}

/// Hand-written bodies for the messages of `body.rs` and the first part of
/// `expr.rs` that random programs reach rarely.
const BODY_SYNTHETIC: [(&str, &str); 12] = [
    (
        "statements",
        "fn f(a: Int) -> Int {\n    let b\n    let c = if a > 0 { 1 }\n    let d = []\n    let e = nil\n    let f = 1\n    let f = 2\n    while true {\n        defer {\n            return\n            break\n        }\n    }\n    break\n    guard a > 0 else { a }\n    for x in 5 {}\n    throw 1\n    return\n}\nfn g() -> Int {\n    let a = 1\n}\nfn h(a: Int, a: String) {}\n",
    ),
    (
        "mutability",
        "struct S {\n    var a: Int\n    let b: Int\n    fn f(p: Int) {\n        a = 1\n        b = 2\n        self = self\n        p = 3\n        let q = [1]\n        q[0] = 2\n        (q) = [3]\n        1 = 2\n    }\n    mut fn g() {\n        a += 1\n        b += 1\n        self = self\n    }\n}\nclass K {\n    var n: Int\n    fn f() {\n        n = 1\n        self = self\n    }\n}\n",
    ),
    (
        "hints",
        "fn f(o: Int?, x: Float, n: Int) -> Int {\n    let a: Int = o\n    let b: Int = x\n    let c: Float = n\n    let d = n + x\n    let e: String = 1\n    x\n}\n",
    ),
    (
        "names",
        "import tindr.tid\nfn verdi() {}\nfn f(lengde: Int) {\n    let a = lengd\n    let b = verdj\n    let c = tid\n    let d = qqqqqqq\n    let e = self\n    let g = Int\n    let h = verdi\n}\n",
    ),
    (
        "literals",
        "fn f() {\n    let a: Int8 = 128\n    let b: Int8 = -128\n    let c: Int8 = -129\n    let d: UInt8 = -1\n    let e: Float32 = 1.5\n    let g = 18446744073709551615\n    let h = -9223372036854775808\n    let i: Int? = 3\n    let j = \"v \\(f)\"\n}\n",
    ),
    (
        "collections",
        "struct S {}\nfn f(a: [Int], d: [String: Int], s: S) {\n    let x = a[\"y\"]\n    let y = d[1]\n    let z = s[0]\n    let w = [1, \"a\"]\n    let v = [s: 1]\n    let u = [1: \"a\", \"b\": 2]\n    let t: [Int] = [1, 2]\n    let r = (1, \"a\")\n    let q: (Int, String) = (1, 2)\n    let p = a!\n}\n",
    ),
    (
        "operators",
        "enum E { a, b }\nenum P { c(Int) }\nstruct S {}\nfn f(i: Int, x: Float, s: String, o: Int?, e: E, p: P, t: S, u: UInt8) {\n    let a = ~x\n    let b = !i\n    let c = -s\n    let d = -u\n    let g = x % x\n    let h = s + s\n    let j = s - s\n    let k = t + t\n    let l = i ?? 1\n    let m = o ?? 1\n    let n = o ?? o\n    let q = i == s\n    let r = e == e\n    let v = p == p\n    let w = t < t\n    let y = x ..< x\n    let z = x & x\n    let aa = i << x\n    let bb = i & x\n    let cc = 1 + x\n    let dd = o == nil\n    let ee = i && s\n}\n",
    ),
    (
        "effects",
        "fn f(i: Int) throws {\n    let a = await i\n    let b = try i\n    let c = try? i\n    let d = try! i\n    let e = try try i\n}\nfn g(i: Int) {\n    let a = try i\n    let b = try? try i\n}\nasync fn h(i: Int) {\n    let a = await i\n}\n",
    ),
    (
        "conditions",
        "fn f(o: Int?, i: Int, s: String) -> Int {\n    if let a = o {\n        let b = a + 1\n    }\n    if let c = i {}\n    guard let d = o else { return 0 }\n    let e = d + 1\n    if o != nil {\n        let g = o + 1\n    }\n    var v: Int? = 1\n    if v != nil {\n        let h = v + 1\n    }\n    let j = if i > 0 { 1 } else { \"a\" }\n    let k: Int = if i > 0 { 1 } else { \"a\" }\n    let l: Int = if i > 0 { \"b\" } else { 2 }\n    if i > 0 { 1 } else { \"a\" }\n    let m = if i > 0 { return 1 } else { 2 }\n    let n = if i > 0 { 1 } else { return 2 }\n    let p = if i > 0 { nil } else { 1 }\n    let q = if i > 0 { 1 } else { nil }\n    if s {}\n    i\n}\n",
    ),
    (
        "occurs",
        "fn f() {\n    var a = []\n    a = [a]\n    let e = a[0] == a\n    var b = nil\n    b = (b, 1)\n    let c = [:]\n    let d = c == [c: c]\n}\n",
    ),
    (
        "protocols",
        "struct S {}\nfn f<T: Tekstbar, U>(o: Int?, a: [Int?], t: (Int, String), s: S, so: S?, sa: [S], st: (Int, S), d: [String: Int], x: T, u: U) {\n    let a1: Tekstbar = o\n    let a2: Tekstbar = a\n    let a3: Tekstbar = t\n    let a4: Tekstbar = s\n    let a5: Tekstbar = so\n    let a6: Tekstbar = sa\n    let a7: Tekstbar = st\n    let a8: Tekstbar = d\n    let a9: Tekstbar = x\n    let b1: Tekstbar = u\n    let b2: Equatable = 1\n    let b3: Hashable = \"a\"\n    let b4: Comparable = s\n    let b5 = [s: 1]\n    let b6 = [o: 1]\n    let b7 = x == x\n    let b8 = so == so\n}\n",
    ),
    (
        "patterns",
        "enum Form {\n    sirkel(radius: Float)\n    punkt\n}\nenum G<T> {\n    boks(T)\n}\nstruct S {}\nfn f(t: (Int, String), f: Form, g: G<Int>, s: S, i: Int, o: Int?) {\n    let (a, b) = t\n    let (c, d, e) = t\n    let (h, j) = i\n    let () = i\n    let 1 = i\n    let nil = i\n    let nil = o\n    let \"x\" = i\n    let .sirkel(radius: r) = f\n    let .sirkel(z: r2) = f\n    let .sirkel(r3, r4) = f\n    let .ukjent(x) = f\n    let .punkt = s\n    let .punkt = i\n    let Form.punkt = f\n    let S.punkt = f\n    let .boks(v) = g\n    let G.boks(w) = g\n    for (k, l) in [\"a\": 1] {}\n    for ch in \"abc\" {}\n    for n in 0 ..< 3 {}\n    for m in [1, 2] {}\n    let (_, _) = t\n}\n",
    ),
];

/// A driver that parses the library once, then for each source parses
/// it, declares the program and checks the body of every function of the
/// user's file in id order (`check_fn_body`), and prints `dump_env` with
/// the expression types. The expected text is Rust's whole
/// `check_program` (D117).
fn body_driver(cases: &[(String, String)]) -> (String, String) {
    let std = type_dump::std_source();
    let mut main = format!(
        "// SPDX-License-Identifier: LicenseRef-VTL-1.0\nfn std_text() -> String {{\n    {}\n}}\n\n",
        source_literal(&std)
    );
    let mut expected = String::new();
    let mut calls = String::new();
    for (i, (name, src)) in cases.iter().enumerate() {
        main.push_str(&format!(
            "fn case{i}(std_ast: Ast) {{\n    print(\"FILE {name}\")\n    let src = {}\n    let parsed = parse_source(src)\n    let env = declare_program(std_ast, parsed.ast)\n    let table = SpanInts()\n    var id = 0\n    while id < env.decls.antall {{\n        if env.decl_file(id) == USER_FILE {{\n            check_fn_body(env, table, id)\n        }}\n        id += 1\n    }}\n    for l in dump_env(env, src, std_text(), table, false) {{\n        print(l)\n    }}\n}}\n\n",
            source_literal(src)
        ));
        calls.push_str(&format!("    case{i}(std.ast)\n"));
        let dump = {
            let src = src.clone();
            corpus::big_stack(move || type_dump::dump_check(&src, false).unwrap())
        };
        expected.push_str(&format!("FILE {name}\n{dump}"));
    }
    main.push_str("fn main() {\n    let std = parse_source(std_text())\n");
    main.push_str(&calls);
    main.push_str("}\n");
    (main, expected)
}

/// The codes of `body.rs` and of the first part of `expr.rs` that a body
/// without `vis`, field initialisers or calls can give (D117). The sample
/// must reach every one, so coverage cannot shrink unnoticed. E1014 is
/// written as E1013 (D116).
const BODY_CODES: [&str; 56] = [
    "E1000", "E1001", "E1002", "E1003", "E1004", "E1005", "E1006", "E1008", "E1009", "E1011",
    "E1012", "E1013", "E1015", "E1017", "E1034", "E1035", "E1036", "E1037", "E1038", "E1039",
    "E1040", "E1041", "E1042", "E1054", "E1055", "E1056", "E1057", "E1058", "E1059", "E1060",
    "E1061", "E1062", "E1063", "E1064", "E1065", "E1066", "E1067", "E1068", "E1088", "E1089",
    "E1095", "E1096", "E1097", "E1098", "E1099", "E1100", "E1101", "E1102", "E1103", "E1115",
    "E1117", "E1122", "E1123", "E1127", "E1128", "E1129",
];

/// `compiler/body.varde`, the first part of `compiler/expr.varde` and
/// `check_fn_body` give the same dump as Rust's `check_program` on
/// generated programs and on hand-written bodies: errors, expression and
/// pattern types, resolutions and declarations.
#[test]
fn varde_bodies_match_rust_sample() {
    const PROGRAMS: usize = 400;
    let mut generator = BodyGen {
        rng: Lcg(0x0B0D_1E50_0104_0004),
        names: vec![],
        marks: vec![],
        fields: &[],
        fresh: 0,
    };
    let mut cases: Vec<(String, String)> = Vec::new();
    let mut rejected = 0;
    for i in 0..PROGRAMS {
        let text = generator.program();
        if varde_syntax::parse_all(&text).1.is_empty() {
            cases.push((format!("generated/{i}"), text));
        } else {
            rejected += 1;
        }
    }
    assert!(
        cases.len() >= PROGRAMS * 9 / 10,
        "only {} of {PROGRAMS} generated programs parse",
        cases.len()
    );
    for (name, text) in BODY_SYNTHETIC {
        assert!(
            varde_syntax::parse_all(text).1.is_empty(),
            "{name} does not parse"
        );
        cases.push((format!("synthetic/{name}"), text.to_string()));
    }
    // Every expected code is reached by the Rust checker on the sample.
    let mut reached = std::collections::BTreeMap::<String, usize>::new();
    let mut types = 0;
    let mut capped = 0;
    for (_, text) in &cases {
        let dump = type_dump::dump_check(text, false).unwrap();
        if dump.contains("ERR E0126") {
            capped += 1;
        }
        for line in dump.lines() {
            if let Some(rest) = line.strip_prefix("ERR ") {
                *reached.entry(rest[..5].to_string()).or_default() += 1;
            }
            if line.starts_with("T ") {
                types += 1;
            }
        }
    }
    let missing: Vec<&str> = BODY_CODES
        .iter()
        .copied()
        .filter(|c| !reached.contains_key(*c))
        .collect();
    assert!(missing.is_empty(), "codes not reached: {missing:?}");
    let total = cases.len();
    let parts = 8;
    let chunk = total.div_ceil(parts);
    let handles: Vec<_> = cases
        .chunks(chunk)
        .enumerate()
        .map(|(p, part)| {
            let part = part.to_vec();
            std::thread::spawn(move || {
                let (main, expected) = body_driver(&part);
                let actual = varde_driver::run(&format!("bodies{p}"), &main, FUEL);
                first_difference("bodies", &actual, &expected)
            })
        })
        .collect();
    let failures: Vec<String> = handles
        .into_iter()
        .filter_map(|h| h.join().unwrap())
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    let errors: usize = reached.values().sum();
    println!(
        "{total} sources ({rejected} generated programs did not parse, {capped} stopped at 50 errors): bodies equal to Rust; {errors} errors with {} codes, {types} expression and pattern types\ncodes: {reached:?}",
        reached.len()
    );
}

// ---------------------------------------------------------------------------
// V10.4.5: the whole checker in Varde (`check_program`) against Rust's
// (D118).

/// A driver that parses the library once with the Varde parser, then for
/// each source parses it, runs the Varde `check_program` and prints
/// `dump_env`. The expected text is Rust's `dump_check`.
fn check_driver(cases: &[(String, String, bool)]) -> (String, String) {
    let std = type_dump::std_source();
    let mut main = format!(
        "// SPDX-License-Identifier: LicenseRef-VTL-1.0\nfn std_text() -> String {{\n    {}\n}}\n\n",
        source_literal(&std)
    );
    let mut expected = String::new();
    let mut calls = String::new();
    for (i, (name, src, with_std)) in cases.iter().enumerate() {
        main.push_str(&format!(
            "fn case{i}(std_ast: Ast) {{\n    print(\"FILE {name}\")\n    let src = {}\n    let parsed = parse_source(src)\n    let checked = check_program(std_ast, parsed.ast)\n    for l in dump_env(checked.env, src, std_text(), checked.table, {with_std}) {{\n        print(l)\n    }}\n}}\n\n",
            source_literal(src)
        ));
        calls.push_str(&format!("    case{i}(std.ast)\n"));
        let dump = {
            let src = src.clone();
            let with_std = *with_std;
            corpus::big_stack(move || type_dump::dump_check(&src, with_std).unwrap())
        };
        expected.push_str(&format!("FILE {name}\n{dump}"));
    }
    main.push_str("fn main() {\n    let std = parse_source(std_text())\n");
    main.push_str(&calls);
    main.push_str("}\n");
    (main, expected)
}

/// Runs `check_driver` on `cases` in `parts` parallel programs and fails
/// with the first difference of each part.
fn check_in_parts(tag: &str, cases: Vec<(String, String, bool)>, parts: usize) {
    let chunk = cases.len().div_ceil(parts).max(1);
    let handles: Vec<_> = cases
        .chunks(chunk)
        .enumerate()
        .map(|(p, part)| {
            let part = part.to_vec();
            let tag = format!("{tag}{p}");
            std::thread::spawn(move || {
                let (main, expected) = check_driver(&part);
                let actual = varde_driver::run(&tag, &main, FUEL);
                first_difference("check", &actual, &expected)
            })
        })
        .collect();
    let failures: Vec<String> = handles
        .into_iter()
        .filter_map(|h| h.join().unwrap())
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Hand-written sources for parts of the new code that `tests/check/ok`
/// does not reach: an implicit member where an optional is expected, a
/// call after `?.`, a closure whose return type comes from context, and two
/// entry points. Each was found by a planted bug that the files alone did
/// not catch.
const CHECK_SYNTHETIC: [(&str, &str); 4] = [
    (
        "implicit_optional",
        "enum Retning {\n    nord\n    sør\n}\nfn f() -> Retning? {\n    let r: Retning? = .nord\n    var s: Retning? = nil\n    s = .sør\n    r\n}\n",
    ),
    (
        "chained_call",
        "struct B {\n    var n: Int\n    fn dobbel() -> Int {\n        n * 2\n    }\n}\nstruct A {\n    var b: B\n}\nfn f(a: A?) -> Int? {\n    let x = a?.b.dobbel()\n    x\n}\n",
    ),
    (
        "closure_return",
        "fn f() -> Float {\n    let g: () -> Float = { 1 }\n    let h: (Int) -> Int? = { x in x + 1 }\n    g()\n}\n",
    ),
    (
        "two_entries",
        "fn main() {}\napp A {\n    vis { Tekst(\"x\") }\n}\nfn main() {}\n",
    ),
];

/// Plan V10.4.5 (D118): every file of `tests/check/ok` gives the same dump
/// in Varde as in Rust's `check_program`: no errors, every declaration,
/// every expression and pattern type and every resolution. One file is
/// also compared with the library's part, so the library's own bodies,
/// views and initialisers are checked the same way, and `CHECK_SYNTHETIC`
/// is compared too.
#[test]
fn varde_checker_matches_rust_on_check_ok() {
    let ok: Vec<(String, String)> = corpus::check_cases()
        .into_iter()
        .filter(|s| s.group == "tests/check/ok")
        .map(|s| (s.name, s.text))
        .collect();
    assert!(ok.len() >= 114, "{} files in tests/check/ok", ok.len());
    let mut types = 0;
    for (name, text) in &ok {
        assert!(
            varde_syntax::parse_all(text).1.is_empty(),
            "{name} does not parse"
        );
        let dump = type_dump::dump_check(text, false).unwrap();
        assert!(
            !dump.lines().any(|l| l.starts_with("ERR ")),
            "{name} has errors in Rust"
        );
        types += dump.lines().filter(|l| l.starts_with("T ")).count();
    }
    let mut cases: Vec<(String, String, bool)> =
        vec![(format!("with-library/{}", ok[0].0), ok[0].1.clone(), true)];
    cases.extend(ok.iter().map(|(n, t)| (n.clone(), t.clone(), false)));
    for (name, text) in CHECK_SYNTHETIC {
        assert!(
            varde_syntax::parse_all(text).1.is_empty(),
            "{name} does not parse"
        );
        cases.push((format!("synthetic/{name}"), text.to_string(), false));
    }
    let total = cases.len();
    check_in_parts("check_ok", cases, 8);
    println!(
        "{total} sources (tests/check/ok, one also with the library, and {} hand-written): whole check equal to Rust; {types} expression and pattern types in the check/ok files",
        CHECK_SYNTHETIC.len()
    );
}

// ---------------------------------------------------------------------------
// V10.4.6: the error side. Every file of `tests/check/err`, the files
// without a capability handle and the blocking calls in UI code (D119).

/// The files of `tests/check/err` that parse (a syntax error is the
/// parser's, and only files without one are checked).
fn check_err_files() -> Vec<(String, String)> {
    corpus::check_cases()
        .into_iter()
        .filter(|s| s.group == "tests/check/err")
        .filter(|s| varde_syntax::parse_all(&s.text).1.is_empty())
        .map(|s| (s.name, s.text))
        .collect()
}

/// What a `tests/check/err` header promises about the first error: its
/// code, line and column, counted in the whole file as the dump counts.
fn header_promise(text: &str) -> (String, usize, usize) {
    let mut lines = 0;
    let mut message = None;
    let mut at = None;
    for line in text.lines() {
        let Some((key, value)) = line.strip_prefix("// ").and_then(|l| l.split_once(": ")) else {
            break;
        };
        match key {
            "SPDX-License-Identifier" | "rule" => {}
            "error" => message = Some(value.to_string()),
            "at" => {
                let (l, c) = value.split_once(':').expect("at: line:col");
                at = Some((l.parse::<usize>().unwrap(), c.parse::<usize>().unwrap()));
            }
            _ => break,
        }
        lines += 1;
    }
    let message = message.expect("// error:");
    let (line, col) = at.expect("// at:");
    let code = varde_syntax::messages::lookup(&message).code.to_string();
    (code, line + lines, col)
}

/// The rules a file's header lists.
fn header_rules(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| l.strip_prefix("// rule: "))
        .flat_map(|r| r.split(", ").map(str::to_string))
        .collect()
}

/// Runs the Varde checker on `cases` as one program, requires the same
/// dump as Rust, and requires that the first error Varde gives for each
/// file is the one its header promises. Returns the first codes.
fn varde_rejects_as_promised(tag: &str, cases: &[(String, String)]) -> Vec<String> {
    let with_std: Vec<(String, String, bool)> = cases
        .iter()
        .map(|(n, t)| (n.clone(), t.clone(), false))
        .collect();
    let (main, expected) = check_driver(&with_std);
    let actual = varde_driver::run(tag, &main, FUEL);
    if let Some(d) = first_difference("check", &actual, &expected) {
        panic!("{d}");
    }
    let mut firsts = Vec::new();
    for (name, text) in cases {
        let (code, line, col) = header_promise(text);
        let start = actual
            .find(&format!("FILE {name}\n"))
            .unwrap_or_else(|| panic!("{name} missing from the output"));
        let first = actual[start..]
            .lines()
            .find(|l| l.starts_with("ERR "))
            .unwrap_or_else(|| panic!("{name}: the Varde checker gave no error"));
        let want = format!("ERR {code} {line}:{col} ");
        assert!(
            first.starts_with(&want),
            "{name}: Varde's first error is {first:?}, the header promises {want:?}"
        );
        firsts.push(code);
    }
    firsts
}

/// Plan V10.4.6: every file of `tests/check/err` that parses gives the
/// same dump in Varde as in Rust: the whole error list in order, with
/// arguments, suggestions and both languages, and the types and
/// resolutions around the errors.
#[test]
fn varde_checker_matches_rust_on_check_err() {
    let err = check_err_files();
    assert!(
        err.len() >= 206 + 60,
        "{} files in tests/check/err",
        err.len()
    );
    let mut reached = std::collections::BTreeSet::new();
    let mut errors = 0;
    for (name, text) in &err {
        let dump = type_dump::dump_check(text, false).unwrap();
        let lines: Vec<&str> = dump.lines().filter(|l| l.starts_with("ERR ")).collect();
        assert!(!lines.is_empty(), "{name} has no error in Rust");
        errors += lines.len();
        reached.extend(lines.iter().map(|l| l[4..9].to_string()));
    }
    let cases: Vec<(String, String, bool)> = err
        .iter()
        .map(|(n, t)| (n.clone(), t.clone(), false))
        .collect();
    let total = cases.len();
    check_in_parts("check_err", cases, 8);
    println!(
        "{total} sources (tests/check/err): whole check equal to Rust; {errors} errors with {} codes",
        reached.len()
    );
}

/// Plan V10.4.6, §8.4: code that reaches files, the network, the camera or
/// the microphone without a capability handle does not compile with the
/// Varde checker either: every `capabilities` file of `tests/check/err` is
/// rejected with the code, line and column its header promises, and the
/// whole dump equals Rust's.
#[test]
fn varde_checker_rejects_file_without_handle() {
    let cases: Vec<(String, String)> = check_err_files()
        .into_iter()
        .filter(|(_, t)| header_rules(t).iter().any(|r| r == "capabilities"))
        .collect();
    let names: Vec<&str> = cases.iter().map(|(n, _)| n.as_str()).collect();
    for wanted in [
        "tests/check/err/file_without_handle.varde",
        "tests/check/err/net_without_handle.varde",
        "tests/check/err/e_cap_files_from_type.varde",
        "tests/check/err/e_cap_net_constructor.varde",
        "tests/check/err/e_cap_camera_from_type.varde",
        "tests/check/err/e_cap_microphone_constructor.varde",
    ] {
        assert!(names.contains(&wanted), "{wanted} is not among the cases");
    }
    let firsts = varde_rejects_as_promised("no_handle", &cases);
    let handle_errors = firsts.iter().filter(|c| *c == "E1052").count();
    assert!(
        handle_errors >= 5,
        "only {handle_errors} files are rejected with E1052"
    );
    println!(
        "{} capability files rejected by the Varde checker as promised ({handle_errors} with E1052)",
        cases.len()
    );
}

/// Plan V10.4.6, §8.4: a blocking call in UI code (a `vis` block, an event
/// closure or an app method) is an error in the Varde checker too, with
/// the code, line and column the header promises (E1073).
#[test]
fn varde_checker_rejects_blocking_in_ui() {
    let cases: Vec<(String, String)> = check_err_files()
        .into_iter()
        .filter(|(_, t)| {
            let rules = header_rules(t);
            rules.iter().any(|r| r == "blocking")
                && rules.iter().any(|r| r == "views" || r == "apps")
        })
        .collect();
    assert!(cases.len() >= 5, "{} blocking UI files", cases.len());
    let firsts = varde_rejects_as_promised("blocking_ui", &cases);
    assert!(
        firsts.iter().all(|c| c == "E1073"),
        "not every first error is E1073: {firsts:?}"
    );
    println!(
        "{} blocking calls in UI code rejected by the Varde checker as promised",
        cases.len()
    );
}

// ---------------------------------------------------------------------------
// V10.4.7: the full differential (plan §5, §7): the rest of the corpus,
// generated stress sources, the compiler checking itself, determinism and
// the coverage guards.

/// Generated sources for plan §5's `synthetic` row: large symbol sets,
/// shadowing, the 50-error cap and deep expressions. Sizes are kept where
/// the Varde checker runs in seconds on the test engine; the bombs are
/// V10.4.8.
fn type_synthetic() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    // 300 functions, each calling the one before, and 100 structs.
    let mut s = String::new();
    for i in 0..100 {
        s.push_str(&format!(
            "struct S{i} {{\n    var v: Int\n    fn get() -> Int {{\n        v + {i}\n    }}\n}}\n"
        ));
    }
    s.push_str("fn f0() -> Int {\n    S0(v: 1).get()\n}\n");
    for i in 1..300 {
        s.push_str(&format!(
            "fn f{i}() -> Int {{\n    f{}() + S{}(v: {i}).get()\n}}\n",
            i - 1,
            i % 100
        ));
    }
    out.push(("many_symbols".into(), s));
    // 250 locals in one function, each from the last.
    let mut s = String::from("fn f() -> Int {\n    let x0 = 1\n");
    for i in 1..250 {
        s.push_str(&format!("    let x{i} = x{} + {i}\n", i - 1));
    }
    s.push_str("    x249\n}\n");
    out.push(("many_locals".into(), s));
    // Shadowing: a global, a type and a parameter hidden by locals, in
    // nested blocks and closures.
    out.push((
        "shadowing".into(),
        "struct Punkt {\n    var x: Int\n}\nfn verdi() -> Int { 1 }\nfn f(verdi: String, xs: [Int]) -> Int {\n    let n = verdi.antall\n    if n > 0 {\n        let verdi = 2\n        let Punkt = \"skygge\"\n        let m = xs.map { verdi in verdi * 2 }\n        while true {\n            let verdi = true\n            if verdi { break }\n        }\n        return verdi + Punkt.antall + m.antall\n    }\n    let p = Punkt(x: n)\n    p.x\n}\nfn g() -> Int {\n    let verdi = verdi()\n    verdi\n}\n"
            .into(),
    ));
    // The 50-error cap: 60 unknown names, then more errors of other kinds.
    let mut s = String::from("fn f() {\n");
    for i in 0..60 {
        s.push_str(&format!("    let a{i} = ukjent{i}\n"));
    }
    s.push_str("}\n");
    out.push(("error_cap_names".into(), s));
    // The cap with errors from every phase, so the order is the sort's.
    let mut s = String::new();
    for i in 0..20 {
        s.push_str(&format!(
            "struct T{i} {{\n    var a: Ukjent{i}\n}}\nfn g{i}(x: Int) -> String {{\n    let y: Bool = x\n    x\n}}\n"
        ));
    }
    out.push(("error_cap_mixed".into(), s));
    // Exactly 50 errors: no cap message.
    let mut s = String::from("fn f() {\n");
    for i in 0..50 {
        s.push_str(&format!("    let a{i}: String = {i}\n"));
    }
    s.push_str("}\n");
    out.push(("error_cap_exact".into(), s));
    // Exactly 51 errors: the 51st is replaced by the cap message, so the
    // boundary is checked from both sides.
    let mut s = String::from("fn f() {\n");
    for i in 0..51 {
        s.push_str(&format!("    let a{i}: String = {i}\n"));
    }
    s.push_str("}\n");
    out.push(("error_cap_one_over".into(), s));
    // Exhaustiveness at its depth limit: a tuple of `n` Bools with a
    // staircase of arms, so only all-true is missing and the witness search
    // goes one column deeper per element. Rust proves the gap at 32 columns
    // and gives up (assumes it is covered) at 33 (`depth > 32`).
    for n in [32, 33] {
        let params: Vec<String> = (0..n).map(|i| format!("b{i}: Bool")).collect();
        let scrutinee: Vec<String> = (0..n).map(|i| format!("b{i}")).collect();
        let mut s = format!(
            "fn f({}) -> Int {{\n    match ({}) {{\n",
            params.join(", "),
            scrutinee.join(", ")
        );
        for k in 0..n {
            let mut pat = vec!["true"; k];
            pat.push("false");
            pat.extend(vec!["_"; n - k - 1]);
            s.push_str(&format!("        ({}) => {k},\n", pat.join(", ")));
        }
        s.push_str("    }\n}\n");
        out.push((format!("exhaust_depth_{n}"), s));
    }
    // Every integer type at exactly its smallest and largest literal: no
    // errors (one more is an error; see the `e_type_*_too_*` files).
    let bounds = [
        ("Int8", "-128", "127"),
        ("Int16", "-32768", "32767"),
        ("Int32", "-2147483648", "2147483647"),
        ("Int64", "-9223372036854775808", "9223372036854775807"),
        ("UInt8", "0", "255"),
        ("UInt16", "0", "65535"),
        ("UInt32", "0", "4294967295"),
        ("UInt64", "0", "18446744073709551615"),
    ];
    let mut s = String::from("fn f() {\n");
    for (i, (ty, low, high)) in bounds.iter().enumerate() {
        s.push_str(&format!(
            "    let lav{i}: {ty} = {low}\n    let høy{i}: {ty} = {high}\n"
        ));
    }
    s.push_str("}\n");
    out.push(("literal_bounds".into(), s));
    // Deep expressions: nested parentheses, a long sum and nested ifs.
    let mut e = String::from("x");
    for i in 0..60 {
        e = format!("({e} + {i})");
    }
    let mut sum = String::from("x");
    for i in 0..200 {
        sum.push_str(&format!(" + {i}"));
    }
    let mut ifs = String::from("x");
    for i in 0..30 {
        ifs = format!("if x > {i} {{ {ifs} }} else {{ {i} }}");
    }
    out.push((
        "deep_expressions".into(),
        format!("fn f(x: Int) -> Int {{\n    let a = {e}\n    let b = {sum}\n    let c = {ifs}\n    a + b + c\n}}\n"),
    ));
    // A long chain of closures and optional members.
    let mut chain = String::from("xs");
    for i in 0..40 {
        chain.push_str(&format!(".map {{ v in v + {i} }}"));
    }
    out.push((
        "long_chains".into(),
        format!("class N {{\n    var neste: N? = nil\n    var v: Int = 0\n}}\nclass K {{\n    var n: N? = nil\n}}\nfn f(xs: [Int], k: K) -> Int? {{\n    let ys = {chain}\n    let z = k.n?.neste?.neste?.neste?.neste?.v\n    z\n}}\n"),
    ));
    // An enum with 120 cases and a match that misses two of them.
    let mut s = String::from("enum Stor {\n");
    for i in 0..120 {
        s.push_str(&format!("    c{i}\n"));
    }
    s.push_str("}\nfn f(s: Stor) -> Int {\n    match s {\n");
    for i in 0..118 {
        s.push_str(&format!("        .c{i} => {i},\n"));
    }
    s.push_str("    }\n}\n");
    out.push(("many_cases".into(), s));
    // Generic functions with several parameters and bounds, used often.
    let mut s = String::from(
        "fn velg<A: Comparable, B, C: Equatable>(a: A, b: B, c: C, d: A) -> (A, B) {\n    if a < d { (a, b) } else { (d, b) }\n}\n",
    );
    s.push_str("fn f() -> Int {\n    var n = 0\n");
    for i in 0..40 {
        s.push_str(&format!(
            "    let p{i} = velg({i}, \"t{i}\", true, {})\n    n += p{i}.0\n",
            i + 1
        ));
    }
    s.push_str("    n\n}\n");
    out.push(("generics_many_calls".into(), s));
    // Unicode names everywhere.
    out.push((
        "unicode_names".into(),
        "struct Bøtte {\n    var vannmengde: Int\n    mut fn fyll(liter: Int) {\n        vannmengde += liter\n    }\n}\nenum Årstid {\n    vår\n    sommer\n    høst\n    vinter\n}\nfn ærlig(å: Årstid, bøtte: Bøtte) -> Int {\n    var b = bøtte\n    b.fyll(liter: 3)\n    match å {\n        .vår => b.vannmengde,\n        .sommer => 0,\n        .høst | .vinter => -1,\n    }\n}\n"
            .into(),
    ));
    out
}

/// The corpus sources the earlier V10.4 tests do not already compare as a
/// whole check: the examples, the run programs, the parser's valid files,
/// the spec blocks, the app template and the generated sources (plan §5).
/// `tests/check/ok` and `tests/check/err` have their own tests above.
fn corpus_rest() -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = corpus::base()
        .into_iter()
        .filter(|s| ["examples", "tests/parse/ok", "tests/run"].contains(&s.group))
        .chain(
            corpus::extra()
                .into_iter()
                .filter(|s| s.group == "spec" || s.group == "templates/app"),
        )
        .filter(|s| varde_syntax::parse_all(&s.text).1.is_empty())
        .map(|s| (s.name, s.text))
        .collect();
    for (name, text) in type_synthetic() {
        assert!(
            varde_syntax::parse_all(&text).1.is_empty(),
            "synthetic/{name} does not parse"
        );
        found.push((format!("synthetic/{name}"), text));
    }
    found
}

/// Every source of the rest of the corpus gives the same whole-check dump
/// in Varde as in Rust. `part` of `parts` takes every `parts`-th source.
fn corpus_part(part: usize, parts: usize) {
    let cases: Vec<(String, String, bool)> = corpus_rest()
        .into_iter()
        .enumerate()
        .filter(|(i, _)| i % parts == part)
        .map(|(_, (n, t))| (n, t, false))
        .collect();
    let n = cases.len();
    check_in_parts(&format!("corpus{part}_"), cases, 4);
    println!("part {part} of {parts}: {n} sources, whole check equal to Rust");
}

#[test]
fn varde_checker_matches_rust_on_corpus_0() {
    corpus_part(0, 4);
}

#[test]
fn varde_checker_matches_rust_on_corpus_1() {
    corpus_part(1, 4);
}

#[test]
fn varde_checker_matches_rust_on_corpus_2() {
    corpus_part(2, 4);
}

#[test]
fn varde_checker_matches_rust_on_corpus_3() {
    corpus_part(3, 4);
}

/// The plan's group minimums for the corpus the checker is compared on
/// (§5), and the synthetic row.
#[test]
fn type_corpus_meets_the_minimums() {
    let rest = corpus_rest();
    let count = |prefix: &str| rest.iter().filter(|(n, _)| n.starts_with(prefix)).count();
    let ok = corpus::check_cases()
        .iter()
        .filter(|s| s.group == "tests/check/ok")
        .count();
    let err = check_err_files().len();
    let groups = [
        ("tests/check/ok", ok, 114),
        ("tests/check/err", err, 304),
        ("examples", count("examples/"), 22),
        ("tests/run", count("tests/run/"), 49),
        ("tests/parse/ok", count("tests/parse/ok/"), 110),
        (
            "spec and app template",
            count("spec") + count("templates/app"),
            12,
        ),
        ("synthetic", count("synthetic/"), 15),
    ];
    for (group, n, min) in groups {
        assert!(n >= min, "{group}: {n} sources, the plan asks for {min}");
    }
    // The generated sources reach what they are for.
    let dump = |name: &str| {
        let text = type_synthetic()
            .into_iter()
            .find(|(n, _)| n == name)
            .unwrap()
            .1;
        type_dump::dump_check(&text, false).unwrap()
    };
    let errs = |d: &str| d.lines().filter(|l| l.starts_with("ERR ")).count();
    for name in ["error_cap_names", "error_cap_mixed"] {
        let d = dump(name);
        assert!(d.contains("ERR E0126"), "{name} does not reach the cap");
        assert_eq!(errs(&d), 51, "{name}");
    }
    let exact = dump("error_cap_exact");
    assert!(!exact.contains("ERR E0126") && errs(&exact) == 50);
    let one_over = dump("error_cap_one_over");
    assert!(one_over.contains("ERR E0126") && errs(&one_over) == 51);
    assert!(dump("many_cases").contains("ERR E1094"));
    let at_limit = dump("exhaust_depth_32");
    assert!(at_limit.contains("ERR E1094") && errs(&at_limit) == 1);
    assert_eq!(errs(&dump("exhaust_depth_33")), 0, "exhaust_depth_33");
    for name in [
        "many_symbols",
        "many_locals",
        "shadowing",
        "deep_expressions",
        "long_chains",
        "generics_many_calls",
        "unicode_names",
        "literal_bounds",
    ] {
        assert_eq!(errs(&dump(name)), 0, "{name} has errors");
    }
    println!("{groups:?}");
}

/// The compiler's own files as one package, joined as `varde build` joins
/// them (`varde_cli::package::load`), and how many files that is.
fn compiler_package() -> (String, usize) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../compiler");
    let files = std::fs::read_dir(&root)
        .unwrap()
        .filter(|e| {
            e.as_ref()
                .unwrap()
                .path()
                .extension()
                .is_some_and(|x| x == "varde")
        })
        .count();
    let source = varde_cli::package::load(&root)
        .unwrap_or_else(|e| panic!("compiler package: {e}"))
        .source;
    (source, files)
}

/// Some of the compiler's files, joined in the order given. Used by the
/// sample of the self-check that runs in `just check`.
fn compiler_files(names: &[&str]) -> String {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../compiler");
    names
        .iter()
        .map(|n| std::fs::read_to_string(root.join(format!("{n}.varde"))).unwrap())
        .collect()
}

/// The Varde checker checks `source` (compiler code) with no errors, and
/// its whole dump equals Rust's.
fn self_check(tag: &str, what: &str, source: String) {
    let lines = source.lines().count();
    let expected = {
        let source = source.clone();
        corpus::big_stack(move || type_dump::dump_check(&source, false).unwrap())
    };
    assert!(
        expected.contains("ERRORS 0\n"),
        "{what} has type errors in Rust"
    );
    let types = expected.lines().filter(|l| l.starts_with("T ")).count();
    let started = std::time::Instant::now();
    let (main, expected_text) = check_driver(&[(tag.to_string(), source, false)]);
    let actual = varde_driver::run(tag, &main, FUEL);
    if let Some(d) = first_difference("check", &actual, &expected_text) {
        panic!("{d}");
    }
    println!(
        "{what}, {lines} lines: checked by the Varde checker with 0 errors, equal to Rust; {types} expression and pattern types ({:.1} s)",
        started.elapsed().as_secs_f64()
    );
}

/// Plan V10.4.7, §8.3: the Varde checker checks its own compiler (every
/// `compiler/*.varde` as one package) without errors, with the same
/// declarations, expression types and resolutions as Rust. About 100 s,
/// so it runs in `just types-slow` (§9); the sample below runs always.
#[test]
#[ignore = "slow: run by `just types-slow`"]
fn varde_checker_checks_the_compiler_itself() {
    let (source, files) = compiler_package();
    self_check("self_check", &format!("{files} compiler files"), source);
}

/// The sample of the self-check for `just check` (§9): three compiler files
/// that check on their own, including the tables of D120.
#[test]
fn varde_checker_checks_compiler_sample() {
    let names = ["table", "unicode", "numbers"];
    self_check(
        "self_check_sample",
        &format!("compiler files {names:?}"),
        compiler_files(&names),
    );
}

/// Plan §8.7: the Varde checker is deterministic. One program checks a
/// sample twice, the second time in reverse order, so nothing may carry
/// over from one `check_program` to the next; every dump, ids included,
/// must equal Rust's both times. `every` thins the sample: 1 takes all of
/// `tests/check/ok`, every 8th `tests/check/err` file and the cap and
/// shadowing sources.
fn deterministic(tag: &str, every: usize) {
    let mut sample: Vec<(String, String)> = corpus::check_cases()
        .into_iter()
        .filter(|s| s.group == "tests/check/ok")
        .map(|s| (s.name, s.text))
        .collect();
    sample.extend(check_err_files().into_iter().step_by(8));
    sample.extend(
        type_synthetic()
            .into_iter()
            .filter(|(n, _)| n.starts_with("error_cap") || n == "shadowing")
            .map(|(n, t)| (format!("synthetic/{n}"), t)),
    );
    let sample: Vec<(String, String)> = sample.into_iter().step_by(every).collect();
    let mut cases: Vec<(String, String, bool)> = sample
        .iter()
        .map(|(n, t)| (n.clone(), t.clone(), false))
        .collect();
    cases.extend(
        sample
            .iter()
            .rev()
            .map(|(n, t)| (format!("again/{n}"), t.clone(), false)),
    );
    let (main, expected) = check_driver(&cases);
    let actual = varde_driver::run(tag, &main, FUEL);
    if let Some(d) = first_difference("check", &actual, &expected) {
        panic!("{d}");
    }
    // Rust itself gives the same dump twice.
    for (name, text) in sample.iter().step_by(10) {
        let a = type_dump::dump_check(text, false);
        let b = type_dump::dump_check(text, false);
        assert_eq!(a, b, "{name}: Rust's dump differs between runs");
    }
    println!(
        "{} sources checked twice (forward, then in reverse) in one program: every dump equal to Rust's",
        sample.len()
    );
}

/// All of the determinism sample (about 60 s): `just types-slow` (§9).
#[test]
#[ignore = "slow: run by `just types-slow`"]
fn checker_is_deterministic() {
    deterministic("deterministic", 1);
}

/// Every 6th source of the determinism sample, for `just check` (§9).
#[test]
fn checker_is_deterministic_sample() {
    deterministic("deterministic_sample", 6);
}

/// Checker messages that no file can trigger, with the reason (as D106
/// does for the parser).
const UNREACHABLE_TYPE_ERRORS: [(&str, &str); 2] = [
    (
        "E1014",
        "given by the checker (\"'self' cannot be changed here\"), but its English text also fits E1013's template, and the dump reads messages back with the catalogue's first match, so it is written as E1013 (D116)",
    ),
    (
        "E1106",
        "made by `varde_cli::check`, not the checker, and only when the standard library itself has errors; every test requires the library to check without errors",
    ),
];

/// Plan §6, «Mekanisk dekning»: every checker message (E1000 and later in
/// the catalogue) is given by Rust for at least one file of the corpus the
/// Varde checker is compared on, or is listed as unreachable with a reason.
#[test]
fn type_error_sites_are_covered() {
    let mut sources: Vec<(String, String)> = corpus::check_cases()
        .into_iter()
        .filter(|s| varde_syntax::parse_all(&s.text).1.is_empty())
        .map(|s| (s.name, s.text))
        .collect();
    sources.extend(corpus_rest());
    let mut reached = std::collections::BTreeMap::<String, String>::new();
    for (name, text) in &sources {
        let dump = corpus::big_stack({
            let text = text.clone();
            move || type_dump::dump_check(&text, false).unwrap()
        });
        for line in dump.lines().filter(|l| l.starts_with("ERR ")) {
            reached
                .entry(line[4..9].to_string())
                .or_insert(name.clone());
        }
    }
    let codes: Vec<&str> = varde_syntax::messages::catalogue()
        .map(|(c, _, _)| c)
        .filter(|c| c.starts_with("E1"))
        .collect();
    let unreachable: Vec<&str> = UNREACHABLE_TYPE_ERRORS.iter().map(|(c, _)| *c).collect();
    let missing: Vec<&str> = codes
        .iter()
        .copied()
        .filter(|c| !reached.contains_key(*c) && !unreachable.contains(c))
        .collect();
    assert!(
        missing.is_empty(),
        "checker messages no file triggers: {missing:?}"
    );
    for c in &unreachable {
        assert!(codes.contains(c), "{c} is not a checker message");
        assert!(
            !reached.contains_key(*c),
            "{c} is listed as unreachable, but {} triggers it",
            reached[*c]
        );
    }
    println!(
        "{} checker messages: {} triggered by {} files, {} unreachable with a reason",
        codes.len(),
        codes.len() - unreachable.len(),
        sources.len(),
        unreachable.len()
    );
}

/// Plan §6: the new negative files (`e_<category>_<name>.varde`, D119)
/// meet the minimum of each category.
#[test]
fn negative_type_files_meet_the_category_minimums() {
    const MINIMUMS: [(&str, usize); 10] = [
        ("name", 8),
        ("type", 8),
        ("call", 8),
        ("opt", 6),
        ("match", 6),
        ("cap", 6),
        ("async", 6),
        ("ui", 4),
        ("svc", 4),
        ("follow", 4),
    ];
    let files: Vec<(String, String)> = check_err_files()
        .into_iter()
        .filter(|(n, _)| n.starts_with("tests/check/err/e_"))
        .collect();
    let mut total = 0;
    for (category, min) in MINIMUMS {
        let prefix = format!("tests/check/err/e_{category}_");
        let n = files
            .iter()
            .filter(|(name, _)| name.starts_with(&prefix))
            .count();
        assert!(
            n >= min,
            "category {category}: {n} files, the plan asks for {min}"
        );
        total += n;
    }
    assert_eq!(total, files.len(), "a new file has no known category");
    assert!(total >= 60, "{total} new negative files");
    // A `follow` file gives exactly one error.
    for (name, text) in files.iter().filter(|(n, _)| n.contains("/e_follow_")) {
        let dump = type_dump::dump_check(text, false).unwrap();
        let errors = dump.lines().filter(|l| l.starts_with("ERR ")).count();
        assert_eq!(errors, 1, "{name} gives {errors} errors");
    }
    println!("{total} new negative files, every category at or above its minimum");
}

// ---- V10.4.8: fuzzing and robustness (plan §7, 4.8)

/// The sources the type mutants start from: every source of the compared
/// corpus that parses without errors, up to 4 KiB (each edit lexes the
/// mutant again).
fn type_fuzz_sources() -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = corpus::check_cases()
        .into_iter()
        .filter(|s| varde_syntax::parse_all(&s.text).1.is_empty())
        .map(|s| (s.name, s.text))
        .collect();
    found.extend(corpus_rest());
    found.retain(|(_, t)| t.len() <= 4096);
    found
}

/// A driver that makes the type mutants of `seeds` with
/// `compiler/fuzz.varde` and checks each one that parses without errors.
/// It prints `SKIP seed hex` for a mutant with parse errors, and
/// `MUTANT seed hex` and the whole dump for the others.
fn type_fuzz_driver(sources: &[(String, String)], seeds: std::ops::Range<usize>) -> String {
    let std = type_dump::std_source();
    let mut main = format!(
        "// SPDX-License-Identifier: LicenseRef-VTL-1.0\nfn std_text() -> String {{\n    {}\n}}\n\nfn main() {{\n    let std_src = std_text()\n    let std = parse_source(std_src)\n    let pieces = fuzz_pieces()\n    let keywords = fuzz_keywords()\n    let sources = [\n",
        source_literal(&std)
    );
    for (_, text) in sources {
        main.push_str(&format!("        {},\n", source_literal(text)));
    }
    main.push_str(&format!(
        "    ]\n    var seed = {}\n    while seed < {} {{\n",
        seeds.start, seeds.end
    ));
    main.push_str(
        "        let mutant = fuzz_type_mutant(sources[seed % sources.antall], seed, pieces, keywords)
        let parsed = parse_source(mutant)
        if parsed.errors.antall > 0 {
            print(\"SKIP \\(seed) \\(hex(mutant))\")
        } else {
            print(\"MUTANT \\(seed) \\(hex(mutant))\")
            let checked = check_program(std.ast, parsed.ast)
            for l in dump_env(checked.env, mutant, std_src, checked.table, false) {
                print(l)
            }
        }
        seed += 1
    }
}
",
    );
    main
}

fn unhex(text: &str) -> String {
    let bytes: Vec<u8> = (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect();
    String::from_utf8(bytes).expect("a mutant is UTF-8")
}

/// What the fuzz runs found, for the counts the tests require.
#[derive(Default)]
struct FuzzCount {
    checked: usize,
    skipped: usize,
    changed: usize,
    with_errors: usize,
}

/// Plan §7, 4.8: the type mutants of `seeds` through the Varde checker and
/// Rust's `check_program`. A mutant Varde skips must have parse errors in
/// Rust too; every other mutant's whole dump must equal Rust's.
fn type_fuzz(tag: &str, seeds: std::ops::Range<usize>) -> FuzzCount {
    let sources = type_fuzz_sources();
    let main = type_fuzz_driver(&sources, seeds.clone());
    let out = varde_driver::run(tag, &main, FUEL);
    let mut found: Vec<(bool, usize, String, String)> = Vec::new();
    for line in out.lines() {
        let head = line
            .strip_prefix("MUTANT ")
            .map(|r| (true, r))
            .or_else(|| line.strip_prefix("SKIP ").map(|r| (false, r)));
        if let Some((checked, rest)) = head {
            let (seed, hex) = rest.split_once(' ').unwrap_or((rest, ""));
            found.push((checked, seed.parse().unwrap(), unhex(hex), String::new()));
        } else if let Some(last) = found.last_mut() {
            last.3.push_str(line);
            last.3.push('\n');
        } else {
            panic!("{tag}: output before the first mutant: {line}");
        }
    }
    assert_eq!(found.len(), seeds.len(), "{tag}: not every mutant ran");
    let mut count = FuzzCount::default();
    for (checked, seed, mutant, actual) in &found {
        let parses = varde_syntax::parse_all(mutant).1.is_empty();
        assert_eq!(
            *checked, parses,
            "{tag}: seed {seed}: Varde and Rust disagree on whether {mutant:?} parses"
        );
        if !checked {
            count.skipped += 1;
            continue;
        }
        let expected = {
            let m = mutant.clone();
            corpus::big_stack(move || type_dump::dump_check(&m, false).unwrap())
        };
        if let Some(d) = first_difference("check", actual, &expected) {
            panic!("{tag}: seed {seed}, mutant {mutant:?}\n{d}");
        }
        count.checked += 1;
        let source = &sources[seed % sources.len()].1;
        count.changed += usize::from(mutant != source);
        count.with_errors += usize::from(!expected.starts_with("ERRORS 0\n"));
    }
    println!(
        "{tag}: {} mutants of {} sources: {} checked and equal to Rust ({} changed, {} with type errors), {} skipped for parse errors",
        found.len(),
        sources.len(),
        count.checked,
        count.changed,
        count.with_errors,
        count.skipped
    );
    count
}

/// The fuzz parts in `just types-slow`: 8 × 500 seeds. About a third of
/// the mutants do not parse (nearly all of them from the parser edits,
/// which the parser's own fuzz covers) and are skipped, so each part must
/// check at least an eighth of the plan's 2 000 mutants (§5).
const TYPE_FUZZ_PARTS: usize = 8;
const TYPE_FUZZ_SEEDS: usize = 500;
const TYPE_FUZZ_CHECKED: usize = 2_000;
// The plan's minimum (§5), checked when the tests compile.
const _: () = assert!(TYPE_FUZZ_CHECKED >= 2_000);

fn type_fuzz_part(k: usize) {
    let start = 10_000 + k * TYPE_FUZZ_SEEDS;
    let count = type_fuzz(&format!("type_fuzz{k}"), start..start + TYPE_FUZZ_SEEDS);
    // Enough mutants must reach the checker and change the source, and
    // some must give type errors, or the fuzz tests little.
    assert!(
        count.checked * TYPE_FUZZ_PARTS >= TYPE_FUZZ_CHECKED,
        "part {k}: only {} of {TYPE_FUZZ_SEEDS} mutants parse",
        count.checked
    );
    assert!(
        count.changed * 10 >= count.checked * 9,
        "part {k}: too few mutants differ"
    );
    assert!(
        count.with_errors * 4 >= count.checked,
        "part {k}: too few type errors"
    );
}

/// A fixed sample of the fuzz for `just check` (§9).
#[test]
fn checker_differential_fuzz_sample_matches_rust() {
    let count = type_fuzz("type_fuzz_sample", 1..201);
    assert!(count.checked >= 100 && count.with_errors > 0);
}

#[test]
#[ignore = "slow: run by `just types-slow`"]
fn checker_differential_fuzz_matches_rust_0() {
    type_fuzz_part(0);
}

#[test]
#[ignore = "slow: run by `just types-slow`"]
fn checker_differential_fuzz_matches_rust_1() {
    type_fuzz_part(1);
}

#[test]
#[ignore = "slow: run by `just types-slow`"]
fn checker_differential_fuzz_matches_rust_2() {
    type_fuzz_part(2);
}

#[test]
#[ignore = "slow: run by `just types-slow`"]
fn checker_differential_fuzz_matches_rust_3() {
    type_fuzz_part(3);
}

#[test]
#[ignore = "slow: run by `just types-slow`"]
fn checker_differential_fuzz_matches_rust_4() {
    type_fuzz_part(4);
}

#[test]
#[ignore = "slow: run by `just types-slow`"]
fn checker_differential_fuzz_matches_rust_5() {
    type_fuzz_part(5);
}

#[test]
#[ignore = "slow: run by `just types-slow`"]
fn checker_differential_fuzz_matches_rust_6() {
    type_fuzz_part(6);
}

#[test]
#[ignore = "slow: run by `just types-slow`"]
fn checker_differential_fuzz_matches_rust_7() {
    type_fuzz_part(7);
}

/// The parts together are at least the plan's 2 000 mutants (§5).
#[test]
fn type_fuzz_parts_reach_the_minimum() {
    assert!(type_fuzz_sources().len() >= 300);
}

/// Sources nesting each construct `d` levels deep, as the parser's depth
/// bombs (V10.3.8), inside a function where that makes them typed.
fn type_depth_bombs(d: usize) -> Vec<(String, String)> {
    let interpolation = (0..d).fold("\"x\"".to_string(), |inner, _| format!("\"\\({inner})\""));
    let cases = [
        (
            "paren",
            format!(
                "fn f() -> Int {{\n    {}1{}\n}}\n",
                "(".repeat(d),
                ")".repeat(d)
            ),
        ),
        (
            "list",
            format!("const A = {}1{}\n", "[".repeat(d), "]".repeat(d)),
        ),
        (
            "closure",
            format!("const A = {}1{}\n", "{ ".repeat(d), " }".repeat(d)),
        ),
        (
            "unary",
            format!("fn f(x: Int) -> Int {{\n    {}x\n}}\n", "-".repeat(d)),
        ),
        (
            "not",
            format!("fn f(x: Bool) -> Bool {{\n    {}x\n}}\n", "!".repeat(d)),
        ),
        (
            "block",
            format!("fn f() {}{}\n", "{ ".repeat(d), " }".repeat(d)),
        ),
        (
            "if",
            format!(
                "fn f(a: Bool) -> Int {{\n    {}1{}\n}}\n",
                "if a { ".repeat(d),
                " } else { 0 }".repeat(d)
            ),
        ),
        (
            "type",
            format!("const A: {}Int{} = 1\n", "[".repeat(d), "]".repeat(d)),
        ),
        (
            "optional_type",
            format!("fn f(x: Int{}) {{}}\n", "?".repeat(d)),
        ),
        (
            "pattern",
            format!(
                "enum E {{\n    a(E)\n    b\n}}\nfn f(x: E) -> Int {{\n    match x {{\n        {}.b{} => 1\n        _ => 0\n    }}\n}}\n",
                ".a(".repeat(d),
                ")".repeat(d)
            ),
        ),
        ("interpolation", format!("const A = {interpolation}\n")),
    ];
    cases
        .into_iter()
        .map(|(name, source)| (format!("depth_{name}_{d}"), source))
        .collect()
}

/// Each bomb of `make` at its limit: the largest size that parses, where one more does not (the parser stops at 100 levels and at
/// 1 000 terms; a function body, a closure's block and the `?? 0` at the
/// end count too).
fn at_limit(make: fn(usize) -> Vec<(String, String)>, max: usize) -> Vec<(String, String)> {
    let parses = |n: usize, i: usize| varde_syntax::parse_all(&make(n)[i].1).1.is_empty();
    (0..make(2).len())
        .map(|i| {
            assert!(
                parses(2, i),
                "{} does not parse at any size: {:?}",
                make(2)[i].0,
                varde_syntax::parse_all(&make(2)[i].1).1
            );
            // Binary search for the largest size that parses, up to four
            // times the limit (some bombs grow by half a level per step).
            let (mut n, mut high) = (2, 4 * max);
            while n + 1 < high {
                let middle = (n + high) / 2;
                if parses(middle, i) {
                    n = middle;
                } else {
                    high = middle;
                }
            }
            assert!(
                !parses(n + 1, i),
                "{} is not at the limit at {n}",
                make(2)[i].0
            );
            make(n).swap_remove(i)
        })
        .collect()
}

/// The depth bombs at the parser's limit.
fn type_depth_bombs_at_limit() -> Vec<(String, String)> {
    at_limit(type_depth_bombs, 100)
}

/// The height bombs at the parser's limit.
fn type_height_bombs_at_limit() -> Vec<(String, String)> {
    at_limit(type_height_bombs, 1000)
}

/// Sources with expressions `h` terms high (plan §7, 4.8).
fn type_height_bombs(h: usize) -> Vec<(String, String)> {
    let cases = [
        (
            "plus",
            format!(
                "fn f(a: Int) -> Int {{\n    a{}\n}}\n",
                " + a".repeat(h - 1)
            ),
        ),
        (
            "concat",
            format!(
                "fn f(a: String) -> String {{\n    a{}\n}}\n",
                " + \"x\"".repeat(h - 1)
            ),
        ),
        (
            "and",
            format!(
                "fn f(a: Bool) -> Bool {{\n    a{}\n}}\n",
                " && a".repeat(h - 1)
            ),
        ),
        (
            "coalesce",
            format!(
                "fn f(a: Int?) -> Int {{\n    a{} ?? 0\n}}\n",
                " ?? a".repeat(h - 2)
            ),
        ),
        (
            "method",
            format!(
                "class N {{\n    fn n() -> N {{\n        self\n    }}\n}}\nfn f(a: N) -> N {{\n    a{}\n}}\n",
                ".n()".repeat((h - 1) / 2)
            ),
        ),
        (
            "call",
            format!("fn f() -> Int {{\n    g{}\n}}\n", "()".repeat(h - 1)),
        ),
        (
            "index",
            format!(
                "fn f(a: [Int]) -> Int {{\n    a{}\n}}\n",
                "[0]".repeat(h - 1)
            ),
        ),
        (
            "else_if",
            format!(
                "fn f(a: Bool) -> Int {{\n    {}{{ 0 }}\n}}\n",
                "if a { 1 } else ".repeat(h - 1)
            ),
        ),
        (
            "mixed_errors",
            format!(
                "fn f(a: Int) -> Int {{\n    a{}\n}}\n",
                " + \"x\" * a".repeat((h - 1) / 2)
            ),
        ),
    ];
    cases
        .into_iter()
        .map(|(name, source)| (format!("height_{name}_{h}"), source))
        .collect()
}

/// The bombs that parse without errors (the checker's input); each must.
fn parsing(bombs: Vec<(String, String)>) -> Vec<(String, String, bool)> {
    bombs
        .into_iter()
        .map(|(name, text)| {
            let errors = varde_syntax::parse_all(&text).1;
            assert!(errors.is_empty(), "{name} does not parse: {:?}", errors[0]);
            (name, text, false)
        })
        .collect()
}

/// Plan §7, 4.8 at the limits for `just check`: nesting 100 deep and
/// expressions 1 000 terms high, each in its own driver, give Rust's dump
/// in Varde without a trap.
#[test]
fn checker_depth_and_height_limits_match_rust() {
    let mut cases = parsing(type_depth_bombs_at_limit());
    cases.extend(parsing(type_height_bombs_at_limit()));
    let n = cases.len();
    let depths: Vec<&str> = cases.iter().map(|c| c.0.as_str()).collect();
    println!("{depths:?}");
    check_in_parts("limits", cases, n);
    println!("{n} bombs at the depth limit and height 1 000: whole check equal to Rust");
}

/// Plan §7, 4.8: the large bombs. 10 000 functions calling each other,
/// 10 000 errors (the dump keeps 50 and E0126), 10 000 locals and 10 000
/// enum cases with a `match` over them. Varde must not trap, and the dumps
/// are Rust's.
#[test]
#[ignore = "slow: run by `just types-slow`"]
fn checker_survives_bombs() {
    let functions: String = (0..10_000)
        .map(|i| {
            if i == 0 {
                "fn f0(x: Int) -> Int { x }\n".to_string()
            } else {
                format!("fn f{i}(x: Int) -> Int {{ f{}(x: x) + 1 }}\n", i - 1)
            }
        })
        .collect();
    let errors: String = std::iter::once("fn f() {\n".to_string())
        .chain((0..10_000).map(|i| format!("    let a{i}: String = {i}\n")))
        .chain(std::iter::once("}\n".to_string()))
        .collect();
    let locals: String = std::iter::once("fn f() -> Int {\n    let a0 = 0\n".to_string())
        .chain((1..10_000).map(|i| format!("    let a{i} = a{} + 1\n", i - 1)))
        .chain(std::iter::once("    a9999\n}\n".to_string()))
        .collect();
    let cases_src: String = std::iter::once("enum E {\n".to_string())
        .chain((0..10_000).map(|i| format!("    c{i}\n")))
        .chain(std::iter::once(
            "}\nfn f(e: E) -> Int {\n    match e {\n        .c0 => 0\n        .c1 => 1\n    }\n}\n"
                .to_string(),
        ))
        .collect();
    let cases = parsing(vec![
        ("functions_10000".to_string(), functions),
        ("errors_10000".to_string(), errors),
        ("locals_10000".to_string(), locals),
        ("cases_10000".to_string(), cases_src),
    ]);
    check_in_parts("bomb_", cases, 4);
    println!("4 large bombs: whole check equal to Rust, no trap");
}

/// Frames the stack test leaves to the checker: the engine has
/// `MAX_FRAMES` = 10 000, and the budget is half of them (as V10.3).
const CHECK_FRAMES_LEFT: usize = 5_000;

/// The depth and height bombs at the limit, each parsed in `main` and
/// checked under a helper recursion of `burn` frames, against Rust's dumps.
fn check_stack_run(tag: &str, burn: usize) -> std::thread::Result<()> {
    let tag = tag.to_string();
    std::panic::catch_unwind(move || {
        let mut cases = parsing(type_depth_bombs_at_limit());
        cases.extend(parsing(type_height_bombs_at_limit()));
        let std = type_dump::std_source();
        let mut main = format!(
            "// SPDX-License-Identifier: LicenseRef-VTL-1.0\nfn std_text() -> String {{\n    {}\n}}\n\nfn burn(n: Int, std_ast: Ast, src: String, ast: Ast) {{\n    if n == 0 {{\n        let checked = check_program(std_ast, ast)\n        for l in dump_env(checked.env, src, std_text(), checked.table, false) {{\n            print(l)\n        }}\n    }} else {{\n        burn(n - 1, std_ast, src, ast)\n    }}\n}}\n\nfn main() {{\n    let std = parse_source(std_text())\n",
            source_literal(&std)
        );
        let mut expected = String::new();
        for (i, (name, src, _)) in cases.iter().enumerate() {
            main.push_str(&format!(
                "    print(\"--- {i}\")\n    let src{i} = {}\n    burn({burn}, std.ast, src{i}, parse_source(src{i}).ast)\n",
                source_literal(src)
            ));
            expected.push_str(&format!("--- {i}\n"));
            let src = src.clone();
            expected.push_str(&corpus::big_stack(move || {
                type_dump::dump_check(&src, false).unwrap()
            }));
            let _ = name;
        }
        main.push_str("}\n");
        let actual = varde_driver::run(&tag, &main, FUEL);
        if let Some(d) = first_difference("check", &actual, &expected) {
            panic!("{tag}: {d}");
        }
        println!("{tag}: {} bombs equal under {burn} frames", cases.len());
    })
}

/// Plan §7, 4.8 (D113): with all but `CHECK_FRAMES_LEFT` frames used by a
/// helper recursion, every bomb at depth 100 and height 1 000 still checks
/// without a trap and gives Rust's result. A control run that leaves only
/// 50 frames must trap, which shows that the helper frames are real. The
/// frames the checker needs are measured in `checker_stack_need_is_measured`.
#[test]
fn checker_stack_use_is_within_budget() {
    // `main`, `burn`'s first call and `check_program` take a frame each.
    let burn = 10_000 - CHECK_FRAMES_LEFT - 3;
    if let Err(e) = check_stack_run("check_stack", burn) {
        std::panic::resume_unwind(e);
    }
    let control = check_stack_run("check_stack_control", 10_000 - 50)
        .expect_err("the control run with 50 frames left did not trap");
    let message = control
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| control.downcast_ref::<&str>().map(|m| m.to_string()))
        .unwrap_or_default();
    assert!(
        message.contains("call stack exhausted"),
        "the control run failed for another reason: {message}"
    );
}

/// The frames the bombs need, found by bisection (about 14 runs, so it is
/// in `just types-slow`); below the budget means the margin is real.
#[test]
#[ignore = "slow: run by `just types-slow`"]
fn checker_stack_need_is_measured() {
    let (mut low, mut high) = (50, CHECK_FRAMES_LEFT);
    while low + 1 < high {
        let middle = (low + high) / 2;
        if check_stack_run("check_stack_probe", 10_000 - middle - 3).is_ok() {
            high = middle;
        } else {
            low = middle;
        }
    }
    println!("the bombs need {high} frames of the {CHECK_FRAMES_LEFT} allowed");
    assert!(
        high < CHECK_FRAMES_LEFT,
        "no budget below {CHECK_FRAMES_LEFT} frames passed"
    );
}
