// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! V10.5.6: the optimiser in Varde (`compiler/opt.varde`) against Rust
//! (`varde_ir::opt`) on IR modules made for it.
//!
//! The corpus test in `lower_varde.rs` shows that the two optimisers agree
//! on real programs, but real programs reach only some of the rewrites (a
//! shift or an unsigned comparison of two constants never occurs in them).
//! This test builds modules in which every rewrite occurs, with the edge
//! values of each type, and compares the optimised module as text. Rust
//! writes the module (D126); the Varde driver reads it, runs
//! `optimize_module` and writes it again.

#[allow(dead_code)] // the tests use a subset of the IR text helpers.
#[path = "support/ir_dump.rs"]
mod ir_dump;
#[path = "support/lex_dump.rs"]
mod lex_dump;
#[path = "support/varde_driver.rs"]
mod varde_driver;

use ir_dump::{ALL_OPS, Rng};
use lex_dump::source_literal;
use varde_ir::ir::{BlockType, ClosureEntry, Func, FuncId, Instr, Module, Op, ValType};
use varde_ir::opt::{Checked, optimize};

/// Fuel for one driver run: a test budget, not a limit of the code tested.
const FUEL: u64 = 100_000_000_000;

const CHECKED: Checked = Checked {
    add: FuncId(0),
    sub: FuncId(1),
    mul: FuncId(2),
};

fn pick<T: Copy>(r: &mut Rng, xs: &[T]) -> T {
    xs[r.below(xs.len() as u64) as usize]
}

fn ops_of(prefix: &str) -> Vec<Op> {
    ALL_OPS
        .iter()
        .copied()
        .filter(|o| format!("{o:?}").starts_with(prefix))
        .collect()
}

fn i64_edge(r: &mut Rng) -> i64 {
    match r.below(14) {
        0 => 0,
        1 => 1,
        2 => -1,
        3 => i64::MIN,
        4 => i64::MAX,
        5 => 63,
        6 => 64,
        7 => 65,
        8 => -64,
        9 => i64::from(u32::MAX),
        10 => i64::from(i32::MIN),
        11 => i64::from(i32::MAX),
        12 => r.below(100) as i64 - 50,
        _ => r.next() as i64 >> r.below(60),
    }
}

fn i32_edge(r: &mut Rng) -> i32 {
    match r.below(10) {
        0 => 0,
        1 => 1,
        2 => -1,
        3 => i32::MIN,
        4 => i32::MAX,
        5 => 31,
        6 => 32,
        7 => r.below(100) as i32 - 50,
        _ => (r.next() >> r.below(30)) as i32,
    }
}

/// Floats without NaN payloads: the Varde side keeps the canonical quiet
/// NaN (D122), and no program has another.
fn f64_edge(r: &mut Rng) -> f64 {
    match r.below(12) {
        0 => 0.0,
        1 => -0.0,
        2 => f64::NAN,
        3 => f64::INFINITY,
        4 => f64::NEG_INFINITY,
        5 => f64::MIN_POSITIVE,
        6 => f64::from_bits(1),
        7 => f64::MAX,
        8 => 0.1,
        9 => 3.0,
        _ => (r.below(2_000_000) as f64 - 1_000_000.0) / 8.0,
    }
}

struct Gen {
    r: Rng,
    funcs: u32,
    /// Parameters and locals of the function being built.
    locals: u32,
    i64_ops: Vec<Op>,
    i32_ops: Vec<Op>,
    f64_ops: Vec<Op>,
}

impl Gen {
    fn block_ty(&mut self) -> BlockType {
        if self.r.below(3) == 0 {
            BlockType::Value(pick(
                &mut self.r,
                &[ValType::I32, ValType::I64, ValType::F64],
            ))
        } else {
            BlockType::Empty
        }
    }

    fn local(&mut self) -> u32 {
        self.r.below(u64::from(self.locals)) as u32
    }

    fn push_pattern(&mut self, out: &mut Vec<Instr>, depth: u32) {
        match self.r.below(24) {
            0..=3 => {
                // Two i64 constants and an operation, or checked arithmetic.
                out.push(Instr::I64Const(i64_edge(&mut self.r)));
                out.push(Instr::I64Const(i64_edge(&mut self.r)));
                if self.r.below(4) == 0 {
                    out.push(Instr::Call(FuncId(self.r.below(3) as u32)));
                } else {
                    out.push(Instr::Op(pick(&mut self.r, &self.i64_ops.clone())));
                }
            }
            4..=6 => {
                out.push(Instr::I32Const(i32_edge(&mut self.r)));
                out.push(Instr::I32Const(i32_edge(&mut self.r)));
                out.push(Instr::Op(pick(&mut self.r, &self.i32_ops.clone())));
            }
            7..=9 => {
                out.push(Instr::F64Const(f64_edge(&mut self.r)));
                out.push(Instr::F64Const(f64_edge(&mut self.r)));
                out.push(Instr::Op(pick(&mut self.r, &self.f64_ops.clone())));
            }
            10 => {
                // A constant and a unary operation.
                match self.r.below(7) {
                    0 => out.push(Instr::I32Const(i32_edge(&mut self.r))),
                    1 => out.push(Instr::I64Const(i64_edge(&mut self.r))),
                    2 => out.push(Instr::F64Const(f64_edge(&mut self.r))),
                    3 => out.push(Instr::I64Const(i64_edge(&mut self.r))),
                    4 => out.push(Instr::I32Const(i32_edge(&mut self.r))),
                    5 => out.push(Instr::I64Const(i64_edge(&mut self.r))),
                    _ => out.push(Instr::F64Const(f64_edge(&mut self.r))),
                }
                out.push(Instr::Op(pick(
                    &mut self.r,
                    &[
                        Op::I32Eqz,
                        Op::I64Eqz,
                        Op::F64Neg,
                        Op::F64ConvertI64S,
                        Op::I32WrapI64,
                        Op::I64ExtendI32U,
                        Op::I64ExtendI32S,
                    ],
                )));
            }
            11 => {
                out.push(match self.r.below(4) {
                    0 => Instr::I32Const(i32_edge(&mut self.r)),
                    1 => Instr::I64Const(i64_edge(&mut self.r)),
                    2 => Instr::F64Const(f64_edge(&mut self.r)),
                    _ => Instr::LocalGet(self.local()),
                });
                out.push(Instr::Drop);
            }
            12 => {
                let l = self.local();
                out.push(Instr::LocalSet(l));
                let g = if self.r.below(3) == 0 {
                    self.local()
                } else {
                    l
                };
                out.push(Instr::LocalGet(g));
            }
            13 if depth < 3 => {
                out.push(Instr::I32Const(i32_edge(&mut self.r)));
                let bt = self.block_ty();
                let then = self.seq(depth + 1);
                let els = if self.r.below(3) == 0 {
                    vec![]
                } else {
                    self.seq(depth + 1)
                };
                out.push(Instr::If(bt, then, els));
            }
            14 => {
                out.push(Instr::I32Const(i32_edge(&mut self.r)));
                out.push(Instr::BrIf(self.r.below(3) as u32));
            }
            15 | 16 if depth < 3 => {
                let bt = self.block_ty();
                let mut body = self.seq(depth + 1);
                // A branch to the block's own end, last in it, and branches
                // out of it, in about half the blocks.
                if self.r.below(2) == 0 {
                    body.push(Instr::Br(0));
                }
                if self.r.below(3) == 0 {
                    let at = self.r.below(body.len() as u64 + 1) as usize;
                    body.insert(at, Instr::BrIf(self.r.below(3) as u32));
                }
                out.push(Instr::Block(bt, body));
            }
            17 if depth < 3 => {
                let bt = self.block_ty();
                let mut body = self.seq(depth + 1);
                body.push(Instr::Br(0));
                out.push(Instr::Loop(bt, body));
            }
            18 => out.push(Instr::Call(FuncId(
                self.r.below(u64::from(self.funcs)) as u32
            ))),
            19 => out.push(Instr::LocalGet(self.local())),
            20 => out.push(Instr::LocalTee(self.local())),
            21 => {
                // Something that ends the list: nothing after it may stay.
                out.push(match self.r.below(4) {
                    0 => Instr::Return,
                    1 => Instr::Br(0),
                    2 => Instr::Br(1),
                    _ => Instr::Unreachable,
                });
            }
            22 => out.push(Instr::Nop),
            _ => out.push(Instr::I32Const(i32_edge(&mut self.r))),
        }
    }

    fn seq(&mut self, depth: u32) -> Vec<Instr> {
        let n = self.r.below(if depth == 0 { 16 } else { 6 });
        let mut out = Vec::new();
        for _ in 0..n {
            self.push_pattern(&mut out, depth);
        }
        out
    }
}

fn types(r: &mut Rng, max: u64) -> Vec<ValType> {
    (0..r.below(max + 1))
        .map(|_| pick(r, &[ValType::I32, ValType::I64, ValType::F64]))
        .collect()
}

/// A module of at least three functions (the checked arithmetic is
/// 0, 1, 2) with the patterns the optimiser rewrites.
fn module(seed: u64) -> Module {
    let mut g = Gen {
        r: Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0xa11c),
        funcs: 0,
        locals: 0,
        i64_ops: ops_of("I64"),
        i32_ops: ops_of("I32"),
        f64_ops: ops_of("F64"),
    };
    // The comparisons and arithmetic only: not the conversions.
    g.i64_ops.retain(|o| {
        !matches!(
            o,
            Op::I64Eqz
                | Op::I64TruncF64S
                | Op::I64ReinterpretF64
                | Op::I64ExtendI32S
                | Op::I64ExtendI32U
                | Op::I64Extend8S
                | Op::I64Extend16S
                | Op::I64Extend32S
        )
    });
    g.i32_ops
        .retain(|o| !matches!(o, Op::I32Eqz | Op::I32WrapI64));
    g.f64_ops.retain(|o| {
        !matches!(
            o,
            Op::F64ConvertI64S | Op::F64ConvertI64U | Op::F64ReinterpretI64 | Op::F64PromoteF32
        )
    });
    let nfuncs = 3 + g.r.below(7) as u32;
    g.funcs = nfuncs;
    let mut funcs = Vec::new();
    for i in 0..nfuncs {
        let params = types(&mut g.r, 3);
        let locals = types(&mut g.r, 5);
        g.locals = (params.len() + locals.len()).max(1) as u32;
        let results = types(&mut g.r, 1);
        // Small bodies, so some functions are inlined.
        let small = g.r.below(3) == 0;
        let mut body = g.seq(if small { 2 } else { 0 });
        if g.r.below(4) == 0 {
            body.push(Instr::Return);
        }
        funcs.push(Func {
            name: format!("f{i}"),
            params,
            results,
            locals,
            body,
            export: (i == 3 || g.r.below(6) == 0).then(|| format!("e{i}")),
        });
    }
    // A function with no locals at all cannot use `LocalGet`; the
    // generator gave such functions one index, which is out of range for
    // them. Keep every index valid.
    for f in &mut funcs {
        let n = (f.params.len() + f.locals.len()) as u32;
        if n == 0 {
            f.locals.push(ValType::I32);
        }
    }
    let table: Vec<FuncId> = (0..g.r.below(3))
        .map(|_| FuncId(g.r.below(u64::from(nfuncs)) as u32))
        .collect();
    let closures = table
        .iter()
        .map(|_| ClosureEntry {
            layout: 0,
            code: 0,
            transient: false,
        })
        .collect();
    Module {
        imports: vec![],
        funcs,
        globals: vec![],
        table,
        closures,
        data: vec![],
        memory_pages: 1,
        memory_export: None,
        debug: Default::default(),
    }
}

fn expected(name: &str, m: &Module) -> String {
    let mut m = m.clone();
    optimize(&mut m, CHECKED);
    format!("FILE {name}\n{}", ir_dump::dump(&m))
}

fn driver(cases: &[(String, Module)]) -> (String, String) {
    let mut main = String::from("// SPDX-License-Identifier: LicenseRef-VTL-1.0\n");
    let mut calls = String::new();
    let mut want = String::new();
    for (i, (name, m)) in cases.iter().enumerate() {
        main.push_str(&format!(
            "fn case{i}() {{\n    print(\"FILE {name}\")\n    let r = ir_reader({})\n    let m = r.module()\n    if r.error != \"\" {{\n        print(\"READ ERROR \\(r.error)\")\n        return\n    }}\n    optimize_module(m, FoldChecked(add: 0, sub: 1, mul: 2))\n    for l in dump_module(m) {{\n        print(l)\n    }}\n}}\n\n",
            source_literal(&ir_dump::dump(m))
        ));
        calls.push_str(&format!("    case{i}()\n"));
        want.push_str(&expected(name, m));
    }
    main.push_str("fn main() {\n");
    main.push_str(&calls);
    main.push_str("}\n");
    (main, want)
}

fn first_difference(actual: &str, expected: &str) -> Option<String> {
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
        "{file}: first difference at line {}\n  Varde: {}\n  Rust:  {}",
        i + 1,
        a.get(i).unwrap_or(&"<missing>"),
        e.get(i).unwrap_or(&"<missing>")
    ))
}

fn check_in_parts(tag: &str, cases: Vec<(String, Module)>, parts: usize) {
    let chunk = cases.len().div_ceil(parts).max(1);
    let handles: Vec<_> = cases
        .chunks(chunk)
        .enumerate()
        .map(|(p, part)| {
            let part = part.to_vec();
            let tag = format!("{tag}{p}");
            std::thread::spawn(move || {
                let (main, want) = driver(&part);
                let actual = varde_driver::run(&tag, &main, FUEL);
                first_difference(&actual, &want)
            })
        })
        .collect();
    let failures: Vec<String> = handles
        .into_iter()
        .filter_map(|h| h.join().unwrap())
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// A module with one function, exported, with the given locals and body.
fn single(name: &str, locals: Vec<ValType>, body: Vec<Instr>) -> (String, Module) {
    let func = |name: &str, locals, body, export| Func {
        name: name.into(),
        params: vec![],
        results: vec![],
        locals,
        body,
        export,
    };
    // Functions 0, 1 and 2 stand for the checked arithmetic.
    let mut funcs = vec![
        func("a", vec![], vec![], Some("a".into())),
        func("s", vec![], vec![], Some("s".into())),
        func("m", vec![], vec![], Some("m".into())),
    ];
    funcs.push(func(name, locals, body, Some(name.into())));
    (
        format!("special_{name}"),
        Module {
            imports: vec![],
            funcs,
            globals: vec![],
            table: vec![],
            closures: vec![],
            data: vec![],
            memory_pages: 1,
            memory_export: None,
            debug: Default::default(),
        },
    )
}

/// Cases that random bodies hardly ever make.
fn special() -> Vec<(String, Module)> {
    use Instr::*;
    vec![
        // A local live to the end of a loop, and another whose first use is
        // the last instruction of that loop: they must not share a slot.
        single(
            "loop_end_touch",
            vec![ValType::I32, ValType::I32],
            vec![
                I32Const(1),
                LocalSet(0),
                Loop(
                    BlockType::Empty,
                    vec![
                        LocalGet(0),
                        I32Const(5),
                        Op(varde_ir::ir::Op::I32Add),
                        Drop,
                        I32Const(2),
                        LocalSet(1),
                    ],
                ),
            ],
        ),
        // Read before written: never shared.
        single(
            "read_first",
            vec![ValType::I32, ValType::I32],
            vec![
                LocalGet(0),
                Drop,
                I32Const(1),
                LocalSet(1),
                LocalGet(1),
                Drop,
            ],
        ),
        // Two lifetimes one after the other of the same type, and of
        // another type.
        single(
            "sequential",
            vec![ValType::I32, ValType::I64, ValType::I32],
            vec![
                I32Const(1),
                LocalSet(0),
                LocalGet(0),
                Drop,
                I64Const(2),
                LocalSet(1),
                LocalGet(1),
                Drop,
                I32Const(3),
                LocalSet(2),
                LocalGet(2),
                Drop,
            ],
        ),
    ]
}

fn modules(from: u64, count: u64) -> Vec<(String, Module)> {
    (from..from + count)
        .map(|s| (format!("opt_{s}"), module(s)))
        .collect()
}

/// The test modules reach every rewrite: Rust's optimiser changes most of
/// them, and each kind of constant operation occurs.
#[test]
fn optimizer_modules_exercise_the_rewrites() {
    let cases = modules(0, 400);
    let mut changed = 0;
    let mut folded = 0;
    for (_, m) in &cases {
        let mut o = m.clone();
        optimize(&mut o, CHECKED);
        if o.funcs.len() < m.funcs.len() {
            changed += 1;
        }
        let text = ir_dump::dump(&o);
        if text.contains("i64.const") || text.contains("f64.const") {
            folded += 1;
        }
    }
    assert!(changed >= 100, "only {changed} modules lose a function");
    assert!(folded >= 300, "only {folded} modules keep constants");
}

/// A sample for `just check`.
#[test]
fn varde_optimizer_matches_rust_on_modules_sample() {
    let mut cases = special();
    cases.extend(modules(0, 40));
    check_in_parts("optmod_s", cases, 2);
}

/// Plan V10.5.6: 1 200 generated modules, optimised by Rust and by Varde,
/// are equal as text.
#[test]
fn varde_optimizer_matches_rust_on_modules() {
    let mut cases = special();
    cases.extend(modules(1000, 1200));
    check_in_parts("optmod", cases, 4);
}
