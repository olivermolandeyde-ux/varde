// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! The optimisations (docs/milestones/v4.md, task 13) change the code,
//! never what it does.

use varde_ir::ir::{Instr, Module};

fn module(src: &str, optimize: bool) -> Module {
    varde_cli::compile_module(src, optimize).unwrap_or_else(|e| panic!("{src}: {e:?}"))
}

fn run(m: &Module) -> Result<String, String> {
    varde_host_mock::run(&varde_wasmgen::emit(m)).map(|o| o.log)
}

fn main_body(m: &Module) -> &[Instr] {
    let f = m
        .funcs
        .iter()
        .find(|f| f.export.as_deref() == Some(varde_rt::ENTRY))
        .expect("main is exported");
    &f.body
}

fn count(body: &[Instr], pred: &dyn Fn(&Instr) -> bool) -> usize {
    body.iter()
        .map(|i| {
            usize::from(pred(i))
                + match i {
                    Instr::Block(_, b) | Instr::Loop(_, b) => count(b, pred),
                    Instr::If(_, t, e) => count(t, pred) + count(e, pred),
                    _ => 0,
                }
        })
        .sum()
}

#[test]
fn constant_folding() {
    let src = "fn main() { print(\"\\(2 * 3 + 4 - 1)\") }";
    let (plain, opt) = (module(src, false), module(src, true));
    let consts = |m: &Module| count(main_body(m), &|i| matches!(i, Instr::I64Const(9)));
    assert_eq!(consts(&plain), 0);
    assert_eq!(consts(&opt), 1, "{:?}", main_body(&opt));
    assert_eq!(run(&opt), Ok("9\n".into()));
    // An overflow is not folded away: it must still trap.
    let over = module("fn main() { print(\"\\(9223372036854775807 + 1)\") }", true);
    assert!(run(&over).unwrap_err().starts_with("trap"));
}

#[test]
fn inlining() {
    let src = "fn dobbel(x: Int) -> Int { x * 2 }\nfn main() { var n = 1\nwhile n < 100 { n = dobbel(x: n) }\nprint(\"\\(n)\") }";
    let (plain, opt) = (module(src, false), module(src, true));
    let named = |m: &Module| {
        m.funcs
            .iter()
            .filter(|f| f.name.starts_with("dobbel"))
            .count()
    };
    assert_eq!(named(&plain), 1);
    assert_eq!(named(&opt), 0, "dobbel should be inlined and then removed");
    assert_eq!(run(&plain), run(&opt));
    assert_eq!(run(&opt), Ok("128\n".into()));
}

#[test]
fn dead_code() {
    let src =
        "fn ubrukt() { print(\"aldri\") }\nfn main() { print(\"a\")\nif 1 > 2 { print(\"b\") } }";
    let (plain, opt) = (module(src, false), module(src, true));
    // Lowering only makes functions something calls; the optimiser drops
    // the runtime functions this program does not use.
    assert!(!plain.funcs.iter().any(|f| f.name.starts_with("ubrukt")));
    assert!(plain.funcs.iter().any(|f| f.name == "rt_parse_float"));
    assert!(!opt.funcs.iter().any(|f| f.name == "rt_parse_float"));
    // The branch that can never run is gone, with its call.
    let calls = |m: &Module| count(main_body(m), &|i| matches!(i, Instr::Call(_)));
    let branches = |m: &Module| count(main_body(m), &|i| matches!(i, Instr::BrIf(_)));
    assert!(branches(&plain) > 0);
    assert_eq!(branches(&opt), 0, "{:?}", main_body(&opt));
    assert!(calls(&opt) < calls(&plain));
    assert!(opt.funcs.len() < plain.funcs.len());
    assert_eq!(run(&opt), Ok("a\n".into()));
}

#[test]
fn every_run_test_behaves_the_same_optimised() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/run");
    let mut n = 0;
    for entry in std::fs::read_dir(dir).expect("tests/run") {
        let path = entry.expect("entry").path();
        if path.extension().is_none_or(|e| e != "varde") {
            continue;
        }
        let src = std::fs::read_to_string(&path).expect("source");
        let (plain, opt) = (module(&src, false), module(&src, true));
        let plain_result = run(&plain);
        assert!(plain_result.is_ok(), "{}: {plain_result:?}", path.display());
        assert_eq!(plain_result, run(&opt), "{}", path.display());
        let size = |m: &Module| varde_wasmgen::emit(m).len();
        let (a, b) = (size(&plain), size(&opt));
        println!("{}: {a} -> {b} bytes", path.display());
        assert!(b < a, "{}: not smaller ({a} -> {b})", path.display());
        n += 1;
    }
    assert!(n >= 10);
}

/// Source where an operand is a `do` block that always returns: the value
/// pushed before it stays beneath the `return`.
pub const RETURN_UNDER_OPERAND: &str = include_str!("support/return_under_operand.varde");

/// D135: a `return` left last in a function after folding may have operands
/// beneath it; the optimiser used to drop it and produced an invalid module.
#[test]
fn return_with_operands_beneath_is_kept() {
    let (plain, opt) = (
        module(RETURN_UNDER_OPERAND, false),
        module(RETURN_UNDER_OPERAND, true),
    );
    let want = "0 true 0.0\n-1 true -1.0\nvidere\n";
    assert_eq!(run(&plain).as_deref(), Ok(want));
    assert_eq!(run(&opt).as_deref(), Ok(want));
}
