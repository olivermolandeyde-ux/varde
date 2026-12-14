// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! D85: generated x86-64 machine code executed natively.
//!
//! Every test here compiles IR with the x86-64 encoder, maps the code
//! executable and *runs it on the CPU*, entering it the way a host does (the
//! external, stack-based convention) and calling out to host functions written
//! as separate machine code (`native/x86_stubs.s`, assembled by LLVM). The
//! hosts check their own stack alignment, count their calls and overwrite every
//! System V caller-saved register and every SSE register.
//!
//! The tests only run on an x86-64 Unix host (Linux or macOS; the trampoline uses
//! the System V convention). Anywhere else (this repository's
//! development machine is an Apple Silicon Mac) they are reported as ignored,
//! not as passed: nothing here has been executed unless the test output says
//! so. Under Rosetta 2 the code runs, but translated; the tests print which it
//! is (`environment()`), and a translated run is not a native-hardware result.

#![allow(dead_code)]

#[path = "support/programs.rs"]
mod programs;
#[path = "support/x86_native.rs"]
mod x86_native;

use programs::*;
use varde_aot::runtime::{STACK_LIMIT, TRAP};
use varde_aot::x86_64::{CALLEE_SAVED, INT_MAP, VOLATILE};
use varde_aot::{Function, Inst, Op, Program, Reg};
use varde_wasm::ValType;
use x86_native::*;

fn r10_holds_a_live_value(fun: &Function, n: u32) -> bool {
    let alloc = varde_aot::regalloc::allocate_pools(fun, CALLEE_SAVED, 0, VOLATILE);
    (0..n).any(|i| {
        alloc
            .regs
            .get(i as usize)
            .copied()
            .flatten()
            .is_some_and(|p| INT_MAP[p.0 as usize] == 10)
    })
}

macro_rules! native_test {
    ($(#[$meta:meta])* fn $name:ident() $body:block) => {
        $(#[$meta])*
        #[test]
        #[cfg_attr(
            not(all(target_arch = "x86_64", unix)),
            ignore = "needs an x86-64 Unix CPU: this host cannot execute x86-64 machine code"
        )]
        fn $name() {
            eprintln!("[{}] {}", stringify!($name), environment());
            $body
        }
    };
}

native_test! {
    /// The trampoline and the stubs on their own: a function that returns 42.
    fn the_native_trampoline_enters_and_leaves_cleanly() {
        let mut n = Native::new(&Program { functions: vec![] }, 0, None);
        for skew in [0u64, 8] {
            for args in [vec![], vec![1u64], vec![1, 2, 3]] {
                let target = n.exec.stub(stubs::RETURNS_42);
                let o = n.enter_at(target, &args, skew);
                assert_eq!(o.rax as u32, 42);
                n.check(&o, args.len(), skew, 0, "trampoline");
            }
        }
    }
}

native_test! {
    /// Host calls and `memory.grow` from code with zero to many stack-passed
    /// arguments, integer and floating-point, with the host entering aligned and
    /// 8 bytes off. The native host stubs check the alignment themselves.
    fn native_external_calls_are_aligned_for_every_signature() {
        let mut runs = 0;
        for boundary in [Boundary::Host, Boundary::Grow] {
            for params in alignment_signatures() {
                for ty in [ValType::I64, ValType::F64] {
                    let index = u32::from(boundary == Boundary::Host);
                    let program = Program {
                        functions: vec![with_external_call(index, &params, boundary, ty)],
                    };
                    let args = args_for(&params);
                    for skew in [0u64, 8] {
                        let mut n = Native::new(&program, index, None);
                        let o = n.enter(index, &args, skew);
                        n.check(&o, args.len(), skew, 1, &format!("{boundary:?} {params:?}"));
                        let want = weighted_model(&params, &args, ty)
                            .wrapping_add(external_answer(boundary, ty));
                        let got = if ty == ValType::F64 { o.xmm0 } else { o.rax };
                        assert_eq!(got, want, "{boundary:?} {params:?} {ty:?} skew {skew}");
                        runs += 1;
                    }
                }
            }
        }
        assert!(runs >= 80, "{runs}");
    }
}

native_test! {
    /// Values in every allocatable register, `r10` included, live across a host
    /// call and across `memory.grow`; the native hosts overwrite `r10`.
    fn native_r10_and_every_live_value_survive_external_calls() {
        let mut r10_seen = 0;
        for boundary in [Boundary::Grow, Boundary::Host] {
            for n in [6u32, 8, 9, 10, 12, 14] {
                for d in 0..n {
                    let index = u32::from(boundary == Boundary::Host);
                    let fun = pressure(index, n, d, boundary);
                    if n >= 9 && r10_holds_a_live_value(&fun, n) {
                        r10_seen += 1;
                    }
                    let program = Program { functions: vec![fun] };
                    let mut nat = Native::new(&program, index, None);
                    let o = nat.enter(index, &[], 0);
                    nat.check(&o, 0, 0, 1, &format!("{boundary:?} n={n} d={d}"));
                    assert_eq!(o.rax as u32, model(n, d, boundary), "{boundary:?} n={n} d={d}");
                }
            }
        }
        assert!(r10_seen > 50, "r10 carried a live value in only {r10_seen}");
    }
}

native_test! {
    /// A caller keeps values live across a direct call of a function that makes
    /// the external call, so both frames use the callee-saved registers.
    fn native_nested_frames_preserve_each_others_registers() {
        let (n, d) = (12u32, 4u32);
        let callee = pressure(0, n, d, Boundary::Grow);
        let mut insts: Vec<Inst> = (0..n).map(|i| konst(value(i) ^ 0x55, i)).collect();
        insts.push(Inst {
            op: Op::Call(0),
            src: vec![],
            dst: vec![Reg(n)],
            dst_ty: vec![I32],
        });
        let mut acc = n;
        for (t, i) in (n + 1..).zip(0..n) {
            insts.push(inst(Op::Num(0x6A), &[acc, i], t));
            acc = t;
        }
        let program = Program { functions: vec![callee, function(1, insts, acc)] };
        let want = (0..n).fold(model(n, d, Boundary::Grow), |a, i| {
            a.wrapping_add((value(i) ^ 0x55) as u32)
        });
        let mut nat = Native::new(&program, 0, None);
        let o = nat.enter(1, &[], 0);
        nat.check(&o, 0, 0, 1, "nested");
        assert_eq!(o.rax as u32, want);
    }
}

native_test! {
    /// `outer` forwards its parameters, stack-passed ones included, to `inner`,
    /// which makes the external call.
    fn native_internal_calls_with_stack_arguments() {
        let mut runs = 0;
        for boundary in [Boundary::Host, Boundary::Grow] {
            for params in alignment_signatures() {
                let ty = if params.contains(&ValType::I64) { ValType::I64 } else { ValType::F64 };
                let base = u32::from(boundary == Boundary::Host);
                let inner = with_external_call(base, &params, boundary, ty);
                let n = params.len() as u32;
                let outer = with_params(
                    base + 1,
                    &params,
                    ty,
                    vec![Inst {
                        op: Op::Call(base),
                        src: (0..n).map(Reg).collect(),
                        dst: vec![Reg(n)],
                        dst_ty: vec![ty],
                    }],
                    n,
                );
                let program = Program { functions: vec![inner, outer] };
                let args = args_for(&params);
                for skew in [0u64, 8] {
                    let mut nat = Native::new(&program, base, None);
                    let o = nat.enter(base + 1, &args, skew);
                    nat.check(&o, args.len(), skew, 1, &format!("{boundary:?} {params:?}"));
                    let want = weighted_model(&params, &args, ty)
                        .wrapping_add(external_answer(boundary, ty));
                    assert_eq!(if ty == ValType::F64 { o.xmm0 } else { o.rax }, want, "{params:?}");
                    runs += 1;
                }
            }
        }
        assert!(runs >= 40, "{runs}");
    }
}

native_test! {
    /// `call_indirect` through the table, whose entry is the callee's external
    /// thunk, to a function that makes the external call.
    fn native_indirect_calls_through_the_thunk() {
        let mut runs = 0;
        for boundary in [Boundary::Host, Boundary::Grow] {
            for params in alignment_signatures() {
                if params.len() > 6 {
                    continue; // the indirect-call encoder carries at most six values
                }
                let ty = if params.contains(&ValType::I64) { ValType::I64 } else { ValType::F64 };
                let base = u32::from(boundary == Boundary::Host);
                let inner = with_external_call(base, &params, boundary, ty);
                let n = params.len() as u32;
                let mut src: Vec<Reg> = (0..n).map(Reg).collect();
                src.push(Reg(n + 1));
                let insts = vec![
                    typed_const(I32, 0, n + 1),
                    Inst {
                        op: Op::CallIndirect { ty: 0, table: 0 },
                        src,
                        dst: vec![Reg(n + 2)],
                        dst_ty: vec![ty],
                    },
                ];
                let caller = with_params(base + 1, &params, ty, insts, n + 2);
                let program = Program { functions: vec![inner, caller] };
                let args = args_for(&params);
                for skew in [0u64, 8] {
                    let mut nat = Native::new(&program, base, Some(base));
                    let o = nat.enter(base + 1, &args, skew);
                    nat.check(&o, args.len(), skew, 1, &format!("{boundary:?} {params:?}"));
                    let want = weighted_model(&params, &args, ty)
                        .wrapping_add(external_answer(boundary, ty));
                    assert_eq!(if ty == ValType::F64 { o.xmm0 } else { o.rax }, want, "{params:?}");
                    runs += 1;
                }
            }
        }
        assert!(runs >= 16, "{runs}");
    }
}

native_test! {
    /// An external call at every level of a recursion.
    fn native_recursion_with_an_external_call_per_level() {
        let program = recursive_program();
        for depth in [0u64, 1, 2, 3, 6, 9, 40] {
            for skew in [0u64, 8] {
                let mut nat = Native::new(&program, 1, None);
                let o = nat.enter(1, &[depth], skew);
                nat.check(&o, 1, skew, depth + 1, &format!("depth {depth}"));
                let want: u64 = 17 + (1..=depth).map(|n| 2 * n + 7).sum::<u64>();
                assert_eq!(o.rax, want, "depth {depth} skew {skew}");
                assert_eq!(nat.host_calls(), depth + 1, "one external call per level");
            }
        }
    }
}

native_test! {
    /// A trap in the callee comes back through the thunk as a trap code, and a
    /// runaway recursion stops at the stack limit instead of running off the
    /// stack: stack-overflow protection on the real stack.
    fn native_traps_and_the_stack_limit_work_through_the_thunk() {
        // 7 / 0 traps (division by zero).
        let div = with_params(
            0,
            &[I32, I32],
            I32,
            vec![typed(0x6D, &[0, 1], 2, I32)],
            2,
        );
        let mut nat = Native::new(&Program { functions: vec![div] }, 0, None);
        let o = nat.enter(0, &[14, 2], 0);
        assert_eq!(o.rax as u32, 7);
        assert_eq!(nat.instance[TRAP], 0);
        let _ = nat.enter(0, &[7, 0], 0);
        assert_eq!(nat.instance[TRAP], varde_aot::TRAP_DIV_ZERO as u64);

        // f(n) = f(n + 1), with the limit 256 KiB below this thread's stack.
        let i64t = ValType::I64;
        let rec = with_params(
            0,
            &[i64t],
            i64t,
            vec![
                typed_const(i64t, 1, 1),
                typed(0x7C, &[0, 1], 2, i64t),
                Inst { op: Op::Call(0), src: vec![Reg(2)], dst: vec![Reg(3)], dst_ty: vec![i64t] },
            ],
            3,
        );
        let mut nat = Native::new(&Program { functions: vec![rec] }, 0, None);
        let marker = 0u8;
        nat.instance[STACK_LIMIT] = (&marker as *const u8 as u64) - 256 * 1024;
        let o = nat.enter(0, &[0], 0);
        assert_eq!(nat.instance[TRAP], varde_aot::TRAP_STACK as u64, "{o:?}");
        assert_eq!(o.rbx, PRESETS[0]);
        assert_eq!(o.rsp, o.rbp - 48 - 8);
    }
}

native_test! {
    /// `memory.copy` and `memory.fill` on the CPU (`rep movsb`, `rep stosb`,
    /// and `std` for a copy whose destination starts inside its source), with
    /// the bytes read back one by one and folded into one number.
    fn native_memory_copy_and_fill_follow_memmove_and_fill() {
        use varde_wasm::instr::{LoadOp, MemArg, StoreOp};
        let effect = |op: Op, src: &[u32]| Inst {
            op,
            src: src.iter().map(|r| Reg(*r)).collect(),
            dst: vec![],
            dst_ty: vec![],
        };
        let cases = [(102, 100, 10), (100, 102, 10), (100, 100, 6), (130, 100, 0), (140, 100, 16)];
        for (dst, src, len) in cases {
            for fill in [false, true] {
                // The model: bytes 100..116 hold 1..=16.
                let mut bytes = [0u8; 256];
                let mut insts = Vec::new();
                let mut next = 0u32;
                let mut reg = || {
                    next += 1;
                    next - 1
                };
                for i in 0..16u8 {
                    bytes[100 + i as usize] = i + 1;
                    let (a, v) = (reg(), reg());
                    insts.push(konst(100 + i32::from(i), a));
                    insts.push(konst(i32::from(i) + 1, v));
                    insts.push(effect(
                        Op::Store(StoreOp::I32_8, MemArg { align: 0, offset: 0 }),
                        &[a, v],
                    ));
                }
                let (d, s, n) = (reg(), reg(), reg());
                // A fill takes its value from `s`: only the low byte counts.
                let operand = if fill { 0x15A } else { src };
                insts.extend([konst(dst, d), konst(operand, s), konst(len, n)]);
                if fill {
                    bytes[dst as usize..(dst + len) as usize].fill(0x5A);
                    insts.push(effect(Op::MemoryFill, &[d, s, n]));
                } else {
                    bytes.copy_within(src as usize..(src + len) as usize, dst as usize);
                    insts.push(effect(Op::MemoryCopy, &[d, s, n]));
                }
                let mut acc = reg();
                insts.push(konst(0, acc));
                let mut want = 0u32;
                for i in 0..64 {
                    let (a, b, m, k, sum) = (reg(), reg(), reg(), reg(), reg());
                    insts.push(konst(96 + i, a));
                    insts.push(inst(
                        Op::Load(LoadOp::I32U8, MemArg { align: 0, offset: 0 }),
                        &[a],
                        b,
                    ));
                    insts.push(konst(31, k));
                    insts.push(inst(Op::Num(0x6C), &[acc, k], m));
                    insts.push(inst(Op::Num(0x6A), &[m, b], sum));
                    acc = sum;
                    want = want.wrapping_mul(31).wrapping_add(u32::from(bytes[96 + i as usize]));
                }
                let program = Program {
                    functions: vec![function(0, insts, acc)],
                };
                let mut nat = Native::new(&program, 0, None);
                let o = nat.enter(0, &[], 0);
                assert_eq!(o.rax as u32, want, "{} {dst} {src} {len}", if fill { "fill" } else { "copy" });
            }
        }
    }
}
