// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V10.5.3 (and later 5.4 and 5.5): the lowering in Varde
//! (`compiler/lower*.varde`) against Rust (`varde_ir::lower`).
//!
//! Each source goes through the Varde parser, the Varde `check_program` and
//! the Varde `lower_unit` (without the optimiser, which comes in V10.5.6).
//! The driver prints the IR dump of the result (D126) or the diagnostic.
//! Rust prints the same for `compile_module(src, false)`. A construct that
//! the Varde lowering has not been taught yet (5.4 and 5.5) makes the
//! Varde side print `UNPORTED ...` for that source; such a source is not
//! compared, only counted, and each test sets a minimum for the number of
//! sources that are compared, so a lowering that skips everything fails.

#[allow(dead_code)] // the tests use a subset of the type dumper.
#[path = "support/ast_dump.rs"]
mod ast_dump;
#[allow(dead_code)] // the tests use a subset of the corpus helpers.
#[path = "support/corpus.rs"]
mod corpus;
#[allow(dead_code)] // the tests use a subset of the IR text helpers.
#[path = "support/ir_dump.rs"]
mod ir_dump;
#[path = "support/lex_dump.rs"]
mod lex_dump;
#[allow(dead_code)] // the tests use a subset of the generator.
#[path = "support/lower_gen.rs"]
mod lower_gen;
#[allow(dead_code)] // the tests use a subset of the type dumper.
#[path = "support/type_dump.rs"]
mod type_dump;
#[path = "support/varde_driver.rs"]
mod varde_driver;

use lex_dump::source_literal;

/// Fuel for one driver run: a test budget, not a limit of the code tested.
const FUEL: u64 = 100_000_000_000;

/// Number of parallel parts per test.
const PARTS: usize = 4;

/// What Rust prints for a source: its IR dump without optimisation, or the
/// first diagnostic.
fn rust_text(src: &str) -> String {
    rust_text_with(src, false, None)
}

/// The bytes, 32 to a line with the offset in front, so a difference shows
/// where it is.
fn wasm_lines(bytes: &[u8]) -> String {
    let mut out = String::new();
    for (i, chunk) in bytes.chunks(32).enumerate() {
        out.push_str(&format!("W {:06x} ", i * 32));
        for b in chunk {
            out.push_str(&format!("{b:02x}"));
        }
        out.push('\n');
    }
    out
}

/// `rust_text`, with or without the optimiser. The optimised text also has
/// the WASM bytes of the module, so the encoder is part of the comparison.
fn rust_text_with(src: &str, optimize: bool, unit: Option<&str>) -> String {
    let src = src.to_string();
    let unit = unit.map(str::to_string);
    corpus::big_stack(move || {
        match varde_cli::compile_module_unit(&src, optimize, unit.as_deref()) {
            Ok(m) => {
                let mut text = ir_dump::dump(&m);
                if optimize {
                    text.push_str(&wasm_lines(&varde_wasmgen::emit(&m)));
                }
                text
            }
            Err(errors) => {
                let d = &errors[0];
                format!("ERROR {} {} {}\n", d.span.start, d.span.end, d.message)
            }
        }
    })
}

/// Whether the checker accepts the source (the lowering is only run on
/// checked programs).
fn checks(src: &str) -> Result<(), String> {
    let src = src.to_string();
    corpus::big_stack(move || match varde_cli::check_types(&src) {
        Ok(_) => Ok(()),
        Err(errors) => Err(errors
            .iter()
            .map(|d| format!("{}..{}: {}", d.span.start, d.span.end, d.message))
            .collect::<Vec<_>>()
            .join("; ")),
    })
}

/// A case name may end in `#Unit`: the unit of the file to lower.
fn split_unit(name: &str) -> (&str, Option<&str>) {
    match name.split_once('#') {
        Some((n, u)) => (n, Some(u)),
        None => (name, None),
    }
}

/// The driver: one function per source.
fn driver(cases: &[(String, String)], optimize: bool) -> (String, String) {
    let std = type_dump::std_source();
    let mut main = format!(
        "// SPDX-License-Identifier: LicenseRef-VTL-1.0\nfn std_text() -> String {{\n    {}\n}}\n\n",
        source_literal(&std)
    );
    if optimize {
        main.push_str("fn print_wasm(bytes: [UInt8]) {\n    var at = 0\n    while at < bytes.antall {\n        var chunk: [UInt8] = []\n        var i = at\n        while i < at + 32 && i < bytes.antall {\n            chunk.leggTil(bytes[i])\n            i += 1\n        }\n        let off = [UInt8(at / 65536), UInt8((at / 256) % 256), UInt8(at % 256)]\n        print(\"W \\(hex_text(off)) \\(hex_text(chunk))\")\n        at += 32\n    }\n}\n\n");
    }
    let flag = if optimize { "true" } else { "false" };
    let wasm = if optimize {
        "        print_wasm(encode_module(out.module))\n"
    } else {
        ""
    };
    let mut calls = String::new();
    let mut expected = String::new();
    for (i, (name, src)) in cases.iter().enumerate() {
        let (_, unit) = split_unit(name);
        let unit_arg = unit.map_or("nil".to_string(), |u| format!("\"{u}\""));
        main.push_str(&format!(
            "fn case{i}(std_ast: Ast) {{\n    print(\"FILE {name}\")\n    let parsed = parse_source({})\n    let checked = check_program(std_ast, parsed.ast)\n    let out = lower_unit(checked.env, checked.table, {flag}, {unit_arg})\n    if let e = out.error {{\n        if e.message.starterMed(NOT_PORTED) {{\n            print(\"UNPORTED \\(e.message)\")\n        }} else {{\n            print(\"ERROR \\(e.span.start) \\(e.span.end) \\(e.message)\")\n        }}\n    }} else {{\n        for l in dump_module(out.module) {{\n            print(l)\n        }}\n{wasm}    }}\n}}\n\n",
            source_literal(src)
        ));
        calls.push_str(&format!("    case{i}(std.ast)\n"));
        expected.push_str(&format!(
            "FILE {name}\n{}",
            rust_text_with(src, optimize, unit)
        ));
    }
    main.push_str("fn main() {\n    let std = parse_source(std_text())\n");
    main.push_str(&calls);
    main.push_str("}\n");
    (main, expected)
}

/// The cases of a text: the name after `FILE ` and the lines below it.
fn split_cases(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in text.lines() {
        if let Some(name) = line.strip_prefix("FILE ") {
            out.push((name.to_string(), String::new()));
        } else if let Some(last) = out.last_mut() {
            last.1.push_str(line);
            last.1.push('\n');
        }
    }
    out
}

/// The result of comparing one part: how many sources were compared, how
/// many the Varde lowering skipped, and the first difference.
struct Outcome {
    compared: usize,
    skipped: Vec<String>,
    failure: Option<String>,
}

fn compare(actual: &str, expected: &str) -> Outcome {
    let a = split_cases(actual);
    let e = split_cases(expected);
    let mut out = Outcome {
        compared: 0,
        skipped: Vec::new(),
        failure: None,
    };
    if a.len() != e.len() {
        out.failure = Some(format!(
            "the driver printed {} cases, Rust {}",
            a.len(),
            e.len()
        ));
        return out;
    }
    for ((name, got), (_, want)) in a.iter().zip(&e) {
        if got.starts_with("UNPORTED") {
            out.skipped.push(format!("{name}: {}", got.trim_end()));
            continue;
        }
        out.compared += 1;
        if got != want && out.failure.is_none() {
            let g: Vec<&str> = got.lines().collect();
            let w: Vec<&str> = want.lines().collect();
            let i = (0..g.len().max(w.len()))
                .find(|&i| g.get(i) != w.get(i))
                .unwrap_or(0);
            out.failure = Some(format!(
                "{name}: first difference at line {}\n  Varde: {}\n  Rust:  {}",
                i + 1,
                g.get(i).unwrap_or(&"<missing>"),
                w.get(i).unwrap_or(&"<missing>")
            ));
        }
    }
    out
}

/// Runs the sources in `PARTS` parallel programs. Returns how many were
/// compared and the names of the skipped ones; fails on a difference.
fn run_in_parts(tag: &str, cases: Vec<(String, String)>) -> (usize, Vec<String>) {
    run_in_parts_with(tag, cases, false)
}

/// `run_in_parts`, with or without the optimiser on both sides.
fn run_in_parts_with(
    tag: &str,
    cases: Vec<(String, String)>,
    optimize: bool,
) -> (usize, Vec<String>) {
    let chunk = cases.len().div_ceil(PARTS).max(1);
    let handles: Vec<_> = cases
        .chunks(chunk)
        .enumerate()
        .map(|(p, part)| {
            let part = part.to_vec();
            let tag = format!("{tag}{p}");
            std::thread::spawn(move || {
                let (main, expected) = driver(&part, optimize);
                let actual = varde_driver::run(&tag, &main, FUEL);
                compare(&actual, &expected)
            })
        })
        .collect();
    let mut compared = 0;
    let mut skipped = Vec::new();
    let mut failures = Vec::new();
    for h in handles {
        let o = h.join().unwrap();
        compared += o.compared;
        skipped.extend(o.skipped);
        failures.extend(o.failure);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    (compared, skipped)
}

/// Small programs that use only what V10.5.3 ports: numbers, operators,
/// `if`, loops, functions, scopes, text and `print`.
const CORE: [(&str, &str); 24] = [
    ("hello", "fn main() {\n    print(\"hello\")\n}\n"),
    ("empty", "fn main() {\n}\n"),
    (
        "int_ops",
        "fn main() {\n    let a = 7\n    let b = 3\n    print(\"\\(a + b) \\(a - b) \\(a * b) \\(a / b) \\(a % b) \\(-a)\")\n}\n",
    ),
    (
        "float_ops",
        "fn main() {\n    let x = 2.5\n    let y: Float = 4\n    print(\"\\(x + y) \\(x - y) \\(x * y) \\(x / y) \\(-x) \\(y.sqrt()) \\(x.avrundet())\")\n}\n",
    ),
    (
        "widths",
        "fn main() {\n    let a: Int8 = 100\n    let b: UInt8 = 200\n    let c: Int16 = 30000\n    let d: UInt32 = 4000000000\n    let e: Int32 = -5\n    print(\"\\(a + 27) \\(b + 55) \\(c - 1) \\(d / 2) \\(e * e) \\(e >> 1)\")\n}\n",
    ),
    (
        "unsigned64",
        "fn main() {\n    let d: UInt64 = 18446744073709551615\n    let e: UInt64 = 7\n    print(\"\\(d % 10) \\(d / 3) \\(e + 1) \\(e * 3) \\(e - 2) \\(d > e)\")\n}\n",
    ),
    (
        "bits",
        "fn main() {\n    print(\"\\(1 << 4) \\(256 >> 2) \\(6 & 3) \\(6 | 3) \\(6 ^ 3) \\(~0)\")\n    let u: UInt8 = 3\n    print(\"\\(u << 6) \\(~u)\")\n}\n",
    ),
    (
        "compare",
        "fn main() {\n    let a = 1\n    let b = 2\n    print(\"\\(a < b) \\(a <= b) \\(a > b) \\(a >= b) \\(a == b) \\(a != b)\")\n    print(\"\\(1.5 < 2.5) \\(\"a\" < \"b\") \\(\"x\" == \"x\") \\(true == false)\")\n}\n",
    ),
    (
        "logic",
        "fn main() {\n    let a = 3\n    print(\"\\(a > 1 && a < 5) \\(a > 5 || a == 3) \\(!(a < 2))\")\n}\n",
    ),
    (
        "if_value",
        "fn klass(n: Int) -> String {\n    if n < 0 {\n        \"neg\"\n    } else if n == 0 {\n        \"null\"\n    } else {\n        \"pos\"\n    }\n}\n\nfn main() {\n    print(klass(-3))\n    print(klass(0))\n    print(klass(5))\n}\n",
    ),
    (
        "while_loop",
        "fn main() {\n    var i = 0\n    while true {\n        i += 1\n        if i == 3 { continue }\n        if i > 5 { break }\n        print(\"i=\\(i)\")\n    }\n}\n",
    ),
    (
        "for_ranges",
        "fn main() {\n    var s = 0\n    for i in 0..<4 {\n        s += i\n    }\n    for j in 1...3 {\n        s = s * 2 + j\n    }\n    for _ in 5..<5 {\n        print(\"never\")\n    }\n    print(\"\\(s)\")\n}\n",
    ),
    (
        "for_text",
        "fn main() {\n    for c in \"æøå\" {\n        print(\"\\(c)\")\n    }\n}\n",
    ),
    (
        "range_value",
        "fn main() {\n    let r = 2..<6\n    var n = 0\n    for i in r {\n        n += i\n    }\n    print(\"\\(n)\")\n}\n",
    ),
    (
        "functions",
        "fn fak(n: Int) -> Int {\n    if n <= 1 { return 1 }\n    return n * fak(n - 1)\n}\n\nfn add(a: Int, b: Int = 10) -> Int {\n    a + b\n}\n\nfn main() {\n    print(\"\\(fak(10)) \\(add(1)) \\(add(1, b: 2))\")\n}\n",
    ),
    (
        "mutual",
        "fn er_partall(n: Int) -> Bool {\n    if n == 0 { return true }\n    return er_oddetall(n - 1)\n}\n\nfn er_oddetall(n: Int) -> Bool {\n    if n == 0 { return false }\n    return er_partall(n - 1)\n}\n\nfn main() {\n    print(\"\\(er_partall(10))\")\n}\n",
    ),
    (
        "guard_defer",
        "fn del(a: Int, b: Int) -> Int {\n    guard b != 0 else { return 0 }\n    return a / b\n}\n\nfn main() {\n    defer { print(\"slutt\") }\n    print(\"\\(del(10, 2)) \\(del(1, 0))\")\n    for i in 0..<2 {\n        defer { print(\"d\\(i)\") }\n        if i == 1 { break }\n        print(\"i\\(i)\")\n    }\n}\n",
    ),
    (
        "strings",
        "fn main() {\n    var s = \"ab\"\n    s += \"cd\"\n    s = s + \"!\"\n    print(s)\n    print(\"\\(s.antall) \\(s.erTom) \\(s.store()) \\(s.inneholder(\"bc\")) \\(s.starterMed(\"ab\")) \\(\"x\".gjentatt(3))\")\n}\n",
    ),
    (
        "scopes",
        "fn main() {\n    let x = 1\n    let y = x + 1\n    let z = y * 10\n    print(\"\\(x) \\(y) \\(z)\")\n    var t = \"a\"\n    for i in 0..<2 {\n        let u = \"b\\(i)\"\n        t += u\n    }\n    print(t)\n}\n",
    ),
    (
        "compound",
        "fn main() {\n    var a = 100\n    a += 5\n    a -= 3\n    a *= 2\n    a /= 4\n    a %= 7\n    var f = 1.5\n    f += 1\n    f *= 3\n    f -= 0.5\n    f /= 2\n    print(\"\\(a) \\(f)\")\n}\n",
    ),
    (
        "convert",
        "fn main() {\n    let f = 3.99\n    let a = 7\n    print(\"\\(Int(f)) \\(Float(a)) \\(Int(-f)) \\(Int8(100))\")\n    for c in \"é\" {\n        print(\"\\(Int(c))\")\n    }\n}\n",
    ),
    (
        "overflow_text",
        "fn main() {\n    let big: Int64 = 9223372036854775807\n    let low = -9223372036854775808\n    print(\"\\(big) \\(low)\")\n    print(\"\\(0.1 + 0.2) \\(1.0 / 3.0) \\(1 + 0.25)\")\n}\n",
    ),
    (
        "float32",
        "fn main() {\n    let a: Float32 = 0.1\n    let b: Float32 = 3\n    print(\"\\(a + b) \\(a * b) \\(Float32(1.0) / 3)\")\n}\n",
    ),
    (
        "nested_if_loops",
        "fn main() {\n    var count = 0\n    for i in 0..<5 {\n        for j in 0..<5 {\n            if (i + j) % 2 == 0 && i != j {\n                count += 1\n            } else if i == j {\n                continue\n            }\n        }\n    }\n    print(\"\\(count)\")\n}\n",
    ),
];

/// Plan V10.5.3: the small core programs give the same IR dump as Rust.
#[test]
fn varde_lowering_matches_rust_core() {
    let cases: Vec<(String, String)> = CORE
        .iter()
        .map(|(n, s)| (format!("core/{n}"), s.to_string()))
        .collect();
    for (name, src) in &cases {
        if let Err(e) = checks(src) {
            panic!("{name} must pass the checker: {e}");
        }
    }
    let total = cases.len();
    let (compared, skipped) = run_in_parts("lowcore", cases);
    assert_eq!(
        compared, total,
        "every core program must be lowered by the Varde lowering, skipped: {skipped:#?}"
    );
}

const DATA: [(&str, &str); 17] = [
    (
        "struct_basic",
        "struct Punkt {\n    var x: Int\n    var y: Int = 5\n}\n\nfn main() {\n    var p = Punkt(x: 1)\n    p.x = 7\n    p.y += 3\n    let q = p\n    p.x = 9\n    print(\"\\(p.x) \\(p.y) \\(q.x) \\(q.y)\")\n}\n",
    ),
    (
        "struct_nested",
        "struct Indre {\n    var n: Int\n}\n\nstruct Ytre {\n    var a: Indre\n    var navn: String\n}\n\nfn main() {\n    var o = Ytre(a: Indre(n: 1), navn: \"x\")\n    let kopi = o\n    o.a.n = 5\n    o.navn += \"y\"\n    print(\"\\(o.a.n) \\(o.navn) \\(kopi.a.n) \\(kopi.navn)\")\n}\n",
    ),
    (
        "class_basic",
        "class Teller {\n    var n: Int = 0\n    var navn: String\n\n    fn øk() {\n        self.n += 1\n    }\n}\n\nfn main() {\n    let t = Teller(navn: \"a\")\n    let u = t\n    t.øk()\n    u.øk()\n    t.n += 10\n    print(\"\\(t.n) \\(u.n) \\(t.navn)\")\n}\n",
    ),
    (
        "enum_plain",
        "enum Farge {\n    rød\n    grønn\n    blå\n}\n\nfn navn(f: Farge) -> String {\n    match f {\n        .rød => \"r\"\n        .grønn => \"g\"\n        .blå => \"b\"\n    }\n}\n\nfn main() {\n    let f = Farge.grønn\n    print(\"\\(navn(f)) \\(navn(.blå)) \\(f == .grønn) \\(f)\")\n}\n",
    ),
    (
        "enum_data",
        "enum Form: Equatable {\n    sirkel(radius: Float)\n    rekt(Float, Float)\n    punkt\n}\n\nfn areal(f: Form) -> Float {\n    match f {\n        .sirkel(radius: r) => 3.0 * r * r\n        .rekt(a, b) => a * b\n        .punkt => 0.0\n    }\n}\n\nfn main() {\n    let a = Form.sirkel(radius: 2.0)\n    let b = Form.rekt(2.0, 4.5)\n    print(\"\\(areal(a)) \\(areal(b)) \\(areal(.punkt))\")\n    print(\"\\(a) \\(b) \\(a == b)\")\n}\n",
    ),
    (
        "enum_string_payload",
        "enum Svar {\n    ok(String)\n    feil(Int, String)\n}\n\nfn vis(s: Svar) -> String {\n    match s {\n        .ok(t) => \"ok \\(t)\"\n        .feil(k, t) => \"feil \\(k) \\(t)\"\n    }\n}\n\nfn main() {\n    print(vis(.ok(\"hei\")))\n    print(vis(.feil(3, \"nei\")))\n}\n",
    ),
    (
        "optional_basic",
        "fn finn(n: Int) -> Int? {\n    if n > 0 { return n * 2 }\n    nil\n}\n\nfn main() {\n    let a = finn(3)\n    let b = finn(-1)\n    if let x = a {\n        print(\"a=\\(x)\")\n    }\n    if let y = b {\n        print(\"b=\\(y)\")\n    } else {\n        print(\"b nil\")\n    }\n    print(\"\\(a ?? 0) \\(b ?? -1)\")\n    guard let z = a else { return }\n    print(\"z=\\(z)\")\n}\n",
    ),
    (
        "optional_struct",
        "struct P {\n    var x: Int\n}\n\nfn main() {\n    let a: P? = P(x: 4)\n    let b: P? = nil\n    print(\"\\(a?.x ?? 0) \\(b?.x ?? 0)\")\n    match a {\n        .some(p) => print(\"p \\(p.x)\")\n        .none => print(\"ingen\")\n    }\n}\n",
    ),
    (
        "tuple_basic",
        "fn del(a: Int, b: Int) -> (Int, Int) {\n    (a / b, a % b)\n}\n\nfn main() {\n    let (q, r) = del(17, 5)\n    let t = del(9, 2)\n    print(\"\\(q) \\(r) \\(t.0) \\(t.1)\")\n    print(\"\\(t)\")\n}\n",
    ),
    (
        "match_ranges",
        "fn klasse(n: Int) -> String {\n    match n {\n        0 => \"null\"\n        1...9 => \"ensifret\"\n        10..<100 => \"tosifret\"\n        _ => \"stor\"\n    }\n}\n\nfn gard(n: Int) -> String {\n    match n {\n        x if x < 0 => \"neg\"\n        x if x % 2 == 0 => \"partall \\(x)\"\n        _ => \"oddetall\"\n    }\n}\n\nfn main() {\n    print(\"\\(klasse(0)) \\(klasse(5)) \\(klasse(50)) \\(klasse(500))\")\n    print(\"\\(gard(-4)) \\(gard(6)) \\(gard(7))\")\n}\n",
    ),
    (
        "match_tuple",
        "fn m(a: Int, b: Bool) -> String {\n    match (a, b) {\n        (0, true) => \"a\"\n        (0, false) => \"b\"\n        (n, true) => \"c\\(n)\"\n        _ => \"d\"\n    }\n}\n\nfn main() {\n    print(\"\\(m(0, true)) \\(m(0, false)) \\(m(3, true)) \\(m(3, false))\")\n}\n",
    ),
    (
        "struct_eq_cmp",
        "struct V: Comparable {\n    var a: Int\n    var b: String\n}\n\nfn main() {\n    let x = V(a: 1, b: \"x\")\n    let y = V(a: 1, b: \"x\")\n    let z = V(a: 2, b: \"a\")\n    print(\"\\(x == y) \\(x != z) \\(x < z) \\(z >= x)\")\n    print(\"\\(x)\")\n}\n",
    ),
    (
        "const_member",
        "struct Boks {\n    const KANTER = 4\n    var h: Int\n}\n\nfn main() {\n    print(\"\\(Boks.KANTER)\")\n}\n",
    ),
    (
        "mutating_method",
        "struct Sum {\n    var total: Int = 0\n\n    mut fn legg(n: Int) {\n        self.total += n\n    }\n\n    fn dobbel() -> Int {\n        self.total * 2\n    }\n}\n\nfn main() {\n    var s = Sum()\n    s.legg(3)\n    s.legg(4)\n    let t = s\n    s.legg(1)\n    print(\"\\(s.total) \\(t.total) \\(t.dobbel())\")\n}\n",
    ),
    (
        "weak_ref",
        "class Node {\n    var navn: String\n    weak var forelder: Node?\n}\n\nfn main() {\n    let a = Node(navn: \"a\")\n    let b = Node(navn: \"b\", forelder: a)\n    print(\"\\(b.forelder?.navn ?? \"ingen\") \\(a.forelder == nil)\")\n}\n",
    ),
    (
        "match_guard_strings",
        "enum Svar {\n    ok(String)\n    feil(Int, String)\n}\n\nfn vis(s: Svar) -> String {\n    match s {\n        .ok(t) if t.antall > 3 => \"lang \\(t)\"\n        .ok(t) => \"kort \\(t)\"\n        .feil(k, t) if k > 5 => \"stor \\(t)\"\n        .feil(_, t) => \"feil \\(t)\"\n    }\n}\n\nfn main() {\n    print(vis(.ok(\"hei\")))\n    print(vis(.ok(\"heisann\")))\n    print(vis(.feil(9, \"a\")))\n    print(vis(.feil(1, \"b\")))\n}\n",
    ),
    (
        "optional_cases",
        "fn f(n: Int?) -> Int {\n    match n {\n        .some(x) => x\n        .none => -1\n    }\n}\n\nfn main() {\n    let a: Int? = .none\n    let b: Int? = .some(4)\n    let c: String? = .some(\"s\")\n    print(\"\\(f(a)) \\(f(b)) \\(c ?? \"x\")\")\n}\n",
    ),
];

/// Plan V10.5.4: programs with structs, classes, enums, optionals, tuples
/// and patterns give the same IR dump as Rust. A program the checker
/// rejects is a mistake in the test itself.
#[test]
fn varde_lowering_matches_rust_data() {
    let cases: Vec<(String, String)> = DATA
        .iter()
        .map(|(n, s)| (format!("data/{n}"), s.to_string()))
        .collect();
    for (name, src) in &cases {
        if let Err(e) = checks(src) {
            panic!("{name} must pass the checker: {e}");
        }
    }
    let total = cases.len();
    let (compared, skipped) = run_in_parts("lowdata", cases);
    assert_eq!(
        compared, total,
        "every data program must be lowered by the Varde lowering, skipped: {skipped:#?}"
    );
}

/// The programs of `tests/run` (and the stage0 ones), as cases.
fn run_corpus() -> Vec<(String, String)> {
    corpus::base()
        .into_iter()
        .filter(|s| s.group == "tests/run")
        .map(|s| (s.name, s.text))
        .collect()
}

const COLLECTIONS: [(&str, &str); 10] = [
    (
        "arr_basic",
        "struct P {\n    var x: Int\n}\n\nfn main() {\n    var a = [3, 1, 2]\n    a.leggTil(9)\n    a[0] = 7\n    a[1] += 5\n    var s = 0\n    for v in a {\n        s += v\n    }\n    let last = a.fjernSiste()\n    print(\"\\(a.antall) \\(a.erTom) \\(a.første ?? -1) \\(a.siste ?? -1) \\(s) \\(a[2]) \\(last ?? 0)\")\n    print(\"\\(a)\")\n    var ps = [P(x: 1), P(x: 2)]\n    ps[1].x = 8\n    ps[0].x += 3\n    let q = ps\n    ps[0].x = 0\n    print(\"\\(ps[0].x) \\(ps[1].x) \\(q[0].x)\")\n    a.fjernAlle()\n    print(\"\\(a.antall)\")\n}\n",
    ),
    (
        "arr_methods",
        "fn main() {\n    let a = [5, 3, 8, 1]\n    print(\"\\(a.sortert())\")\n    print(\"\\(a.map { x in x * 2 })\")\n    print(\"\\(a.filter { x in x > 2 })\")\n    print(\"\\(a.fold(0) { acc, x in acc + x })\")\n    print(\"\\(a.alle { x in x > 0 })\")\n    print(\"\\(a.flatMap { x in [x, x] })\")\n    let t = [\"b\", \"a\", \"c\"]\n    print(\"\\(t.sortert().sammen(\"-\"))\")\n    for p in t.nummerert() {\n        print(\"\\(p.0) \\(p.1)\")\n    }\n}\n",
    ),
    (
        "dict_basic",
        "fn main() {\n    var d = [\"a\": 1, \"b\": 2]\n    d[\"c\"] = 3\n    d[\"a\"] = nil\n    d[\"b\"] = 20\n    print(\"\\(d[\"a\"] ?? -1) \\(d[\"b\"] ?? -1) \\(d[\"c\"] ?? -1) \\(d.antall)\")\n    print(\"\\(d.nøkler()) \\(d.verdier())\")\n    print(\"\\(d)\")\n}\n",
    ),
    (
        "closure_capture",
        "fn lag(start: Int) -> () -> Int {\n    var n = start\n    return {\n        n += 1\n        n\n    }\n}\n\nfn dobbel(x: Int) -> Int {\n    x * 2\n}\n\nfn bruk(f: (Int) -> Int, x: Int) -> Int {\n    f(x)\n}\n\nfn main() {\n    let a = lag(10)\n    let b = lag(0)\n    print(\"\\(a()) \\(a()) \\(b())\")\n    print(\"\\(bruk(dobbel, 4)) \\(bruk({ x in x + 1 }, 4))\")\n}\n",
    ),
    (
        "protocol_dyn",
        "protocol Dyr {\n    fn lyd() -> String\n}\n\nstruct Hund: Dyr {\n    fn lyd() -> String { \"voff\" }\n}\n\nstruct Ku: Dyr {\n    fn lyd() -> String { \"mø\" }\n}\n\nfn main() {\n    let dyr: [Dyr] = [Hund(), Ku()]\n    for d in dyr {\n        print(d.lyd())\n        if d is Hund {\n            print(\"hund\")\n        }\n        if let h = d as? Ku {\n            print(\"ku \\(h.lyd())\")\n        }\n    }\n}\n",
    ),
    (
        "errors_do",
        "enum Feil: Error {\n    tom\n    stor(Int)\n}\n\nfn sjekk(n: Int) throws -> Int {\n    if n == 0 { throw Feil.tom }\n    if n > 5 { throw Feil.stor(n) }\n    return n * 2\n}\n\nfn main() {\n    print(\"\\((try? sjekk(2)) ?? -1) \\((try? sjekk(0)) ?? -1)\")\n    do {\n        let x = try sjekk(3)\n        print(\"ok \\(x)\")\n        let y = try sjekk(9)\n        print(\"ikke her \\(y)\")\n    } catch .stor(n) {\n        print(\"stor \\(n)\")\n    } catch {\n        print(\"annet\")\n    }\n}\n",
    ),
    (
        "generic_fn",
        "struct Boks<T> {\n    var inn: T\n}\n\nfn størst<T: Comparable>(a: T, b: T) -> T {\n    if a > b { return a }\n    return b\n}\n\nfn main() {\n    let b = Boks(inn: \"x\")\n    let c = Boks(inn: 4)\n    print(\"\\(størst(3, 9)) \\(størst(\"a\", \"b\")) \\(b.inn) \\(c.inn)\")\n}\n",
    ),
    (
        "cast_numbers",
        "fn main() {\n    let a: Float = 3.0\n    let b: Float = 3.5\n    let i = 7\n    print(\"\\(a as? Int ?? -1) \\(b as? Int ?? -1) \\(i as? Float ?? -1.0) \\(i as? UInt8 ?? 0) \\(300 as? UInt8 ?? 0)\")\n}\n",
    ),
    (
        "continue_in_owned_for",
        "fn main() {\n    let navn = [\"a\", \"bb\", \"ccc\"]\n    var sum = 0\n    for n in navn {\n        if n.antall == 2 { continue }\n        let t = n + \"!\"\n        sum += t.antall\n        if sum > 100 { break }\n    }\n    print(\"\\(sum)\")\n}\n",
    ),
    (
        "text_with_try_second_part",
        "enum Feil: Error {\n    tom\n}\n\nfn hent(n: Int) throws -> String {\n    if n == 0 { throw Feil.tom }\n    return \"v\\(n)\"\n}\n\nfn bygg(n: Int) throws -> String {\n    return \"x\\(try hent(n))\"\n}\n\nfn main() {\n    print((try? bygg(1)) ?? \"feil\")\n    print((try? bygg(0)) ?? \"feil\")\n}\n",
    ),
];

/// Plan V10.5.5: lists, dictionaries, closures, protocols, errors, generics
/// and `as?` give the same IR dump as Rust.
#[test]
fn varde_lowering_matches_rust_collections() {
    let cases: Vec<(String, String)> = COLLECTIONS
        .iter()
        .map(|(n, s)| (format!("collections/{n}"), s.to_string()))
        .collect();
    for (name, src) in &cases {
        if let Err(e) = checks(src) {
            panic!("{name} must pass the checker: {e}");
        }
    }
    let total = cases.len();
    let (compared, skipped) = run_in_parts("lowcoll", cases);
    assert_eq!(
        compared, total,
        "every program must be lowered by the Varde lowering, skipped: {skipped:#?}"
    );
}

/// Programs the checker accepts but the Rust lowering rejects with E0294
/// ("not yet"). The Varde lowering must give the same error at the same
/// span.
const NOT_YET: [(&str, &str); 2] = [
    (
        "method_as_value",
        "struct S {\n    var n: Int\n    fn f() -> Int { n }\n}\n\nfn main() {\n    let s = S(n: 1)\n    let g = s.f\n    print(\"\\(g())\")\n}\n",
    ),
    (
        "is_on_plain_type",
        "fn main() {\n    let a = 1\n    print(\"\\(a is Int)\")\n}\n",
    ),
];

/// Plan V10.5.5: where Rust reports E0294, the Varde lowering reports the
/// same error. A program that Rust lowers fine is not allowed here, so the
/// list stays an honest list of the "not yet" places.
#[test]
fn varde_lowering_matches_rust_not_yet() {
    let mut cases = Vec::new();
    for (n, src) in NOT_YET.iter() {
        if let Err(e) = checks(src) {
            panic!("{n} must pass the checker: {e}");
        }
        let want = rust_text(src);
        assert!(
            want.starts_with("ERROR"),
            "{n}: Rust must report an error, got:\n{want}"
        );
        cases.push((format!("notyet/{n}"), src.to_string()));
    }
    let total = cases.len();
    let (compared, skipped) = run_in_parts("lownotyet", cases);
    assert_eq!(compared, total, "skipped: {skipped:#?}");
}

/// V11.13 (D167): programs where `comptime` runs the code in the IR
/// interpreter. The Varde lowering must fold the same values as Rust, and
/// where the code fails, give the same error at the same place.
const COMPTIME: [(&str, &str); 17] = [
    (
        "ints_and_widths",
        r#"fn blandet(n: Int) -> Int {
    let a: UInt8 = 250
    let b: Int32 = -7
    let c: UInt32 = 4000000000
    let d: UInt64 = 18446744073709551615
    let e = Int(a) + Int(b) + Int(c / 3) + Int(d / 5 % 1000)
    (e << 3) ^ (n >> 1) | (n & 6)
}

fn main() {
    print("\(comptime blandet(77)) \(comptime blandet(-100))")
}
"#,
    ),
    (
        "floats",
        r#"fn flyt(x: Float) -> Float {
    let a = (x * 1.5 - 0.25) / 3.0
    a.sqrt() + a.avrundet() - (-x)
}

fn heltall(x: Float) -> Int {
    (x * 100.0).somInt()
}

fn main() {
    print("\(comptime flyt(7.5)) \(comptime heltall(2.675)) \(comptime (1.0 / 3.0 < 0.5))")
    print("\(comptime flyt(0.0 - 0.5)) \(comptime (0.0 / 0.0 == 0.0 / 0.0))")
}
"#,
    ),
    (
        "strings_and_arrays_inside",
        r#"fn bygg(n: Int) -> Int {
    var tekst = ""
    var tall: [Int] = []
    for i in 0..<n {
        tekst += "ab\(i)"
        tall.leggTil(i * 3)
    }
    var s = tekst.antall
    for x in tall {
        s += x
    }
    s
}

fn main() {
    print("\(comptime bygg(40))")
}
"#,
    ),
    (
        "recursion_and_loops",
        r#"fn ack(m: Int, n: Int) -> Int {
    if m == 0 { return n + 1 }
    if n == 0 { return ack(m - 1, 1) }
    ack(m - 1, ack(m, n - 1))
}

fn collatz(start: Int) -> Int {
    var n = start
    var steg = 0
    while n != 1 {
        if n % 2 == 0 { n = n / 2 } else { n = 3 * n + 1 }
        steg += 1
    }
    steg
}

fn main() {
    print("\(comptime ack(2, 3)) \(comptime collatz(27)) \(comptime (collatz(97) > 100))")
}
"#,
    ),
    (
        "error_division_by_zero",
        r#"fn dele(a: Int, b: Int) -> Int { a / b }

fn main() {
    if false {
        print("\(comptime dele(1, 0))")
    }
}
"#,
    ),
    (
        "error_overflow",
        r#"fn dobbel(a: Int) -> Int { a * 2 }

fn main() {
    print("\(comptime dobbel(9223372036854775807))")
}
"#,
    ),
    (
        "error_endless_loop",
        r#"fn lop() -> Int {
    var i = 0
    while true { i += 1 }
    i
}

fn main() {
    print("\(comptime lop())")
}
"#,
    ),
    (
        "error_endless_recursion",
        r#"fn evig(n: Int) -> Int { evig(n + 1) + 1 }

fn main() {
    print("\(comptime evig(0))")
}
"#,
    ),
    (
        "deep_recursion_within_the_limit",
        r#"fn sum(n: Int) -> Int { if n == 0 { 0 } else { n + sum(n - 1) } }

fn main() {
    print("\(comptime sum(240))")
}
"#,
    ),
    (
        "error_index_out_of_range",
        r#"fn hent(i: Int) -> Int {
    let a = [1, 2, 3]
    a[i]
}

fn main() {
    print("\(comptime hent(5))")
}
"#,
    ),
    (
        "depth_248",
        r#"fn sum(n: Int) -> Int { if n == 0 { 0 } else { n + sum(n - 1) } }

fn main() {
    print("\(comptime sum(248))")
}
"#,
    ),
    (
        "depth_249",
        r#"fn sum(n: Int) -> Int { if n == 0 { 0 } else { n + sum(n - 1) } }

fn main() {
    print("\(comptime sum(249))")
}
"#,
    ),
    (
        "steps_250000",
        r#"fn sum() -> Int {
    var s = 0
    for i in 0..<250000 { s += i }
    s
}

fn main() {
    print("\(comptime sum())")
}
"#,
    ),
    (
        "steps_400000",
        r#"fn sum() -> Int {
    var s = 0
    for i in 0..<400000 { s += i }
    s
}

fn main() {
    print("\(comptime sum())")
}
"#,
    ),
    (
        "float_text_ties",
        r#"fn lengde(x: Float) -> Int { "\(x)".antall }

fn main() {
    print("\(comptime lengde(1.000000000000045))")
    print("\(comptime lengde(1.000000000000065))")
    print("\(comptime lengde(1.000000000000085))")
    print("\(comptime lengde(1.000000000000105))")
    print("\(comptime lengde(5e-15))")
    print("\(comptime lengde(2.5e-14))")
}
"#,
    ),
    (
        "error_thrown",
        r#"enum E: Error {
    x
}

fn feil() throws -> Int { throw E.x }

fn lag() throws -> Int { comptime (try feil()) }

fn main() {
    print("\(try? lag())")
}
"#,
    ),
    (
        "error_local_variable",
        r#"fn f(x: Int) -> Int { comptime x + 1 }

fn main() {
    print("\(f(1))")
}
"#,
    ),
];

/// The lowering of `comptime` is the same in Varde and Rust, both the
/// values it folds and its errors.
#[test]
fn varde_comptime_matches_rust() {
    let mut cases = Vec::new();
    for (n, src) in COMPTIME.iter() {
        if let Err(e) = checks(src) {
            panic!("{n} must pass the checker: {e}");
        }
        cases.push((format!("comptime/{n}"), src.to_string()));
    }
    let total = cases.len();
    let (compared, skipped) = run_in_parts("lowcomptime", cases);
    assert_eq!(compared, total, "skipped: {skipped:#?}");
}

/// Programs made to exercise each rewrite of the optimiser: constants of
/// every kind, shifts, unsigned operations, floats, checked arithmetic that
/// must keep its trap, branches on constants, blocks that disappear, small
/// functions that are inlined and locals that share slots.
const OPTIMIZER: [(&str, &str); 10] = [
    (
        "fold_ints",
        "fn main() {\n    print(\"\\(2 + 3 * 4) \\(100 / 7) \\(100 % 7) \\(-5 / 2) \\(-5 % 3) \\(1 << 10) \\(-8 >> 1) \\(6 & 3) \\(6 | 3) \\(6 ^ 3)\")\n    print(\"\\(3 < 4) \\(3 <= 3) \\(3 > 4) \\(3 >= 4) \\(3 == 3) \\(3 != 3) \\(!(1 < 2))\")\n}\n",
    ),
    (
        "fold_overflow_keeps_trap",
        "fn main() {\n    let a = 9223372036854775807\n    print(\"\\(a - 1)\")\n    print(\"\\(a + 1)\")\n}\n",
    ),
    (
        "fold_division_by_zero",
        "fn main() {\n    let z = 0\n    print(\"\\(4 / (z + 0))\")\n    print(\"\\(7 / 0)\")\n}\n",
    ),
    (
        "fold_floats",
        "fn main() {\n    let a = 2.5 * 4.0\n    let b = 1.0 / 3.0\n    let c = -(0.1 + 0.2)\n    let d = 7 as? Float ?? 0.0\n    print(\"\\(a) \\(b) \\(c) \\(d) \\(1.5 < 2.5) \\(1.5 >= 2.5) \\(0.0 / 1.0) \\(1.0 - 1.0)\")\n}\n",
    ),
    (
        "fold_widths",
        "fn main() {\n    let a: UInt8 = 200\n    let b: Int32 = -7\n    let c: UInt32 = 4000000000\n    let d: UInt64 = 18446744073709551615\n    print(\"\\(a + 55) \\(b * 3) \\(c / 3) \\(d / 5) \\(d % 7) \\(d > 5) \\(c >> 4) \\(b >> 1)\")\n}\n",
    ),
    (
        "branch_on_constant",
        "fn f(n: Int) -> Int {\n    if true {\n        return n + 1\n    }\n    return n - 1\n}\n\nfn main() {\n    if 1 < 2 {\n        print(\"ja\")\n    } else {\n        print(\"nei\")\n    }\n    while false {\n        print(\"aldri\")\n    }\n    print(\"\\(f(3))\")\n}\n",
    ),
    (
        "dead_code_after_branch",
        "fn f(n: Int) -> Int {\n    var i = 0\n    while true {\n        i += 1\n        if i > n {\n            break\n        }\n        if i == 3 {\n            continue\n        }\n    }\n    return i\n}\n\nfn main() {\n    print(\"\\(f(5))\")\n}\n",
    ),
    (
        "inline_small_functions",
        "fn dobbel(x: Int) -> Int {\n    x * 2\n}\n\nfn pluss(a: Int, b: Int) -> Int {\n    a + b\n}\n\nfn en_gang(x: Int) -> Int {\n    var s = 0\n    var i = 0\n    while i < x {\n        s += dobbel(i)\n        i += 1\n    }\n    return s\n}\n\nfn main() {\n    print(\"\\(pluss(dobbel(4), 1)) \\(en_gang(5))\")\n}\n",
    ),
    (
        "locals_share_slots",
        "fn main() {\n    let a = 1\n    print(\"\\(a)\")\n    let b = 2.5\n    print(\"\\(b)\")\n    let c = 3\n    print(\"\\(c)\")\n    var t = 0\n    var i = 0\n    while i < 3 {\n        let k = i * 2\n        t += k\n        i += 1\n    }\n    print(\"\\(t)\")\n}\n",
    ),
    (
        "unused_functions_removed",
        "fn aldri(x: Int) -> Int {\n    x + 100\n}\n\nfn brukt(x: Int) -> Int {\n    var s = 0\n    for i in 0..<x {\n        s += i\n    }\n    return s\n}\n\nfn main() {\n    print(\"\\(brukt(4))\")\n}\n",
    ),
];

/// Plan V10.5.6: the optimiser in Varde gives the same IR dump and the
/// same WASM bytes as Rust, on every program of the corpus the lowering
/// handles, the programs made for the optimiser and generated programs.
#[test]
fn varde_optimizer_matches_rust() {
    let mut cases: Vec<(String, String)> = run_corpus()
        .into_iter()
        .map(|(n, s)| (format!("opt/run/{n}"), s))
        .collect();
    for (n, s) in CORE
        .iter()
        .chain(&DATA)
        .chain(&COLLECTIONS)
        .chain(&OPTIMIZER)
    {
        cases.push((format!("opt/{n}"), s.to_string()));
    }
    for (n, s) in OPTIMIZER.iter() {
        if let Err(e) = checks(s) {
            panic!("{n} must pass the checker: {e}");
        }
    }
    for seed in 0..60u64 {
        let src = lower_gen::Gen::new(seed).program();
        if checks(&src).is_ok() {
            cases.push((format!("opt/gen/{seed}"), src));
        }
    }
    let total = cases.len();
    let (compared, skipped) = run_in_parts_with("lowopt", cases, true);
    println!("compared {compared} of {total}");
    assert_eq!(
        compared, total,
        "every program must be optimised by the Varde optimiser, skipped: {skipped:#?}"
    );
}

/// Plan V10.5.5: every program of `tests/run` gives the same IR dump
/// (without optimisation) in the Varde lowering as in Rust. Nothing is
/// skipped: a program that reaches `unported` fails the test.
#[test]
fn varde_lowering_matches_rust_on_run() {
    let cases = run_corpus();
    let total = cases.len();
    assert_eq!(total, 63, "the corpus of tests/run changed size");
    let (compared, skipped) = run_in_parts("lowrun", cases);
    println!("compared {compared} of {total}");
    assert_eq!(
        compared, total,
        "every program must be lowered by the Varde lowering, skipped: {skipped:#?}"
    );
}

/// The units a source declares: `app Name`, `tjeneste Name` and so on.
fn units_of(src: &str) -> Vec<String> {
    let mut names = Vec::new();
    for line in src.lines() {
        let mut words = line.split_whitespace();
        if let (Some(kind), Some(name)) = (words.next(), words.next())
            && matches!(
                kind,
                "app" | "tjeneste" | "kompilator" | "compiler" | "service"
            )
        {
            let name: String = name
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    names
}

/// The sources with a unit: the files of `tests/units`, the examples and
/// the app template, once with no unit chosen and once per unit.
fn unit_corpus() -> Vec<(String, String)> {
    let mut cases = Vec::new();
    for dir in ["tests/units", "examples", "templates/app"] {
        let mut files: Vec<_> = std::fs::read_dir(corpus::root().join(dir))
            .map(|d| d.flatten().map(|e| e.path()).collect())
            .unwrap_or_default();
        files.sort();
        for p in files {
            if p.extension().is_none_or(|x| x != "varde") {
                continue;
            }
            let src = std::fs::read_to_string(&p).unwrap();
            let units = units_of(&src);
            if units.is_empty() {
                continue;
            }
            let name = format!("{dir}/{}", p.file_name().unwrap().to_string_lossy());
            let mut chosen = vec![name.clone()];
            chosen.extend(units.iter().map(|u| format!("{name}#{u}")));
            for c in chosen {
                cases.push((c, src.clone()));
            }
        }
    }
    cases
}

/// V10.5 acceptance 1, for the units: the IR dump (before the optimiser)
/// of every source with a unit is the same in Varde and Rust, for no unit
/// chosen and for each unit.
#[test]
fn varde_lowering_matches_rust_on_units() {
    let mut cases = Vec::new();
    let mut unchecked = 0;
    for (name, src) in unit_corpus() {
        if checks(&src).is_ok() {
            cases.push((name, src));
        } else {
            unchecked += 1;
        }
    }
    let total = cases.len();
    println!("{total} unit cases pass the checker, {unchecked} do not");
    assert!(total >= 60, "only {total} unit cases pass the checker");
    let (compared, skipped) = run_in_parts("lowunits", cases);
    println!("compared {compared} of {total}");
    assert_eq!(
        compared, total,
        "every unit must be lowered by the Varde lowering, skipped: {skipped:#?}"
    );
}

/// How many generated programs a run makes, and how many of them the
/// checker and the lowering must accept.
const GENERATED: u64 = 240;
const MIN_GENERATED_COMPARED: usize = 140;

/// Plan V10.5.3: generated programs over numbers, text, `if`, loops and
/// functions give the same IR dump as Rust (or the same diagnostic).
#[test]
fn varde_lowering_matches_rust_generated() {
    let mut cases = Vec::new();
    let mut rejected: Vec<String> = Vec::new();
    for seed in 0..GENERATED {
        let src = lower_gen::Gen::new(seed).program();
        match checks(&src) {
            Ok(()) => cases.push((format!("gen/{seed}"), src)),
            Err(e) => rejected.push(e),
        }
    }
    println!(
        "{} of {GENERATED} generated programs pass the checker",
        cases.len()
    );
    for e in rejected.iter().take(12) {
        println!("rejected: {e}");
    }
    let (compared, skipped) = run_in_parts("lowgen", cases);
    println!("compared {compared}; skipped:\n{}", skipped.join("\n"));
    assert!(
        compared >= MIN_GENERATED_COMPARED,
        "only {compared} generated programs were compared"
    );
}

/// Stage0 accepts two methods with the same name in `extend Lowerer`
/// blocks of different files, and the later one silently wins (found in
/// V10.5.4, when a stub hid a ported function). Every method of
/// `Lowerer` must therefore be defined once.
#[test]
fn lowerer_methods_are_defined_once() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../compiler");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .expect("compiler/")
        .map(|e| e.expect("entry").path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("lower") && n.ends_with(".varde"))
        })
        .collect();
    files.sort();
    let mut seen: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
    let mut duplicates = Vec::new();
    for path in files {
        let text = std::fs::read_to_string(&path).expect("readable");
        let mut inside = false;
        for (i, line) in text.lines().enumerate() {
            if line.starts_with("extend Lowerer {") {
                inside = true;
            } else if line == "}" {
                inside = false;
            } else if inside {
                let rest = line
                    .strip_prefix("    mut fn ")
                    .or_else(|| line.strip_prefix("    fn "));
                if let Some(rest) = rest
                    && let Some(name) = rest.split('(').next()
                {
                    let here = format!("{}:{}", path.file_name().unwrap().to_string_lossy(), i + 1);
                    if let Some(first) = seen.insert(name.to_string(), here.clone()) {
                        duplicates.push(format!("{name}: {first} and {here}"));
                    }
                }
            }
        }
    }
    assert!(duplicates.is_empty(), "{}", duplicates.join("\n"));
}
