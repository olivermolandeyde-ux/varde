// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! `comptime` runs at compile time (spec §13, D167): the compiler runs the
//! code in its IR interpreter and puts the value where the expression was.

use varde_ir::ir::{Func, Instr, Module};

const PROGRAM: &str = include_str!("../../../tests/run/comptime_run.varde");

fn module(src: &str) -> Module {
    varde_cli::compile_module(src, false).unwrap_or_else(|e| panic!("{e:?}"))
}

fn errors(src: &str) -> Vec<String> {
    match varde_cli::compile_module(src, false) {
        Ok(_) => panic!("{src} compiled"),
        Err(e) => e.iter().map(|d| d.message.clone()).collect(),
    }
}

fn consts(body: &[Instr], out: &mut Vec<Instr>) {
    for i in body {
        match i {
            Instr::Block(_, b) | Instr::Loop(_, b) => consts(b, out),
            Instr::If(_, t, e) => {
                consts(t, out);
                consts(e, out);
            }
            Instr::I64Const(_) | Instr::F64Const(_) | Instr::I32Const(_) => out.push(i.clone()),
            _ => {}
        }
    }
}

fn calls_to(m: &Module, f: &Func, name: &str, found: &mut bool) {
    fn walk(m: &Module, body: &[Instr], name: &str, found: &mut bool) {
        for i in body {
            match i {
                Instr::Block(_, b) | Instr::Loop(_, b) => walk(m, b, name, found),
                Instr::If(_, t, e) => {
                    walk(m, t, name, found);
                    walk(m, e, name, found);
                }
                Instr::Call(id) if m.func(*id).name.starts_with(&format!("{name}#")) => {
                    *found = true;
                }
                _ => {}
            }
        }
    }
    walk(m, &f.body, name, found);
}

fn main_of(m: &Module) -> &Func {
    m.funcs
        .iter()
        .find(|f| f.export.as_deref() == Some("main"))
        .expect("an entry function")
}

/// The values are in `main` and nothing there calls the functions that
/// made them: the compiler computed them.
#[test]
fn values_are_computed_by_the_compiler() {
    let m = module(PROGRAM);
    let main = main_of(&m);
    let mut c = Vec::new();
    consts(&main.body, &mut c);
    for want in [
        Instr::I64Const(2_432_902_008_176_640_000),
        Instr::I64Const(12_586_269_025),
        Instr::I64Const(111),
        Instr::I64Const(328_350),
        Instr::I64Const(10),
        Instr::F64Const(5.0),
        Instr::I64Const(232),
    ] {
        assert!(c.contains(&want), "{want:?} is not a constant of main");
    }
    for name in [
        "fakultet",
        "fib",
        "kollatz",
        "kvadratsum",
        "lengde",
        "hypotenus",
        "er_primtall",
        "smal",
    ] {
        let mut found = false;
        calls_to(&m, main, name, &mut found);
        assert!(!found, "main still calls {name}");
    }
}

/// Without `comptime` the program does the same at run time, so the values
/// the compiler found are the ones the program would have found.
#[test]
fn compile_time_and_run_time_agree() {
    let run = |src: &str| {
        let wasm = varde_cli::compile(src).unwrap_or_else(|e| panic!("{e:?}"));
        let o = varde_host_mock::run(&wasm).expect("runs");
        assert_eq!(o.live, Some(0), "objects left alive");
        o.log
    };
    let runtime = PROGRAM.replace("comptime ", "");
    assert_eq!(run(PROGRAM), run(&runtime));
}

/// A float written as text goes through `nearest` (ties to even) in the
/// runtime library; some of these values are exact halves after scaling by 1e14,
/// where rounding half away from zero would give another digit (the first
/// four are exact halves among the 15-digit values).
#[test]
fn float_text_in_the_interpreter_rounds_ties_to_even() {
    let values = [
        "1.000000000000045",
        "1.000000000000065",
        "1.000000000000085",
        "1.000000000000105",
        "5e-15",
        "1.5e-14",
        "2.5e-14",
    ];
    let src = format!(
        "fn tegn(x: Float) -> String {{ \"\\(x)\" }}\nfn lengde(x: Float) -> Int {{ tegn(x).antall }}\nfn main() {{\n{}}}\n",
        values
            .iter()
            .map(|v| format!("    print(\"\\(comptime lengde({v})) \\(tegn({v}))\")\n"))
            .collect::<String>()
    );
    let run = |src: &str| {
        let wasm = varde_cli::compile(src).unwrap_or_else(|e| panic!("{e:?}"));
        varde_host_mock::run(&wasm).expect("runs").log
    };
    let at_compile_time = run(&src);
    let at_run_time = run(&src.replace("comptime ", ""));
    assert_eq!(at_compile_time, at_run_time);
    let m = module(&src);
    let mut found = false;
    calls_to(&m, main_of(&m), "lengde", &mut found);
    assert!(!found, "main still calls lengde");
}

/// Where a program would trap, the compiler stops and says where.
#[test]
fn a_failing_comptime_is_a_compile_error() {
    let div = "fn dele(a: Int, b: Int) -> Int { a / b }\nfn main() {\n    if false { print(\"\\(comptime dele(1, 0))\") }\n}\n";
    assert_eq!(
        errors(div),
        ["'comptime' code divided by zero when the compiler ran it"]
    );
    let overflow = "fn dobbel(a: Int) -> Int { a * 2 }\nfn main() {\n    print(\"\\(comptime dobbel(9223372036854775807))\")\n}\n";
    assert_eq!(
        errors(overflow),
        ["'comptime' code overflowed a number when the compiler ran it"]
    );
    let index = "fn hent(i: Int) -> Int {\n    let a = [1, 2, 3]\n    a[i]\n}\nfn main() {\n    print(\"\\(comptime hent(5))\")\n}\n";
    assert_eq!(errors(index).len(), 1);
    assert!(
        errors(index)[0].starts_with("'comptime' code failed a check when the compiler ran it")
    );
    // A number that does not fit its type is a failed check, not an overflow of Int.
    let narrow = "fn smal(a: Int8) -> Int8 { a + 100 }\nfn main() {\n    print(\"\\(comptime smal(100))\")\n}\n";
    assert!(errors(narrow)[0].starts_with("'comptime' code failed a check"));
    // A float that does not fit an `Int` (too large, or NaN) is a failed check too.
    let big = "fn t(x: Float) -> Int { x.somInt() }\nfn main() { print(\"\\(comptime t(9223372036854775807.0))\") }\n";
    let nan = "fn t(x: Float) -> Int { x.somInt() }\nfn z(a: Float, b: Float) -> Int { t(x: a / b) }\nfn main() { print(\"\\(comptime z(a: 0.0, b: 0.0))\") }\n";
    let fits = "fn t(x: Float) -> Int { x.somInt() }\nfn main() { print(\"\\(comptime t(9223372036854774784.0))\") }\n";
    assert!(errors(big)[0].starts_with("'comptime' code failed a check"));
    assert!(errors(nan)[0].starts_with("'comptime' code failed a check"));
    assert!(varde_cli::compile_module(fits, false).is_ok());
    let thrown = "enum E: Error {\n    x\n}\nfn feil() throws -> Int { throw E.x }\nfn lag() throws -> Int { comptime (try feil()) }\nfn main() {\n    print(\"\\(try? lag())\")\n}\n";
    assert_eq!(
        errors(thrown),
        ["'comptime' code threw an error when the compiler ran it"]
    );
}

/// A `Char` is folded too (it is a 32-bit value on the stack).
#[test]
fn a_char_is_folded() {
    let src = "fn fjerde(s: String) -> Char {\n    var i = 0\n    var r: Char? = nil\n    for c in s {\n        if i == 3 { r = c }\n        i += 1\n    }\n    return r!\n}\nfn main() { print(\"\\(comptime fjerde(\"abcæ\"))\") }\n";
    let m = module(src);
    let main = main_of(&m);
    let mut c = Vec::new();
    consts(&main.body, &mut c);
    assert!(c.contains(&Instr::I32Const(0xE6)), "{c:?}");
    let mut found = false;
    calls_to(&m, main, "fjerde", &mut found);
    assert!(!found);
    let wasm = varde_cli::compile(src).expect("compiles");
    assert_eq!(varde_host_mock::run(&wasm).expect("runs").log, "æ\n");
}

#[test]
fn endless_code_hits_the_limits() {
    let endless_loop = "fn lop() -> Int {\n    var i = 0\n    while true { i += 1 }\n    i\n}\nfn main() { print(\"\\(comptime lop())\") }\n";
    let endless_recursion = "fn evig(n: Int) -> Int { evig(n + 1) + 1 }\nfn main() { print(\"\\(comptime evig(0))\") }\n";
    for src in [endless_loop, endless_recursion] {
        let e = errors(src);
        assert_eq!(e.len(), 1);
        assert!(
            e[0].starts_with("'comptime' code ran for more than 10000000 steps"),
            "{e:?}"
        );
    }
    // Code that moves a lot of data runs out of steps long before it would
    // be slow: doubling a string 19 times copies half a megabyte byte by
    // byte (spec §13). Eighteen doublings (256 KB) still fit.
    let doubling = |n: u32| {
        format!(
            "fn dobbel() -> Int {{\n    var s = \"x\"\n    for _ in 0..<{n} {{ s = s + s }}\n    s.antall\n}}\nfn main() {{ print(\"\\(comptime dobbel())\") }}\n"
        )
    };
    let m = module(&doubling(10));
    let mut c = Vec::new();
    consts(&main_of(&m).body, &mut c);
    assert!(c.contains(&Instr::I64Const(1024)));
    let m = module(&doubling(18));
    let mut c = Vec::new();
    consts(&main_of(&m).body, &mut c);
    assert!(c.contains(&Instr::I64Const(262_144)));
    for n in [19, 20] {
        let e = errors(&doubling(n));
        assert!(
            e[0].starts_with("'comptime' code ran for more than 10000000 steps"),
            "{n}: {e:?}"
        );
    }
    // A loop of a hundred thousand turns is within the limit.
    let long = "fn sum() -> Int {\n    var s = 0\n    for i in 0..<100000 { s += i }\n    s\n}\nfn main() { print(\"\\(comptime sum())\") }\n";
    let m = module(long);
    let mut c = Vec::new();
    consts(&main_of(&m).body, &mut c);
    assert!(c.contains(&Instr::I64Const(4_999_950_000)));
    // The step limit sits between 250 000 and 400 000 turns of a `for`
    // loop (about 30 instructions a turn); the spec says "about 300 000".
    let turns = |n: u32| {
        format!(
            "fn sum() -> Int {{\n    var s = 0\n    for i in 0..<{n} {{ s += i }}\n    s\n}}\nfn main() {{ print(\"\\(comptime sum()))\") }}\n"
        )
    };
    let m = module(&turns(250_000));
    let mut c = Vec::new();
    consts(&main_of(&m).body, &mut c);
    assert!(c.contains(&Instr::I64Const(250_000 * 249_999 / 2)));
    let e = errors(&turns(400_000));
    assert!(
        e[0].starts_with("'comptime' code ran for more than 10000000 steps"),
        "{e:?}"
    );
}

#[test]
fn comptime_cannot_see_locals() {
    let src = "fn f(x: Int) -> Int { comptime x + 1 }\nfn main() { print(\"\\(f(1))\") }\n";
    assert_eq!(
        errors(src),
        [
            "'comptime' code cannot use local variables or parameters; it runs before the program does"
        ]
    );
}

/// What is not a number is still computed where it is used.
#[test]
fn other_types_stay_at_run_time() {
    let src = "fn navn() -> String { \"a\" + \"b\" }\nfn main() { print(comptime navn()) }\n";
    let m = module(src);
    let mut found = false;
    calls_to(&m, main_of(&m), "navn", &mut found);
    assert!(found);
}

/// No call of a function made for `comptime` is left in the module (the
/// functions themselves stay, unused).
fn thunk_calls_left(m: &Module) -> usize {
    fn walk(m: &Module, body: &[Instr], n: &mut usize) {
        for i in body {
            match i {
                Instr::Block(_, b) | Instr::Loop(_, b) => walk(m, b, n),
                Instr::If(_, t, e) => {
                    walk(m, t, n);
                    walk(m, e, n);
                }
                Instr::Call(id) if m.func(*id).name.starts_with("comptime") => *n += 1,
                _ => {}
            }
        }
    }
    let mut n = 0;
    for f in &m.funcs {
        if !f.name.starts_with("comptime") {
            walk(m, &f.body, &mut n);
        }
    }
    n
}

#[test]
fn every_comptime_call_is_replaced() {
    assert_eq!(thunk_calls_left(&module(PROGRAM)), 0);
    // In every kind of place: branches, loops, closures, nested blocks.
    let places = "fn f(n: Int) -> Int { n * 3 }\n\
        fn g(n: Int) -> Int {\n\
            var s = 0\n\
            if n > 0 { s += comptime f(2) } else { s += comptime f(3) }\n\
            for i in 0..<n {\n\
                if i % 2 == 0 { s += comptime f(4) } else { s -= comptime f(5) }\n\
                while s > 100 { s -= comptime f(6) }\n\
            }\n\
            let h: (Int) -> Int = { x in x + comptime f(7) }\n\
            s += if n > 1 { comptime f(10) } else { comptime f(11) }\n\
            if n == 1 { s += comptime f(8) } else if n == 2 { s += comptime f(9) }\n\
            return s + h(1)\n\
        }\n\
        fn main() { print(\"\\(g(0)) \\(g(3)) \\(g(1))\") }\n";
    let m = module(places);
    assert_eq!(thunk_calls_left(&m), 0);
    let wasm = varde_cli::compile(places).expect("compiles");
    let plain = varde_cli::compile(&places.replace("comptime ", "")).expect("compiles");
    assert_eq!(
        varde_host_mock::run(&wasm).expect("runs").log,
        varde_host_mock::run(&plain).expect("runs").log
    );
}

/// A type, argument pairs for it, and expressions over `a` and `b` with their result type.
type Group<'a> = (&'a str, &'a [(&'a str, &'a str)], &'a [(&'a str, &'a str)]);

/// Every kind of number operation the interpreter has, on edge values,
/// gives at compile time what it gives at run time.
#[test]
fn the_interpreter_agrees_with_the_program_on_every_operation() {
    // (type, argument pairs, expressions over `a` and `b` with their result type)
    let groups: [Group; 9] = [
        (
            "Int",
            &[
                ("7", "3"),
                ("-7", "3"),
                ("7", "-3"),
                ("-9223372036854775807", "1"),
                ("0", "5"),
                ("4611686018427387904", "1"),
            ],
            &[
                ("Int", "a + b"),
                ("Int", "a - b"),
                ("Int", "a * b"),
                ("Int", "a / b"),
                ("Int", "a % b"),
                ("Int", "a & b"),
                ("Int", "a | b"),
                ("Int", "a ^ b"),
                ("Int", "a >> 2"),
                ("Int", "(a % 1000) << (b % 3)"),
                ("Int", "-a"),
                ("Int", "a.omsluttPluss(b)"),
                ("Int", "a.omsluttGange(b)"),
                ("Bool", "a < b"),
                ("Bool", "a <= b"),
                ("Bool", "a > b"),
                ("Bool", "a >= b"),
                ("Bool", "a == b"),
                ("Bool", "a != b"),
                ("Float", "a.somFloat() / b.somFloat()"),
            ],
        ),
        (
            "UInt64",
            &[
                ("18446744073709551615", "10"),
                ("9223372036854775808", "3"),
                ("5", "7"),
                ("12345678901234567890", "1000"),
            ],
            &[
                ("UInt64", "a / b"),
                ("UInt64", "a % b"),
                ("UInt64", "a >> 3"),
                ("UInt64", "(a >> 1) << 1"),
                ("UInt64", "a & b"),
                ("UInt64", "a | b"),
                ("UInt64", "a ^ b"),
                ("Bool", "a < b"),
                ("Bool", "a <= b"),
                ("Bool", "a > b"),
                ("Bool", "a >= b"),
                ("Bool", "a == b"),
                ("Float", "Float(a)"),
                ("Float", "Float(a / 3)"),
            ],
        ),
        (
            "UInt32",
            &[("4000000000", "7"), ("12", "5"), ("4294967295", "2")],
            &[
                ("UInt32", "a / b"),
                ("UInt32", "a % b"),
                ("UInt32", "a >> 4"),
                ("UInt32", "a & b"),
                ("UInt32", "a ^ b"),
                ("Bool", "a < b"),
                ("Bool", "a >= b"),
                ("UInt32", "a.omsluttGange(b)"),
            ],
        ),
        (
            "Int32",
            &[("-2147483648", "3"), ("2000000000", "7"), ("-7", "2")],
            &[
                ("Int32", "a / b"),
                ("Int32", "a % b"),
                ("Int32", "a >> 2"),
                ("Int32", "a & b"),
                ("Bool", "a < b"),
                ("Bool", "a > b"),
                ("Int", "Int(a) * Int(b)"),
            ],
        ),
        (
            "UInt8",
            &[("200", "55"), ("255", "2"), ("0", "9")],
            &[
                ("UInt8", "a / b"),
                ("UInt8", "a % b"),
                ("UInt8", "a >> 1"),
                ("Bool", "a < b"),
                ("Int", "Int(a) + Int(b)"),
            ],
        ),
        (
            "Int8",
            &[("-128", "3"), ("100", "-7"), ("5", "5")],
            &[
                ("Int8", "a / b"),
                ("Int8", "a % b"),
                ("Int8", "a >> 1"),
                ("Bool", "a <= b"),
                ("Int", "Int(a) * Int(b)"),
            ],
        ),
        (
            "Float",
            &[
                ("2.5", "0.1"),
                ("-0.0", "3.0"),
                ("1e300", "1e10"),
                ("0.0", "0.0"),
                ("-7.5", "2.0"),
                ("9007199254740993.0", "1.0"),
            ],
            &[
                ("Float", "a + b"),
                ("Float", "a - b"),
                ("Float", "a * b"),
                ("Float", "a / b"),
                ("Float", "-a"),
                ("Float", "a.sqrt()"),
                ("Float", "(a * a).sqrt()"),
                ("Float", "a.avrundet()"),
                ("Bool", "a < b"),
                ("Bool", "a <= b"),
                ("Bool", "a > b"),
                ("Bool", "a >= b"),
                ("Bool", "a == b"),
                ("Bool", "a != b"),
            ],
        ),
        (
            "Float",
            &[
                ("2.5", "1.0"),
                ("-7.9", "1.0"),
                ("123456.789", "1.0"),
                ("0.5", "1.0"),
                ("-0.5", "1.0"),
                ("1.5", "1.0"),
            ],
            &[("Int", "a.somInt()"), ("Int", "(a * 1000.0).somInt()")],
        ),
        (
            "Bool",
            &[("true", "false"), ("false", "false"), ("true", "true")],
            &[
                ("Bool", "a && b"),
                ("Bool", "a || b"),
                ("Bool", "!a"),
                ("Bool", "a == b"),
                ("Int", "a ? 1 : 2"),
            ],
        ),
    ];
    let mut src = String::new();
    let mut calls = String::new();
    let mut n = 0;
    for (ty, pairs, exprs) in groups {
        for (ret, expr) in exprs.iter() {
            // `a ? 1 : 2` is written with an `if`.
            let body = if expr.contains(" ? ") {
                "if a { 1 } else { 2 }".to_string()
            } else {
                (*expr).to_string()
            };
            src.push_str(&format!(
                "fn f{n}(a: {ty}, b: {ty}) -> {ret} {{ {body} }}\n"
            ));
            for (a, b) in pairs.iter() {
                calls.push_str(&format!("    print(\"{n} \\(comptime f{n}({a}, {b}))\")\n"));
            }
            n += 1;
        }
    }
    let program = format!(
        "// SPDX-License-Identifier: LicenseRef-VTL-1.0\n// Every number operation the compile-time interpreter has, on edge values (generated by\n// `the_interpreter_agrees_with_the_program_on_every_operation`; VARDE_WRITE_COMPTIME_OPS=1 rewrites it).\n{src}fn main() {{\n{calls}}}\n"
    );
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/run/comptime_ops.varde"
    );
    if std::env::var("VARDE_WRITE_COMPTIME_OPS").is_ok() {
        std::fs::write(path, &program).unwrap();
        let plain = program.replace("comptime ", "");
        let wasm = varde_cli::compile(&plain).unwrap();
        std::fs::write(
            path.replace(".varde", ".expected"),
            varde_host_mock::run(&wasm).unwrap().log,
        )
        .unwrap();
    }
    assert_eq!(
        std::fs::read_to_string(path).unwrap(),
        program,
        "tests/run/comptime_ops.varde is out of date; VARDE_WRITE_COMPTIME_OPS=1 rewrites it"
    );
    let plain = program.replace("comptime ", "");
    // Cases that trap (a checked operation out of range) are errors at
    // compile time; the program above is made of the ones that do not.
    let m = varde_cli::compile_module(&program, false).unwrap_or_else(|e| {
        panic!(
            "{}",
            e.iter()
                .map(|d| format!("{}: {}", &program[d.span.start..d.span.end], d.message))
                .collect::<Vec<_>>()
                .join("\n")
        )
    });
    assert_eq!(thunk_calls_left(&m), 0, "something was not folded");
    let run = |src: &str| {
        let wasm = varde_cli::compile(src).unwrap_or_else(|e| panic!("{e:?}"));
        varde_host_mock::run(&wasm).expect("runs").log
    };
    assert_eq!(run(&program), run(&plain));
}

#[test]
fn the_call_limit_is_250() {
    let sum = |n: u32| {
        format!(
            "fn sum(n: Int) -> Int {{ if n == 0 {{ 0 }} else {{ n + sum(n - 1) }} }}\nfn main() {{ print(\"\\(comptime sum({n}))\") }}\n"
        )
    };
    // `sum(n)` makes n + 1 calls, and the comptime function itself is one
    // more: 248 fits in 250, 249 does not.
    for n in [240, 248] {
        let m = module(&sum(n));
        let mut c = Vec::new();
        consts(&main_of(&m).body, &mut c);
        assert!(
            c.contains(&Instr::I64Const(i64::from(n) * i64::from(n + 1) / 2)),
            "{n}"
        );
    }
    let e = errors(&sum(249));
    assert!(e[0].contains("called itself more than 250 deep"), "{e:?}");
    let e = errors(&sum(300));
    assert!(
        e[0].starts_with("'comptime' code ran for more than 10000000 steps"),
        "{e:?}"
    );
}

/// `varde check` and the language server report the same errors as a build
/// (V12.5): the program is lowered, and only `comptime` failures count.
#[test]
fn check_reports_the_comptime_errors_too() {
    let cases: &[(&str, &str, &str)] = &[
        (
            "E0310",
            "fn dele(a: Int, b: Int) -> Int { a / b }\nfn main() {\n    print(\"\\(comptime dele(1, 0))\")\n}\n",
            "'comptime' code divided by zero",
        ),
        (
            "E0311",
            "fn evig() -> Int {\n    var s = 0\n    while true { s += 1 }\n    s\n}\nfn main() {\n    print(\"\\(comptime evig())\")\n}\n",
            "'comptime' code ran for more than 10000000 steps",
        ),
        (
            "E0313",
            "fn dobbel(a: Int) -> Int { a * 2 }\nfn main() {\n    print(\"\\(comptime dobbel(9223372036854775807))\")\n}\n",
            "'comptime' code overflowed",
        ),
        (
            "E0314",
            "fn hent(i: Int) -> Int {\n    let a = [1, 2, 3]\n    a[i]\n}\nfn main() {\n    print(\"\\(comptime hent(5))\")\n}\n",
            "'comptime' code failed a check",
        ),
        (
            "E0315",
            "enum E: Error {\n    x\n}\nfn feil() throws -> Int { throw E.x }\nfn lag() throws -> Int { comptime (try feil()) }\nfn main() {\n    print(\"\\(try? lag())\")\n}\n",
            "'comptime' code threw an error",
        ),
    ];
    for (code, src, message) in cases {
        let e = varde_cli::check(src).expect_err(code);
        assert_eq!(e.len(), 1, "{code}: {e:?}");
        assert_eq!(e[0].code(), *code);
        assert!(
            e[0].message.starts_with(message),
            "{code}: {}",
            e[0].message
        );
        // The span is the `comptime` expression, which is in the source.
        assert!(src[e[0].span.start..].starts_with("comptime"), "{code}");
        // A build says the same.
        assert_eq!(errors(src)[0], e[0].message);
    }
    // A program without `comptime` failures still checks, and one that
    // fails to type-check keeps its own error.
    let fine = "fn fak(n: Int) -> Int { if n <= 1 { 1 } else { n * fak(n - 1) } }\nfn main() { print(\"\\(comptime fak(10))\") }\n";
    assert!(varde_cli::check(fine).is_ok());
    let wrong = "fn main() { let x: Int = \"a\"\n print(\"\\(comptime 1 + 1)\") }\n";
    assert_eq!(varde_cli::check(wrong).unwrap_err()[0].code(), "E1000");
}

#[test]
fn the_check_command_fails_on_a_comptime_error() {
    let dir = std::env::temp_dir().join(format!("varde-ct-check-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.varde");
    std::fs::write(
        &file,
        "fn dele(a: Int, b: Int) -> Int { a / b }\nfn main() {\n    print(\"\\(comptime dele(1, 0))\")\n}\n",
    )
    .unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_varde"))
        .args(["check", file.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let text =
        String::from_utf8_lossy(&out.stderr).to_string() + &String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("E0310"), "{text}");
    let no = std::process::Command::new(env!("CARGO_BIN_EXE_varde"))
        .args(["--lang", "no", "check", file.to_str().unwrap()])
        .output()
        .unwrap();
    let text =
        String::from_utf8_lossy(&no.stderr).to_string() + &String::from_utf8_lossy(&no.stdout);
    assert!(text.contains("delte på null"), "{text}");
    std::fs::remove_dir_all(&dir).ok();
}
