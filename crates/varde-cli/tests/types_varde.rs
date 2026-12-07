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
