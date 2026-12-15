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

/// Where a program would trap, the compiler stops and says where.
#[test]
fn a_failing_comptime_is_a_compile_error() {
    let div = "fn dele(a: Int, b: Int) -> Int { a / b }\nfn main() {\n    if false { print(\"\\(comptime dele(1, 0))\") }\n}\n";
    assert_eq!(
        errors(div),
        ["'comptime' code failed when the compiler ran it: integer divide by zero"]
    );
    let overflow = "fn dobbel(a: Int) -> Int { a * 2 }\nfn main() {\n    print(\"\\(comptime dobbel(9223372036854775807))\")\n}\n";
    assert_eq!(
        errors(overflow),
        ["'comptime' code failed when the compiler ran it: integer overflow"]
    );
    let index = "fn hent(i: Int) -> Int {\n    let a = [1, 2, 3]\n    a[i]\n}\nfn main() {\n    print(\"\\(comptime hent(5))\")\n}\n";
    assert_eq!(errors(index).len(), 1);
    assert!(errors(index)[0].starts_with("'comptime' code failed when the compiler ran it"));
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
    // A loop of a hundred thousand turns is within the limit.
    let long = "fn sum() -> Int {\n    var s = 0\n    for i in 0..<100000 { s += i }\n    s\n}\nfn main() { print(\"\\(comptime sum())\") }\n";
    let m = module(long);
    let mut c = Vec::new();
    consts(&main_of(&m).body, &mut c);
    assert!(c.contains(&Instr::I64Const(4_999_950_000)));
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
